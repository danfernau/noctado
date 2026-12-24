//! Notifications for to-dos that are due. Looks at the clock instead of sleeping until a
//! moment: timers stand still while the Mac sleeps.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone};

use crate::db::Due;
use crate::error::{Error, Result};
use crate::extract::Kind;
use crate::i18n::{self, t};
use crate::pipeline::{Core, REMIND_AT, REMIND_BEFORE};

const EVERY: Duration = Duration::from_secs(20);
/// More than this at once, e.g. after a holiday, become a single notification.
const SINGLE: usize = 3;
pub const DEFAULT_AT: &str = "09:00";
const DAY: i64 = 24 * 60;
pub const LONGEST: i64 = 7 * DAY;

#[derive(Debug, PartialEq)]
pub struct Note {
    /// The to-do to open, None for several.
    pub id: Option<i64>,
    pub title: String,
    pub body: String,
}

pub struct Defaults {
    pub at: NaiveTime,
    /// Minutes, 0 for none.
    pub before: i64,
}

impl Defaults {
    pub fn load(core: &Core) -> Result<Self> {
        let at = core.db.get(REMIND_AT)?;
        let at = at.as_deref().and_then(time);
        let before = core.db.get(REMIND_BEFORE)?.and_then(|b| b.parse().ok());
        Ok(Self {
            at: at.or(time(DEFAULT_AT)).unwrap_or_default(),
            before: before.unwrap_or(0),
        })
    }
}

pub fn time(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}

pub async fn run(core: Arc<Core>, notify: impl Fn(Note) -> Result<()>) {
    loop {
        // Shown again next time if anything fails, better twice than never.
        if let Err(e) = tick(&core, &notify) {
            eprintln!("Reminder: {e}");
        }
        tokio::time::sleep(EVERY).await;
    }
}

fn tick(core: &Core, notify: &impl Fn(Note) -> Result<()>) -> Result<()> {
    let now = Local::now();
    let defaults = Defaults::load(core)?;
    let (ids, notes) = notes(&core.db.due()?, now, &defaults);
    if ids.is_empty() {
        return Ok(());
    }
    for note in notes {
        notify(note)?;
    }
    core.db.reminded(&ids, now.timestamp())?;
    // "Morgen" may have become "Heute" in the list by now.
    core.changed();
    Ok(())
}

/// What to show now, and the to-dos it is about.
fn notes(todos: &[Due], now: DateTime<Local>, defaults: &Defaults) -> (Vec<i64>, Vec<Note>) {
    let ripe: Vec<(&Due, NaiveDateTime)> = todos
        .iter()
        .filter_map(|t| Some((t, ripe(t, now, defaults)?)))
        .collect();
    let ids = ripe.iter().map(|(t, _)| t.id).collect();
    if ripe.len() > SINGLE {
        let titles: Vec<&str> = ripe.iter().map(|(t, _)| t.title.as_str()).collect();
        let all = Note {
            id: None,
            title: format!("{} {}", ripe.len(), t("To-dos stehen an", "to-dos are due")),
            body: titles.join(", "),
        };
        return (ids, vec![all]);
    }
    let notes = ripe
        .into_iter()
        .map(|(t, at)| Note {
            id: Some(t.id),
            title: t.title.clone(),
            body: words(at, t, now.naive_local()),
        })
        .collect();
    (ids, notes)
}

/// The due moment, if a reminder for it came up since the last one.
fn ripe(t: &Due, now: DateTime<Local>, defaults: &Defaults) -> Option<NaiveDateTime> {
    let day: NaiveDate = t.due.parse().ok()?;
    let own = t.time.as_deref().and_then(time);
    let at = day.and_time(own.unwrap_or(defaults.at));
    let before = t.before.unwrap_or(defaults.before);
    // "An hour before" means nothing for a whole day.
    let before = (before > 0 && (own.is_some() || before >= DAY)).then_some(before);
    let new = |moment: NaiveDateTime| {
        let unix = unix(moment);
        unix > t.quiet_until && unix <= now.timestamp()
    };
    (new(at) || before.is_some_and(|b| new(at - TimeDelta::minutes(b)))).then_some(at)
}

fn unix(local: NaiveDateTime) -> i64 {
    // The hour skipped in spring does not exist: take the one after it.
    Local
        .from_local_datetime(&local)
        .earliest()
        .or_else(|| {
            Local
                .from_local_datetime(&(local + TimeDelta::hours(1)))
                .earliest()
        })
        .map_or(i64::MAX, |d| d.timestamp())
}

