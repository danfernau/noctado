//! What Noctado read and decided, and what the user made of it. Queries only for looking back.

use chrono::Utc;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::db::{Db, Status, TYPED, VOICE};
use crate::error::{Error, Result};

const SHOWN: usize = 100;
const SNIPPET: usize = 160;
const STATS_DAYS: i64 = 30;

/// One message Noctado has looked at.
#[derive(Debug, Serialize)]
pub struct Read {
    pub id: i64,
    pub author: String,
    pub subject: String,
    /// Beginning of the text, empty once it was forgotten.
    pub snippet: String,
    pub source: String,
    pub sent_at: i64,
    pub mine: bool,
    /// "pending", "done", "skipped" or "failed"
    pub state: String,
    /// Titles of the to-dos made from it.
    pub todos: Vec<String>,
    pub link: bool,
}

/// A to-do in any state, for search and archive.
#[derive(Debug, Serialize)]
pub struct Past {
    pub id: i64,
    pub title: String,
    pub status: String,
    pub author: String,
    pub source: String,
    /// Unix seconds, None for what is open or was closed before Noctado kept track.
    pub closed_at: Option<i64>,
}

/// How good the suggestions of one source were lately.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Quality {
    pub source: String,
    pub accepted: i64,
    pub dismissed: i64,
    /// Accepted, but with another title.
    pub reworded: i64,
    /// Made by hand from a message without a suggestion.
    pub missed: i64,
    /// Answers to "done?".
    pub done_right: i64,
    pub done_wrong: i64,
}

fn matches(query: &str, texts: &[&str]) -> bool {
    // SQLite only knows upper and lower case of A to Z.
    let hay = texts.join(" ").to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|w| hay.contains(w))
}

fn snippet(body: &str) -> String {
    let words = body.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(SNIPPET).collect()
}

