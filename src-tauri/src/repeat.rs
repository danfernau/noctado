//! Tasks that come back: which days they fall on, and how people write that down.

use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use crate::extract::{named_weekdays, squash};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Every {
    Day,
    Workday,
    Week,
    Month,
    Year,
}

impl Every {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Workday => "workday",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Day,
            Self::Workday,
            Self::Week,
            Self::Month,
            Self::Year,
        ]
        .into_iter()
        .find(|e| e.as_str() == s)
    }

    /// Whether a series that began on `start` falls on this day. The start is kept, not the
    /// last date: from the 31st over the 28th of February back to the 31st of March.
    fn on(self, start: NaiveDate, d: NaiveDate) -> bool {
        let day = || d.day() == start.day().min(u32::from(d.num_days_in_month()));
        match self {
            Self::Day => true,
            Self::Workday => workday(d),
            Self::Week => d.weekday() == start.weekday(),
            Self::Month => day(),
            Self::Year => d.month() == start.month() && day(),
        }
    }

    /// The date after `due`. Dates missed until today are left out, not piled up.
    pub fn next(self, start: NaiveDate, due: NaiveDate, today: NaiveDate) -> Option<NaiveDate> {
        due.succ_opt()?
            .max(today)
            .iter_days()
            .take(367)
            .find(|d| self.on(start, *d))
    }
}

/// Whether the text may be about something regular at all.
pub fn mentioned(text: &str) -> bool {
    let text = squash(text);
    [
        "jede",
        "every",
        "each",
        "immer",
        "always",
        "einmal",
        "once",
        "täglich",
        "daily",
        "wöchentlich",
        "weekly",
        "monatlich",
        "monthly",
        "jährlich",
        "yearly",
        "annual",
        "werktag",
        "weekday",
        "workday",
        "arbeitstag",
        "montags",
        "dienstags",
        "mittwochs",
        "donnerstags",
        "freitags",
        "samstags",
        "sonntags",
        "mondays",
        "tuesdays",
        "wednesdays",
        "thursdays",
        "fridays",
        "saturdays",
        "sundays",
    ]
    .iter()
    .any(|w| text.contains(w))
}