fn words(at: NaiveDateTime, todo: &Due, now: NaiveDateTime) -> String {
    // Somebody else has to act, the user can only ask.
    let waiting = todo.kind == Kind::Waiting;
    let days = (at.date() - now.date()).num_days();
    let date = at.format(t("%d.%m.", "%-d %b"));
    let day = match days {
        ..=0 if waiting => {
            return t("Noch offen. Nachfragen?", "Still open. Follow up?").into();
        }
        ..0 => return format!("{} {date}", t("Überfällig seit", "Overdue since")),
        0 => t("Heute", "today").to_string(),
        1 => t("Morgen", "tomorrow").to_string(),
        _ => format!("{} {date}", t("Am", "on")),
    };
    let english = i18n::current() == "en";
    match (waiting, todo.time.is_some()) {
        (true, _) if english => format!("Expected {day}"),
        (true, _) => format!("{day} erwartet"),
        (_, true) if english => format!("Due {day} at {}", at.format("%H:%M")),
        (_, true) => format!("{day} um {} fällig", at.format("%H:%M")),
        _ if english => format!("Due {day}"),
        _ => format!("{day} fällig"),
    }
}

/// Checks what the UI sends.
pub fn check_time(s: &str) -> Result<()> {
    time(s).map(|_| ()).ok_or(Error::other(t(
        "Uhrzeit ist ungültig.",
        "The time is not valid.",
    )))
}

pub fn check_before(minutes: i64) -> Result<()> {
    (0..=LONGEST)
        .contains(&minutes)
        .then_some(())
        .ok_or(Error::other(t(
            "Vorlauf ist ungültig.",
            "The lead time is not valid.",
        )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Local> {
        Local
            .from_local_datetime(&s.parse().unwrap())
            .earliest()
            .unwrap()
    }
    fn todo(due: &str, time: Option<&str>, before: Option<i64>, quiet: &str) -> Due {
        Due {
            id: 1,
            title: "A".into(),
            due: due.into(),
            time: time.map(Into::into),
            before,
            kind: Kind::Asked,
            quiet_until: at(quiet).timestamp(),
        }
    }
    fn body(t: &Due, now: &str, before: i64) -> Option<String> {
        let defaults = Defaults {
            at: time(DEFAULT_AT).unwrap(),
            before,
        };
        let (_, mut notes) = notes(std::slice::from_ref(t), at(now), &defaults);
        notes.pop().map(|n| n.body)
    }

    #[test]
    fn a_day_uses_the_usual_time() {
        let t = todo("2026-12-23", None, None, "2026-12-22T12:00:00");
        assert_eq!(body(&t, "2026-12-23T08:59:59", 0), None);
        assert_eq!(body(&t, "2026-12-23T09:00:00", 0).unwrap(), "Heute fällig");
        // The Mac slept over it.
        let late = body(&t, "2026-12-27T07:00:00", 0).unwrap();
        assert_eq!(late, "Überfällig seit 23.12.");
        // An hour before a whole day is nothing, a day before is.
        assert_eq!(body(&t, "2026-12-23T08:30:00", 60), None);
        assert_eq!(
            body(&t, "2026-12-22T12:30:00", DAY),
            None,
            "already past when set"
        );
    }

    #[test]
    fn before_and_due_come_once_each() {
        let mut t = todo("2026-12-23", Some("14:00"), Some(60), "2026-12-22T12:00:00");
        assert_eq!(body(&t, "2026-12-23T12:59:00", 0), None);
        let first = body(&t, "2026-12-23T13:00:10", 0).unwrap();
        assert_eq!(first, "Heute um 14:00 fällig");
        t.quiet_until = at("2026-12-23T13:00:10").timestamp();
        assert_eq!(body(&t, "2026-12-23T13:59:00", 0), None);
        assert!(body(&t, "2026-12-23T14:00:00", 0).is_some());
        t.quiet_until = at("2026-12-23T14:00:00").timestamp();
        assert_eq!(body(&t, "2026-12-24T14:00:00", 0), None);
        // Explicitly none beats the setting.
        let none = todo("2026-12-23", Some("14:00"), Some(0), "2026-12-22T12:00:00");
        assert_eq!(body(&none, "2026-12-23T13:30:00", 60), None);
    }

    #[test]
    fn english_words() {
        i18n::choose(Some("en"));
        let t = todo(
            "2026-12-23",
            Some("14:00"),
            Some(DAY),
            "2026-12-21T12:00:00",
        );
        let on = |now| body(&t, now, 0).unwrap();
        assert_eq!(on("2026-12-22T14:00:00"), "Due tomorrow at 14:00");
        assert_eq!(on("2026-12-23T14:00:00"), "Due today at 14:00");
        assert_eq!(on("2026-12-24T14:00:00"), "Overdue since 23 Dec");
    }

    #[test]
    fn many_become_one() {
        let t = todo("2026-12-23", None, None, "2026-12-22T12:00:00");
        let many: Vec<Due> = (0..4).map(|id| Due { id, ..t.clone() }).collect();
        let defaults = Defaults {
            at: time(DEFAULT_AT).unwrap(),
            before: 0,
        };
        let now = at("2026-12-23T10:00:00");
        let (ids, notes_) = notes(&many, now, &defaults);
        assert_eq!((ids.len(), notes_.len(), notes_[0].id), (4, 1, None));
        assert_eq!(notes(&many[..3], now, &defaults).1.len(), 3);
    }
}