impl Db {
    pub fn read_log(&self, query: &str) -> Result<Vec<Read>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT id, author, subject, coalesce(body, ''), source, sent_at, mine, state, url <> ''
             FROM items WHERE source NOT IN (?1, ?2) ORDER BY sent_at DESC, id DESC",
        )?;
        let mut titles = conn.prepare("SELECT title FROM todos WHERE item_id = ?1 ORDER BY id")?;
        let mut rows = q.query([TYPED, VOICE])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let (author, subject, body): (String, String, String) =
                (r.get(1)?, r.get(2)?, r.get(3)?);
            if !matches(query, &[&author, &subject, &body]) {
                continue;
            }
            let id = r.get(0)?;
            out.push(Read {
                id,
                author,
                subject,
                snippet: snippet(&body),
                source: r.get(4)?,
                sent_at: r.get(5)?,
                mine: r.get(6)?,
                state: r.get(7)?,
                todos: titles
                    .query_map([id], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?,
                link: r.get(8)?,
            });
            if out.len() == SHOWN {
                break;
            }
        }
        Ok(out)
    }

    /// Without a query the finished ones, with one everything that fits.
    /// `done`: leaves out what was dismissed, before counting to the limit.
    pub fn past(&self, query: &str, done: bool) -> Result<Vec<Past>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT t.id, t.title, t.status, i.author, i.source, t.closed_at, t.quote
             FROM todos t JOIN items i ON i.id = t.item_id
             WHERE t.same_as IS NULL AND (NOT ?1 OR t.status = 'done')
             ORDER BY t.status IN ('done','dismissed'), t.closed_at DESC, t.id DESC",
        )?;
        let mut rows = q.query([done])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let past = Past {
                id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                author: r.get(3)?,
                source: r.get(4)?,
                closed_at: r.get(5)?,
            };
            let closed = ["done", "dismissed"].contains(&past.status.as_str());
            let quote: String = r.get(6)?;
            let fits = matches(query, &[&past.title, &past.author, &quote]);
            if fits && (closed || !query.trim().is_empty()) {
                out.push(past);
            }
            if out.len() == SHOWN {
                break;
            }
        }
        Ok(out)
    }

    /// Back on the list. Unlike an undo, this also ends the question whether it is done.
    pub fn reopen(&self, id: i64) -> Result<()> {
        self.set_status(id, Status::Open)?;
        self.conn()
            .execute("UPDATE todos SET done_quote = NULL WHERE id = ?1", [id])?;
        Ok(())
    }

    /// A to-do from a message the model found nothing in.
    pub fn add_from(&self, item: i64) -> Result<i64> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let known = tx
            .query_row(
                "SELECT id FROM todos WHERE item_id = ?1 AND by_hand",
                [item],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = known {
            return Ok(id);
        }
        let (subject, body): (String, String) = tx.query_row(
            "SELECT subject, coalesce(body, '') FROM items WHERE id = ?1",
            [item],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let text = snippet(&body);
        let title = [subject.trim(), text.as_str(), "Nachricht ansehen"]
            .into_iter()
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        let title: String = title.chars().take(80).collect();
        tx.execute(
            "INSERT INTO todos (item_id, title, quote, status, quiet_until, by_hand)
             VALUES (?1, ?2, ?3, 'open', ?4, 1)",
            params![item, title, text, Utc::now().timestamp()],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn url_of_message(&self, item: i64) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT url FROM items WHERE id = ?1", [item], |r| r.get(0))
            .optional()?)
    }

    pub fn retry(&self, item: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE items SET state = 'pending', attempts = 0, failure_seen = 0
             WHERE id = ?1 AND state = 'failed' AND body IS NOT NULL",
            [item],
        )?;
        Ok(())
    }

    /// Messages that could not be read and that the user has not seen in the log.
    pub fn count_failed(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM items
             WHERE state = 'failed' AND NOT failure_seen AND source NOT IN (?1, ?2)",
            [TYPED, VOICE],
            |r| r.get(0),
        )?)
    }

    pub fn failures_seen(&self) -> Result<()> {
        self.conn().execute(
            "UPDATE items SET failure_seen = 1 WHERE state = 'failed' AND NOT failure_seen",
            [],
        )?;
        Ok(())
    }

    /// Per source, for the messages of the last month. Merged to-dos and the next ones of a
    /// series were not decided on their own.
    pub fn quality(&self) -> Result<Vec<Quality>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT i.source,
                    sum(NOT by_hand AND status IN ('open','done')),
                    sum(NOT by_hand AND status = 'dismissed'),
                    sum(NOT by_hand AND status IN ('open','done') AND original IS NOT NULL
                        AND original <> title),
                    sum(by_hand),
                    sum(done_quote IS NOT NULL AND NOT done_no AND status = 'done'),
                    sum(done_quote IS NOT NULL AND done_no)
             FROM todos t JOIN items i ON i.id = t.item_id
             WHERE t.same_as IS NULL AND t.follows IS NULL AND i.source NOT IN (?1, ?2)
               AND i.sent_at > ?3
             GROUP BY i.source ORDER BY i.source",
        )?;
        let since = Utc::now().timestamp() - STATS_DAYS * 86_400;
        let rows = q.query_map(params![TYPED, VOICE, since], |r| {
            Ok(Quality {
                source: r.get(0)?,
                accepted: r.get(1)?,
                dismissed: r.get(2)?,
                reworded: r.get(3)?,
                missed: r.get(4)?,
                done_right: r.get(5)?,
                done_wrong: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// For `examples/export.rs`, next to a running Noctado: changes nothing.
    pub fn read_only(path: &std::path::Path) -> Result<Self> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
        let conn = Connection::open_with_flags(path, flags)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 4 {
            return Err(Error::other(crate::i18n::t(
                "Datenbank ist älter. Erst Noctado aktualisieren.",
                "The database is older. Update Noctado first.",
            )));
        }
        Ok(Self::from(conn))
    }

    /// Messages the user has decided on, as cases for `examples/eval.rs`. A message without
    /// any to-do counts as rightly empty.
    pub fn cases(&self) -> Result<Vec<Value>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT id, source, author, subject, coalesce(context, ''), body,
                    date(sent_at, 'unixepoch', 'localtime')
             FROM items i
             WHERE body IS NOT NULL AND state = 'done' AND NOT mine AND source NOT IN (?1, ?2)
               AND NOT EXISTS (SELECT 1 FROM todos t WHERE t.item_id = i.id
                               AND (t.status = 'suggested' OR t.same_as IS NOT NULL))
             ORDER BY sent_at",
        )?;
        let mut wanted = conn.prepare(
            "SELECT title, coalesce(original, title), quote, due, due_time, repeat, by_hand, edited
             FROM todos WHERE item_id = ?1 AND kind = 'asked' AND follows IS NULL
               AND status IN ('open','done')",
        )?;
        let mut rows = q.query([TYPED, VOICE])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let expect = wanted
                .query_map([r.get::<_, i64>(0)?], |t| {
                    let (title, first): (String, String) = (t.get(0)?, t.get(1)?);
                    let quote: String = t.get(2)?;
                    let by_hand: bool = t.get(6)?;
                    // By hand there is no sentence, so any longer word of the title will do.
                    let any: Vec<String> = if by_hand {
                        title
                            .split(|c: char| !c.is_alphanumeric())
                            .filter(|w| w.chars().count() > 3)
                            .map(str::to_lowercase)
                            .collect()
                    } else {
                        vec![first.to_lowercase(), quote.to_lowercase()]
                    };
                    Ok(json!({
                        "any": any,
                        "due": t.get::<_, Option<String>>(3)?,
                        "time": t.get::<_, Option<String>>(4)?,
                        "repeat": t.get::<_, Option<String>>(5)?
                    }))
                })?
                .collect::<rusqlite::Result<Vec<Value>>>()?;
            out.push(json!({
                "source": r.get::<_, String>(1)?,
                "author": r.get::<_, String>(2)?,
                "subject": r.get::<_, String>(3)?,
                "context": r.get::<_, String>(4)?,
                "body": r.get::<_, String>(5)?,
                "sent": r.get::<_, String>(6)?,
                "expect": expect
            }));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{Batch, Message};
    use crate::extract::Found;

    fn db(ids: &[&str]) -> Db {
        let db = Db::memory();
        let messages = ids.iter().map(|id| Message {
            source: "mail".into(),
            external_id: (*id).into(),
            thread_id: (*id).into(),
            author: "Jörg Übel".into(),
            subject: format!("Betreff {id}"),
            body: "Bitte schicken".into(),
            sent_at: Utc::now().timestamp() - 60,
            ..Default::default()
        });
        let batch = Batch {
            messages: messages.collect(),
            cursor: String::new(),
            more: false,
        };
        db.store("c", &batch).unwrap();
        db
    }
    fn found(title: &str) -> Found {
        Found {
            title: title.into(),
            quote: "Bitte schicken".into(),
            ..Default::default()
        }
    }

    #[test]
    fn decisions_become_numbers_and_cases() {
        let db = db(&["1", "2", "3", "4"]);
        for n in 1..=4 {
            let (id, _) = db.next_pending().unwrap().unwrap();
            let todos = if n < 3 { vec![found("Alt")] } else { vec![] };
            db.finish(id, &todos, &[]).unwrap();
        }
        assert_eq!(db.cases().unwrap().len(), 2, "undecided ones are no cases");
        let ids: Vec<i64> = db.todos().unwrap().iter().map(|t| t.id).collect();
        db.set_status(ids[0], Status::Open).unwrap();
        db.rename(ids[0], "Neu").unwrap();
        db.set_status(ids[1], Status::Dismissed).unwrap();
        let item = db.read_log("betreff 4").unwrap()[0].id;
        let new = db.add_from(item).unwrap();
        assert_eq!(db.add_from(item).unwrap(), new, "only once");
        let want = Quality {
            source: "mail".into(),
            accepted: 1,
            dismissed: 1,
            reworded: 1,
            missed: 1,
            ..Default::default()
        };
        assert_eq!(db.quality().unwrap(), [want]);
        let cases = db.cases().unwrap();
        let count: Vec<usize> = cases
            .iter()
            .map(|c| c["expect"].as_array().unwrap().len())
            .collect();
        assert_eq!(count, [1, 0, 0, 1]);
        assert_eq!(cases[0]["expect"][0]["any"][0], "alt");
        assert_eq!(cases[3]["expect"][0]["any"], json!(["betreff"]));
    }

    #[test]
    fn unreadable_messages_show_until_seen_and_can_be_retried() {
        let db = db(&["1"]);
        let (id, _) = db.next_pending().unwrap().unwrap();
        for _ in 0..3 {
            db.failed(id).unwrap();
        }
        assert_eq!(db.count_failed().unwrap(), 1);
        db.failures_seen().unwrap();
        assert_eq!(db.count_failed().unwrap(), 0);
        assert_eq!(db.read_log("").unwrap()[0].state, "failed");
        db.retry(id).unwrap();
        assert_eq!(db.count_pending().unwrap(), 1);
    }

    #[test]
    fn finished_ones_are_found_and_come_back() {
        let db = db(&["1"]);
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("Übergabe planen")], &[]).unwrap();
        let todo = db.todos().unwrap()[0].id;
        assert!(db.past("", false).unwrap().is_empty(), "not finished yet");
        assert_eq!(db.past("übergabe JÖRG", false).unwrap().len(), 1);
        db.set_status(todo, Status::Done).unwrap();
        assert!(db.past("", false).unwrap()[0].closed_at.is_some());
        let done = || db.past("", true).unwrap().len();
        assert_eq!(done(), 1);
        db.set_status(todo, Status::Dismissed).unwrap();
        assert_eq!((done(), db.past("", false).unwrap().len()), (0, 1));
        db.reopen(todo).unwrap();
        assert_eq!(db.todos().unwrap()[0].status, "open");
    }
}