fn workday(d: NaiveDate) -> bool {
    !matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

/// Reads words such as "jeden Montag" and returns the rhythm with its first date. `due` is
/// what the text gives as date otherwise. Rhythms Noctado does not have, e.g. every two weeks,
/// are none at all rather than a wrong one.
pub fn read(words: &str, due: Option<NaiveDate>, sent: NaiveDate) -> Option<(Every, NaiveDate)> {
    let w = squash(words);
    let has = |any: &[&str]| any.iter().any(|a| w.contains(a));
    if has(&[
        "alle",
        "zwei",
        "everytwo",
        "other",
        "ander",
        "second",
        "drei",
        "three",
        "third",
        "vier",
        "four",
        "quart",
        "halbj",
        "tägig",
        "fortnight",
        "biweek",
        "bimonth",
        "sechs",
        "six",
        "every2",
        "every3",
        "every4",
        "every6",
    ]) {
        return None;
    }
    let again = has(&[
        "jede", "every", "each", "pro", "einmal", "once", "immer", "always",
    ]);
    let days = named_weekdays(&w);
    let named = |d: &Weekday| {
        let plural = [
            "montags",
            "dienstags",
            "mittwochs",
            "donnerstags",
            "freitags",
            "samstags",
            "sonntags",
        ];
        let english = [
            "mondays",
            "tuesdays",
            "wednesdays",
            "thursdays",
            "fridays",
            "saturdays",
            "sundays",
        ];
        let n = d.num_days_from_monday() as usize;
        has(&[plural[n], english[n]])
    };
    let next = |day: Weekday| {
        sent.iter_days()
            .skip(1)
            .take(7)
            .find(|d| d.weekday() == day)
    };

    if has(&[
        "werktag",
        "werktäglich",
        "arbeitstag",
        "weekday",
        "workday",
        "workingday",
    ]) || (days.len() == 2 && has(&["montagbisfreitag", "mondaytofriday"]))
    {
        return Some((
            Every::Workday,
            sent.iter_days().take(3).find(|d| workday(*d))?,
        ));
    }
    if has(&["jährlich", "yearly", "annual"]) || (again && has(&["jahr", "year"])) {
        // Without a date nobody knows when.
        return Some((Every::Year, due?));
    }
    let number = day_of_month(words);
    let bare = again && days.is_empty() && number.is_some_and(|n| w.ends_with(&n.to_string()));
    if has(&["monatlich", "monthly"]) || (again && has(&["monat", "month"])) || bare {
        // "Jeden ersten Montag im Monat" is no day of the month.
        if !days.is_empty() {
            return None;
        }
        let day = if month_end(words) {
            Some(31)
        } else {
            number.or(has(&["ersten", "first", "anfang"]).then_some(1))
        };
        let Some(day) = day else {
            return Some((Every::Month, due.unwrap_or(sent)));
        };
        // A month with 31 days as start, so that the 31st stays the 31st.
        let first = sent.iter_days().take(93).find(|d| d.day() == day)?;
        return Some((Every::Month, first));
    }
    if has(&["wochenende", "weekend"]) {
        return again
            .then(|| next(Weekday::Sat))
            .flatten()
            .map(|d| (Every::Week, d));
    }
    match days.as_slice() {
        [day] if again || named(day) || has(&["wöchentlich", "weekly"]) => {
            return Some((Every::Week, next(*day)?));
        }
        [] => {}
        _ => return None,
    }
    if has(&["wöchentlich", "weekly"]) || (again && has(&["woche", "week"])) {
        return Some((Every::Week, due.unwrap_or(sent)));
    }
    let daily = again
        && has(&[
            "tag", "day", "morgen", "morning", "mittag", "abend", "evening",
        ]);
    (daily || has(&["täglich", "daily"])).then(|| (Every::Day, due.unwrap_or(sent)))
}

/// By word: "ende" also hides in "ersten des".
fn month_end(words: &str) -> bool {
    words.to_lowercase().split_whitespace().any(|w| {
        ["ende", "end", "monatsende"].contains(&w) || w.starts_with("letzt") || w == "last"
    })
}

/// 5 in "am 5. jedes Monats", but not in "um 5 Uhr".
fn day_of_month(words: &str) -> Option<u32> {
    let tokens: Vec<&str> = words.split_whitespace().collect();
    tokens.iter().enumerate().find_map(|(i, t)| {
        let clock = tokens
            .get(i + 1)
            .is_some_and(|n| n.to_lowercase().starts_with("uhr"));
        let digits = t.trim_end_matches(|c: char| !c.is_ascii_digit());
        // "5." or "5th"; a plain 5 counts something.
        let ordinal = [".", ".,", "st", "nd", "rd", "th"].contains(&&t[digits.len()..]);
        digits
            .parse()
            .ok()
            .filter(|n| (1..=31).contains(n) && ordinal && !clock)
    })
}

/// The time of day in the text as "HH:MM", if there is exactly one.
pub fn clock(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let tokens: Vec<&str> = low
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '?' | '!'))
        .map(|t| t.trim_end_matches('.'))
        .filter(|t| !t.is_empty())
        .collect();
    let mut found: Vec<String> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let after = tokens.get(i + 1).copied().unwrap_or_default();
        let (number, word) = match token.find(|c: char| c.is_ascii_alphabetic()) {
            Some(at) => (&token[..at], &token[at..]),
            None => (*token, after),
        };
        let (h, m) = match number.split_once([':', '.']) {
            Some((h, m)) if m.len() == 2 => (h, m),
            Some(_) => continue,
            None => (number, "0"),
        };
        let (Ok(mut h), Ok(m)) = (h.parse::<u32>(), m.parse::<u32>()) else {
            continue;
        };
        match word {
            "uhr" | "h" => {}
            "am" | "pm" if (1..=12).contains(&h) => {
                h = h % 12 + if word == "pm" { 12 } else { 0 };
            }
            // "14:30" needs no word, "14.30" could be a price or a date.
            _ if number.contains(':') => {}
            _ => continue,
        }
        // "10 bis 12 Uhr" is a period, "bis 12 Uhr" a deadline.
        let period = i > 1
            && matches!(tokens[i - 1], "bis" | "to" | "-" | "–" | "und")
            && tokens[i - 2].starts_with(|c: char| c.is_ascii_digit());
        if h > 23 || m > 59 || period {
            return None;
        }
        found.push(format!("{h:02}:{m:02}"));
    }
    found.dedup();
    let [one] = found.as_slice() else { return None };
    Some(one.clone())
}

/// The first day on or after `from`, for series set by hand without a date.
pub fn first(every: Every, from: NaiveDate) -> NaiveDate {
    let after = |n| from.checked_add_days(Days::new(n)).unwrap_or(from);
    match every {
        Every::Workday => (0..3).map(after).find(|d| workday(*d)).unwrap_or(from),
        _ => from,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn the_31st_comes_back_after_short_months() {
        let start = d("2027-01-31");
        let mut due = start;
        let mut got = Vec::new();
        for _ in 0..3 {
            due = Every::Month.next(start, due, start).unwrap();
            got.push(due.to_string());
        }
        assert_eq!(got, ["2027-02-28", "2027-03-31", "2027-04-30"]);
    }

    #[test]
    fn leap_day_and_workdays() {
        let leap = d("2028-02-29");
        let next = Every::Year.next(leap, leap, leap).unwrap();
        assert_eq!(next, d("2029-02-28"));
        let next = Every::Year.next(leap, d("2031-02-28"), leap).unwrap();
        assert_eq!(next, d("2032-02-29"));
        let friday = d("2026-12-25");
        assert_eq!(
            Every::Workday.next(friday, friday, friday),
            Some(d("2026-12-28"))
        );
    }

    #[test]
    fn missed_dates_are_skipped_and_early_ones_not_repeated() {
        let monday = d("2026-12-07");
        let next = |due, today| Every::Week.next(monday, d(due), d(today)).unwrap();
        assert_eq!(next("2026-12-07", "2026-12-23"), d("2026-12-28"));
        assert_eq!(
            next("2026-12-07", "2026-12-28"),
            d("2026-12-28"),
            "today counts"
        );
        assert_eq!(
            next("2026-12-28", "2026-12-23"),
            d("2027-01-04"),
            "done early"
        );
    }

    #[test]
    fn reads_rhythms() {
        // A Tuesday.
        let sent = d("2026-12-22");
        for (words, every, first) in [
            ("jeden Montag", Every::Week, "2026-12-28"),
            ("freitags", Every::Week, "2026-12-25"),
            ("every Thursday", Every::Week, "2026-12-24"),
            ("wöchentlich", Every::Week, "2026-12-22"),
            ("jeden Mittwoch um 9 Uhr", Every::Week, "2026-12-23"),
            ("jedes Wochenende", Every::Week, "2026-12-26"),
            ("jeden Tag", Every::Day, "2026-12-22"),
            ("täglich", Every::Day, "2026-12-22"),
            ("jeden Morgen", Every::Day, "2026-12-22"),
            ("werktags", Every::Workday, "2026-12-22"),
            ("every weekday", Every::Workday, "2026-12-22"),
            ("Montag bis Freitag", Every::Workday, "2026-12-22"),
            ("monatlich", Every::Month, "2026-12-22"),
            ("jeden 5.", Every::Month, "2027-01-05"),
            ("am 5. jedes Monats", Every::Month, "2027-01-05"),
            ("immer zum Ersten des Monats", Every::Month, "2027-01-01"),
            ("am Ende jedes Monats", Every::Month, "2026-12-31"),
            ("jeden Monat zum Monatsende", Every::Month, "2026-12-31"),
            ("einmal im Monat", Every::Month, "2026-12-22"),
        ] {
            assert_eq!(read(words, None, sent), Some((every, d(first))), "{words}");
        }
        let march = Some(d("2027-03-01"));
        assert_eq!(
            read("jedes Jahr", march, sent),
            Some((Every::Year, d("2027-03-01")))
        );
    }

    #[test]
    fn unknown_rhythms_are_none() {
        for words in [
            "alle zwei Wochen",
            "jeden zweiten Dienstag",
            "every other Friday",
            "every 2 weeks",
            "jeden ersten Montag im Monat",
            "jeden Montag und Donnerstag",
            "vierteljährlich",
            "jedes Quartal",
            "jedes Jahr",
            "bis Montag",
            "diesen Monat",
            "diese Woche",
            "jederzeit",
        ] {
            assert_eq!(read(words, None, d("2026-12-22")), None, "{words}");
        }
    }

    #[test]
    fn reads_one_clear_time() {
        for (text, time) in [
            ("Jana um 14 Uhr anrufen", Some("14:00")),
            ("Call um 9:30", Some("09:30")),
            ("bis 14.30 Uhr", Some("14:30")),
            ("14h Zahnarzt", Some("14:00")),
            ("call Tom at 2pm", Some("14:00")),
            ("at 12 am", Some("00:00")),
            ("bis 12 Uhr", Some("12:00")),
            ("von 10 bis 12 Uhr", None),
            ("um 10 Uhr oder 11 Uhr", None),
            ("Rechnung 14.30 zahlen", None),
            ("am 5.1. liefern", None),
            ("um 25 Uhr", None),
            ("3 Hosen kaufen", None),
        ] {
            assert_eq!(clock(text).as_deref(), time, "{text}");
        }
    }
}
