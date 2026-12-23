use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use chrono::{Local, NaiveDate, Utc};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::connectors::{Batch, Message};
use crate::error::Result;
use crate::extract::{Existing, Found};
use crate::repeat::{self, Every};
use crate::same::Entry;

/// Sources for what the user adds.
pub const TYPED: &str = "typed";
pub const VOICE: &str = "voice";
const MAX_ATTEMPTS: i64 = 3;
/// A chat never ends, so what was finished long ago may be asked for again.
const CHAT_REMEMBERS_SECS: i64 = 3 * 86_400;

pub struct Db(Mutex<Connection>);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Suggested,
    Open,
    Done,
    Dismissed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Self::Suggested => "suggested",
            Self::Open => "open",
            Self::Done => "done",
            Self::Dismissed => "dismissed",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Todo {
    pub id: i64,
    pub title: String,
    pub due: Option<String>,
    /// "HH:MM"
    pub time: Option<String>,
    pub repeat: Option<Every>,
    /// Minutes of the reminder before, None for the usual.
    pub before: Option<i64>,
    pub quote: String,
    pub status: String,
    pub author: String,
    pub source: String,
    pub url: String,
    /// The same task from elsewhere, not listed on its own.
    pub also: Vec<Also>,
}

/// When a to-do is due, as the user sets it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Schedule {
    pub due: Option<NaiveDate>,
    pub time: Option<String>,
    pub repeat: Option<Every>,
    pub before: Option<i64>,
}

/// An open to-do with a date, for the reminders.
#[derive(Debug, Clone)]
pub struct Due {
    pub id: i64,
    pub title: String,
    pub due: String,
    pub time: Option<String>,
    pub before: Option<i64>,
    /// Unix seconds; reminders up to then were shown or came too late to be of use.
    pub quiet_until: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Also {
    pub id: i64,
    pub quote: String,
    pub author: String,
    pub source: String,
    pub url: String,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    #[cfg(test)]
    pub fn memory() -> Self {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA secure_delete = ON;
             CREATE TABLE IF NOT EXISTS items (
               id INTEGER PRIMARY KEY,
               source TEXT NOT NULL,
               external_id TEXT NOT NULL,
               thread_id TEXT NOT NULL,
               author TEXT NOT NULL,
               subject TEXT NOT NULL,
               body TEXT,
               url TEXT NOT NULL,
               sent_at INTEGER NOT NULL,
               state TEXT NOT NULL CHECK (state IN ('pending','done','skipped','failed')),
               attempts INTEGER NOT NULL DEFAULT 0,
               UNIQUE (source, external_id)
             );
             CREATE INDEX IF NOT EXISTS items_pending ON items (sent_at) WHERE state = 'pending';
             CREATE INDEX IF NOT EXISTS items_thread ON items (source, thread_id);
             CREATE INDEX IF NOT EXISTS items_external ON items (external_id);
             CREATE TABLE IF NOT EXISTS todos (
               id INTEGER PRIMARY KEY,
               item_id INTEGER NOT NULL REFERENCES items (id),
               title TEXT NOT NULL,
               due TEXT,
               quote TEXT NOT NULL,
               status TEXT NOT NULL CHECK (status IN ('suggested','open','done','dismissed'))
             );
             CREATE INDEX IF NOT EXISTS todos_item ON todos (item_id);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        // same_as: the to-do on the list that this one repeats.
        let tx = conn.transaction()?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            tx.execute_batch(
                "ALTER TABLE todos ADD COLUMN same_as INTEGER REFERENCES todos (id);
                 CREATE INDEX todos_same ON todos (same_as) WHERE same_as IS NOT NULL;",
            )?;
        }
        // context: earlier lines of a chat.
        if version < 2 {
            tx.execute_batch(
                "ALTER TABLE items ADD COLUMN context TEXT;
                 PRAGMA user_version = 2;",
            )?;
        }
        // repeat_from: first date of the series. follows: the done to-do this is the next one of.
        // edited: date set by the user, the model keeps off.
        if version < 3 {
            tx.execute_batch(
                "ALTER TABLE todos ADD COLUMN due_time TEXT;
                 ALTER TABLE todos ADD COLUMN repeat TEXT;
                 ALTER TABLE todos ADD COLUMN repeat_from TEXT;
                 ALTER TABLE todos ADD COLUMN remind_before INTEGER;
                 ALTER TABLE todos ADD COLUMN quiet_until INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE todos ADD COLUMN edited INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE todos ADD COLUMN follows INTEGER REFERENCES todos (id);
                 CREATE UNIQUE INDEX todos_follows ON todos (follows) WHERE follows IS NOT NULL;
                 UPDATE todos SET quiet_until = unixepoch();
                 PRAGMA user_version = 3;",
            )?;
        }
        tx.commit()?;
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic while holding the lock cannot leave SQLite half-written.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.conn().execute(
                "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
                [key, v],
            )?,
            None => self
                .conn()
                .execute("DELETE FROM settings WHERE key = ?1", [key])?,
        };
        Ok(())
    }

    /// Stores messages and cursor in one transaction. Known messages are ignored, also
    /// when another source brought them: the same mail has the same id everywhere.
    pub fn store(&self, cursor_key: &str, batch: &Batch) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for m in &batch.messages {
            tx.execute(
                "INSERT OR IGNORE INTO items
                   (source, external_id, thread_id, author, subject, body, url, sent_at, state, context)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10
                 WHERE NOT EXISTS (SELECT 1 FROM items WHERE external_id = ?2)",
                params![
                    m.source,
                    m.external_id,
                    m.thread_id,
                    m.author,
                    m.subject,
                    (!m.bulk).then_some(&m.body),
                    m.url,
                    m.sent_at,
                    if m.bulk { "skipped" } else { "pending" },
                    (!m.bulk && !m.context.is_empty()).then_some(&m.context),
                ],
            )?;
        }
        tx.execute(
            "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2",
            [cursor_key, &batch.cursor],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn knows(&self, external_id: &str) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM items WHERE external_id = ?1)",
            [external_id],
            |r| r.get(0),
        )?)
    }

    /// External id and time of the newest message of a conversation.
    pub fn last_in_thread(&self, source: &str, thread: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT external_id, sent_at FROM items WHERE source = ?1 AND thread_id = ?2
                 ORDER BY sent_at DESC, id DESC LIMIT 1",
                [source, thread],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    /// The user's own notes first, they are waiting for them. Then oldest first,
    /// so replies are read after the message they answer.
    pub fn next_pending(&self) -> Result<Option<(i64, Message)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, external_id, thread_id, author, subject, body, url, sent_at, source, context
                 FROM items WHERE state = 'pending'
                 ORDER BY source IN ('typed','voice') DESC, sent_at, id LIMIT 1",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        Message {
                            source: r.get(8)?,
                            external_id: r.get(1)?,
                            thread_id: r.get(2)?,
                            author: r.get(3)?,
                            subject: r.get(4)?,
                            body: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                            context: r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                            url: r.get(6)?,
                            sent_at: r.get(7)?,
                            bulk: false,
                        },
                    ))
                },
            )
            .optional()?)
    }

    /// Everything ever suggested in this thread, including dismissed ones:
    /// a reply must not bring back what the user already threw away.
    pub fn thread_todos(&self, m: &Message) -> Result<Vec<Existing>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT t.id, t.title FROM todos t JOIN items i ON i.id = t.item_id
             WHERE i.source = ?1 AND i.thread_id = ?2
               AND NOT EXISTS (SELECT 1 FROM todos n WHERE n.follows = t.id)
               AND (i.source <> 'teams' OR t.status IN ('suggested','open') OR i.sent_at > ?3)
             ORDER BY t.id DESC LIMIT 20",
        )?;
        let recent = m.sent_at - CHAT_REMEMBERS_SECS;
        let rows = q.query_map(params![m.source, m.thread_id, recent], |r| {
            Ok(Existing {
                id: r.get(0)?,
                title: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What is on the list, to compare a new to-do with. Without the item it comes from.
    pub fn entries(&self, except_item: i64) -> Result<Vec<Entry>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT t.id, t.title, t.due, t.quote, i.author, i.subject, t.repeat IS NOT NULL
             FROM todos t JOIN items i ON i.id = t.item_id
             WHERE t.status IN ('suggested','open') AND t.same_as IS NULL AND i.id <> ?1",
        )?;
        let rows = q.query_map([except_item], |r| {
            Ok(Entry {
                id: r.get(0)?,
                title: r.get(1)?,
                due: r.get(2)?,
                quote: r.get(3)?,
                author: r.get(4)?,
                subject: r.get(5)?,
                repeat: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Result of one extraction: new suggestions, moved dates, item closed.
    pub fn finish(&self, item_id: i64, found: &[Found]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for f in found {
            if let Some(id) = f.existing_id {
                // A series and a date set by the user stay as they are.
                tx.execute(
                    "UPDATE todos SET due_time = CASE WHEN due = ?2 THEN coalesce(?3, due_time) ELSE ?3 END,
                       due = ?2, repeat = ?4, repeat_from = iif(?4 IS NULL, NULL, ?2)
                     WHERE id = (SELECT coalesce(same_as, id) FROM todos WHERE id = ?1)
                       AND status IN ('suggested','open')
                       AND ?2 IS NOT NULL AND repeat IS NULL AND NOT edited",
                    params![id, f.due, f.time, f.every.map(Every::as_str)],
                )?;
                continue;
            }
            let new = insert(&tx, item_id, f, &f.quote, Status::Suggested)?;
            if let Some(other) = f.same_as {
                merge(&tx, new, other)?;
            }
        }
        tx.execute("UPDATE items SET state = 'done' WHERE id = ?1", [item_id])?;
        tx.commit()?;
        Ok(())
    }

    /// The user's own to-do. Shown at once; the model adds date and wording later.
    pub fn add(&self, text: &str, source: &str, now: i64) -> Result<i64> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let id = format!("{:032x}", rand::random::<u128>());
        tx.execute(
            "INSERT INTO items (source, external_id, thread_id, author, subject, body, url, sent_at, state)
             VALUES (?1, ?2, ?2, '', '', ?3, '', ?4, 'pending')",
            params![source, id, text, now],
        )?;
        tx.execute(
            "INSERT INTO todos (item_id, title, quote, status, quiet_until)
             VALUES (last_insert_rowid(), ?1, ?2, 'open', ?3)",
            params![text.trim_end_matches('.'), text, now],
        )?;
        let todo = tx.last_insert_rowid();
        tx.commit()?;
        Ok(todo)
    }

    /// Typed titles stay as typed and only get a date. Dictated ones are tidied and split.
    pub fn refine(&self, item_id: i64, voice: bool, found: &[Found]) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let own = tx
            .query_row(
                "SELECT id FROM todos WHERE item_id = ?1 AND status = 'open'",
                [item_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()?;
        // Finished before the model got to it: leave it alone.
        if let (Some(own), Some((first, more))) = (own, found.split_first()) {
            tx.execute(
                // Unless the user has reworded it since.
                "UPDATE todos SET title = ?3
                 WHERE id = ?1 AND ?2 AND title = rtrim(quote, '.')",
                params![own, voice, first.title],
            )?;
            tx.execute(
                "UPDATE todos SET due = ?2, due_time = ?3, repeat = ?4,
                   repeat_from = iif(?4 IS NULL, NULL, ?2)
                 WHERE id = ?1 AND NOT edited",
                params![own, first.due, first.time, first.every.map(Every::as_str)],
            )?;
            if let Some(other) = first.same_as {
                merge(&tx, own, other)?;
            }
            for f in more.iter().filter(|_| voice) {
                let note: String =
                    tx.query_row("SELECT body FROM items WHERE id = ?1", [item_id], |r| {
                        r.get(0)
                    })?;
                let new = insert(&tx, item_id, f, &note, Status::Open)?;
                if let Some(other) = f.same_as {
                    merge(&tx, new, other)?;
                }
            }
        }
        tx.execute("UPDATE items SET state = 'done' WHERE id = ?1", [item_id])?;
        tx.commit()?;
        Ok(())
    }

    /// One bad message must not block the queue forever.
    pub fn failed(&self, item_id: i64) -> Result<()> {
        self.conn().execute(
            "UPDATE items SET attempts = attempts + 1,
               state = CASE WHEN attempts + 1 >= ?2 THEN 'failed' ELSE state END
             WHERE id = ?1",
            [item_id, MAX_ATTEMPTS],
        )?;
        Ok(())
    }

    pub fn todos(&self) -> Result<Vec<Todo>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT t.id, t.title, t.due, t.quote, t.status, i.author, i.source, i.url,
                    t.due_time, t.repeat, t.remind_before
             FROM todos t JOIN items i ON i.id = t.item_id
             WHERE t.status IN ('suggested','open') AND t.same_as IS NULL
             ORDER BY t.status = 'open', t.due IS NULL, t.due, t.due_time IS NULL, t.due_time, t.id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Todo {
                id: r.get(0)?,
                title: r.get(1)?,
                due: r.get(2)?,
                quote: r.get(3)?,
                status: r.get(4)?,
                author: r.get(5)?,
                source: r.get(6)?,
                url: r.get(7)?,
                time: r.get(8)?,
                repeat: every(r.get(9)?),
                before: r.get(10)?,
                also: Vec::new(),
            })
        })?;
        let mut todos: Vec<Todo> = rows.collect::<rusqlite::Result<_>>()?;
        let mut q = conn.prepare(
            "SELECT t.same_as, t.id, t.quote, i.author, i.source, i.url
             FROM todos t JOIN items i ON i.id = t.item_id
             WHERE t.same_as IS NOT NULL ORDER BY t.id",
        )?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let of: i64 = r.get(0)?;
            if let Some(todo) = todos.iter_mut().find(|t| t.id == of) {
                todo.also.push(Also {
                    id: r.get(1)?,
                    quote: r.get(2)?,
                    author: r.get(3)?,
                    source: r.get(4)?,
                    url: r.get(5)?,
                });
            }
        }
        Ok(todos)
    }

    /// Merged by mistake: back on the list as a to-do of its own.
    pub fn split(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("UPDATE todos SET same_as = NULL WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn url_of(&self, todo_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT i.url FROM todos t JOIN items i ON i.id = t.item_id WHERE t.id = ?1",
                [todo_id],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Finishing a regular to-do puts the next one on the list, undoing takes it back.
    pub fn set_status(&self, id: i64, status: Status) -> Result<()> {
        self.set_status_on(id, status, Local::now().date_naive())
    }

    fn set_status_on(&self, id: i64, status: Status, today: NaiveDate) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        // Nobody needs a reminder for a moment that passed before they accepted the to-do.
        tx.execute(
            "UPDATE todos SET status = ?2, quiet_until = max(quiet_until, ?3) WHERE id = ?1",
            params![id, status.as_str(), Utc::now().timestamp()],
        )?;
        if status == Status::Done {
            follow(&tx, id, today)?;
        } else {
            let next = tx
                .query_row(
                    "SELECT id FROM todos WHERE follows = ?1 AND status = 'open'",
                    [id],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            if let Some(next) = next {
                // What was merged into it in the meantime moves along.
                tx.execute(
                    "UPDATE todos SET same_as = ?1 WHERE same_as = ?2",
                    [id, next],
                )?;
                tx.execute("DELETE FROM todos WHERE id = ?1", [next])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn rename(&self, id: i64, title: &str) -> Result<()> {
        self.conn().execute(
            "UPDATE todos SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(())
    }

    /// The user's own date. From now on the model leaves it alone.
    pub fn schedule(&self, id: i64, s: &Schedule) -> Result<()> {
        let today = Local::now().date_naive();
        let due = s.due.or(s.repeat.map(|e| repeat::first(e, today)));
        // Without a date there is nothing to be on time for.
        let time = due.and(s.time.as_deref());
        // The same series with the same date keeps its start, see `Every::next`.
        self.conn().execute(
            "UPDATE todos SET
               repeat_from = CASE WHEN ?4 IS NULL THEN NULL
                 WHEN repeat = ?4 AND due = ?2 THEN repeat_from ELSE ?2 END,
               due = ?2, due_time = ?3, repeat = ?4, remind_before = ?5,
               edited = 1, quiet_until = ?6
             WHERE id = ?1",
            params![
                id,
                due.map(|d| d.to_string()),
                time,
                s.repeat.map(Every::as_str),
                s.before,
                Utc::now().timestamp()
            ],
        )?;
        Ok(())
    }

    pub fn due(&self) -> Result<Vec<Due>> {
        let conn = self.conn();
        let mut q = conn.prepare(
            "SELECT id, title, due, due_time, remind_before, quiet_until FROM todos
             WHERE status = 'open' AND same_as IS NULL AND due IS NOT NULL
             ORDER BY due, due_time",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Due {
                id: r.get(0)?,
                title: r.get(1)?,
                due: r.get(2)?,
                time: r.get(3)?,
                before: r.get(4)?,
                quiet_until: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn reminded(&self, ids: &[i64], now: i64) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE todos SET quiet_until = ?2 WHERE id = ?1",
                [*id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn count_suggested(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM todos WHERE status = 'suggested' AND same_as IS NULL",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn count_pending(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM items WHERE state = 'pending'",
            [],
            |r| r.get(0),
        )?)
    }

    /// Messages still to be read, without the user's own notes.
    pub fn count_unread(&self) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM items
             WHERE state = 'pending' AND source NOT IN ('typed','voice')",
            [],
            |r| r.get(0),
        )?)
    }

    /// Drops raw text once it is no longer needed. The quote stays with its to-do.
    pub fn forget_before(&self, unix: i64) -> Result<usize> {
        Ok(self.conn().execute(
            "UPDATE items SET body = NULL, context = NULL
             WHERE body IS NOT NULL AND sent_at < ?1 AND state <> 'pending'",
            [unix],
        )?)
    }
}

fn every(column: Option<String>) -> Option<Every> {
    column.as_deref().and_then(Every::parse)
}

fn insert(
    tx: &Transaction,
    item: i64,
    f: &Found,
    quote: &str,
    status: Status,
) -> rusqlite::Result<i64> {
    tx.execute(
        "INSERT INTO todos (item_id, title, due, due_time, repeat, repeat_from, quote, status, quiet_until)
         VALUES (?1, ?2, ?3, ?4, ?5, iif(?5 IS NULL, NULL, ?3), ?6, ?7, ?8)",
        params![
            item,
            f.title,
            f.due,
            f.time,
            f.every.map(Every::as_str),
            quote,
            status.as_str(),
            Utc::now().timestamp()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Puts the next one of a finished regular to-do on the list, once.
fn follow(tx: &Transaction, id: i64, today: NaiveDate) -> Result<()> {
    let series = tx
        .query_row(
            "SELECT repeat, repeat_from, due FROM todos t
             WHERE id = ?1 AND repeat IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM todos n WHERE n.follows = t.id)",
            [id],
            |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
        .optional()?;
    let Some((rhythm, start, due)) = series else {
        return Ok(());
    };
    let (Some(every), Ok(start), Ok(due)) = (every(rhythm), start.parse(), due.parse()) else {
        return Ok(());
    };
    if let Some(next) = every.next(start, due, today) {
        tx.execute(
            "INSERT INTO todos (item_id, title, due, due_time, repeat, repeat_from, remind_before,
                                quote, status, edited, follows, quiet_until)
             SELECT item_id, title, ?2, due_time, repeat, repeat_from, remind_before,
                    quote, 'open', edited, id, ?3 FROM todos WHERE id = ?1",
            params![id, next.to_string(), Utc::now().timestamp()],
        )?;
    }
    Ok(())
}

/// Keeps one of two to-dos for the same task on the list and hangs the other below it.
/// What is already there stays, except that the user's own note takes in a suggestion.
fn merge(tx: &Transaction, new: i64, other: i64) -> rusqlite::Result<()> {
    let status = |id: i64| {
        tx.query_row(
            "SELECT status FROM todos
             WHERE id = ?1 AND same_as IS NULL AND status IN ('suggested','open')",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()
    };
    // Finished or dismissed while the model was reading.
    let (Some(mine), Some(theirs)) = (status(new)?, status(other)?) else {
        return Ok(());
    };
    let (keep, hide) = if mine == "open" && theirs == "suggested" {
        (new, other)
    } else {
        (other, new)
    };
    tx.execute(
        "UPDATE todos SET same_as = ?1 WHERE id = ?2 OR same_as = ?2",
        [keep, hide],
    )?;
    // A date or rhythm only the other one has is kept, unless the user decided.
    tx.execute(
        "UPDATE todos SET (due, due_time, repeat, repeat_from) =
           (SELECT due, due_time, repeat, repeat_from FROM todos WHERE id = ?2)
         WHERE id = ?1 AND NOT edited AND repeat IS NULL
           AND (due IS NULL OR (SELECT repeat FROM todos WHERE id = ?2) IS NOT NULL)",
        [keep, hide],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: &str, sent_at: i64) -> Message {
        Message {
            source: "outlook".into(),
            external_id: id.into(),
            thread_id: "t".into(),
            author: "Jana".into(),
            subject: "Angebot".into(),
            body: "Bitte schicken".into(),
            context: String::new(),
            url: "https://outlook.office.com/x".into(),
            sent_at,
            bulk: false,
        }
    }
    fn batch(messages: Vec<Message>, cursor: &str) -> Batch {
        Batch {
            messages,
            cursor: cursor.into(),
            more: false,
        }
    }
    fn found(title: &str, due: Option<&str>, existing_id: Option<i64>) -> Found {
        Found {
            title: title.into(),
            deadline: None,
            due: due.map(Into::into),
            quote: "Bitte schicken".into(),
            existing_id,
            ..Default::default()
        }
    }

    #[test]
    fn same_message_twice_is_stored_once() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        db.store("c", &batch(vec![msg("1", 1), msg("2", 2)], "b"))
            .unwrap();
        assert_eq!(db.count_pending().unwrap(), 2);
        assert_eq!(db.get("c").unwrap().as_deref(), Some("b"));
    }

    #[test]
    fn processed_message_does_not_come_back_as_pending() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", None, None)]).unwrap();
        db.store("c", &batch(vec![msg("1", 1)], "b")).unwrap();
        assert!(db.next_pending().unwrap().is_none());
        assert_eq!(db.todos().unwrap().len(), 1);
    }

    #[test]
    fn survives_restart() {
        let path = std::env::temp_dir().join(format!("nox-test-{}.db", rand::random::<u64>()));
        {
            let db = Db::open(&path).unwrap();
            db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.count_pending().unwrap(), 1);
        assert_eq!(db.get("c").unwrap().as_deref(), Some("a"));
        drop(db);
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", path.display()));
        }
    }

    #[test]
    fn reply_moves_date_but_never_revives_dismissed() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1), msg("2", 2)], "a"))
            .unwrap();
        let (id, m) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", Some("2026-12-23"), None)])
            .unwrap();
        let todo = db.todos().unwrap()[0].id;
        assert_eq!(db.thread_todos(&m).unwrap().len(), 1);

        db.finish(id, &[found("A", Some("2026-12-24"), Some(todo))])
            .unwrap();
        assert_eq!(db.todos().unwrap()[0].due.as_deref(), Some("2026-12-24"));

        db.set_status(todo, Status::Dismissed).unwrap();
        db.finish(id, &[found("A", Some("2026-12-25"), Some(todo))])
            .unwrap();
        assert!(db.todos().unwrap().is_empty());
        assert_eq!(
            db.thread_todos(&m).unwrap().len(),
            1,
            "dismissed stays known"
        );
    }

    #[test]
    fn own_todos_are_open_at_once_and_read_first() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        db.add("Mama morgen anrufen", TYPED, 100).unwrap();
        assert_eq!(
            (db.count_pending().unwrap(), db.count_unread().unwrap()),
            (2, 1)
        );
        assert_eq!(db.todos().unwrap()[0].status, "open");
        let (id, m) = db.next_pending().unwrap().unwrap();
        assert_eq!(m.source, TYPED);
        let two = [
            found("Mama anrufen", Some("2026-12-23"), None),
            found("B", None, None),
        ];
        db.refine(id, false, &two).unwrap();
        let todos = db.todos().unwrap();
        assert_eq!(todos.len(), 1);
        assert_eq!(todos[0].title, "Mama morgen anrufen", "typed words stay");
        assert_eq!(todos[0].due.as_deref(), Some("2026-12-23"));
    }

    fn same(title: &str, due: Option<&str>, id: i64) -> Found {
        Found {
            same_as: Some(id),
            ..found(title, due, None)
        }
    }

    #[test]
    fn the_same_mail_from_two_sources_is_stored_once() {
        let db = Db::memory();
        let copy = Message {
            source: "mail".into(),
            ..msg("1", 1)
        };
        db.store("a", &batch(vec![msg("1", 1)], "x")).unwrap();
        db.store("b", &batch(vec![copy], "y")).unwrap();
        assert_eq!(db.count_pending().unwrap(), 1);
        assert!(db.knows("1").unwrap());
    }

    #[test]
    fn repeated_task_hangs_below_the_first_and_can_be_split() {
        let db = Db::memory();
        let elsewhere = Message {
            thread_id: "u".into(),
            ..msg("2", 2)
        };
        db.store("c", &batch(vec![msg("1", 1), elsewhere], "a"))
            .unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", None, None)]).unwrap();
        let first = db.todos().unwrap()[0].id;

        let (id, m) = db.next_pending().unwrap().unwrap();
        assert_eq!(db.entries(id).unwrap().len(), 1);
        db.finish(id, &[same("A again", Some("2026-12-23"), first)])
            .unwrap();
        let todos = db.todos().unwrap();
        assert_eq!((todos.len(), todos[0].also.len()), (1, 1));
        assert_eq!(todos[0].due.as_deref(), Some("2026-12-23"), "date is kept");
        assert_eq!(db.count_suggested().unwrap(), 1);

        // A reply in the second conversation moves the one on the list.
        let known = db.thread_todos(&m).unwrap()[0].id;
        db.finish(id, &[found("A", Some("2026-12-24"), Some(known))])
            .unwrap();
        assert_eq!(db.todos().unwrap()[0].due.as_deref(), Some("2026-12-24"));

        db.set_status(first, Status::Done).unwrap();
        assert!(db.todos().unwrap().is_empty(), "both are done");
        db.set_status(first, Status::Suggested).unwrap();
        db.split(known).unwrap();
        assert_eq!(db.todos().unwrap().len(), 2);
    }

    #[test]
    fn own_note_takes_in_a_suggestion_but_joins_an_open_todo() {
        for (before, stays) in [(Status::Suggested, "note"), (Status::Open, "A")] {
            let db = Db::memory();
            db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
            let (id, _) = db.next_pending().unwrap().unwrap();
            db.finish(id, &[found("A", Some("2026-12-23"), None)])
                .unwrap();
            let first = db.todos().unwrap()[0].id;
            db.set_status(first, before).unwrap();
            db.add("note", TYPED, 5).unwrap();
            let (id, _) = db.next_pending().unwrap().unwrap();
            db.refine(id, false, &[same("note", None, first)]).unwrap();
            let todos = db.todos().unwrap();
            assert_eq!((todos.len(), &todos[0].title[..]), (1, stays));
            assert_eq!(todos[0].status, "open");
            assert_eq!(todos[0].due.as_deref(), Some("2026-12-23"));
            assert_eq!(todos[0].also.len(), 1);
        }
    }

    #[test]
    fn a_todo_finished_in_the_meantime_takes_nothing_in() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1), msg("2", 2)], "a"))
            .unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", None, None)]).unwrap();
        let first = db.todos().unwrap()[0].id;
        db.set_status(first, Status::Done).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[same("B", None, first)]).unwrap();
        assert_eq!(db.todos().unwrap()[0].title, "B");
    }

    #[test]
    fn opens_a_database_from_before_merging() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, source TEXT NOT NULL,
               external_id TEXT NOT NULL, thread_id TEXT NOT NULL, author TEXT NOT NULL,
               subject TEXT NOT NULL, body TEXT, url TEXT NOT NULL, sent_at INTEGER NOT NULL,
               state TEXT NOT NULL, attempts INTEGER NOT NULL DEFAULT 0,
               UNIQUE (source, external_id));
             CREATE TABLE todos (id INTEGER PRIMARY KEY, item_id INTEGER NOT NULL,
               title TEXT NOT NULL, due TEXT, quote TEXT NOT NULL, status TEXT NOT NULL);
             INSERT INTO items VALUES (1,'mail','x','x','','',NULL,'',1,'done',0);
             INSERT INTO todos VALUES (1,1,'A',NULL,'A','open');",
        )
        .unwrap();
        let db = Db::init(conn).unwrap();
        assert_eq!(db.todos().unwrap()[0].title, "A");
        // The second start must not migrate again.
        let conn = db.0.into_inner().unwrap();
        assert_eq!(Db::init(conn).unwrap().todos().unwrap().len(), 1);
    }

    #[test]
    fn dictation_is_split_unless_already_done() {
        let two = [found("A", None, None), found("B", Some("2026-12-23"), None)];
        let db = Db::memory();
        db.add("a und b", VOICE, 1).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.refine(id, true, &two).unwrap();
        let todos = db.todos().unwrap();
        assert_eq!(
            todos.iter().map(|t| &t.title[..]).collect::<Vec<_>>(),
            ["B", "A"]
        );
        assert_eq!(todos[0].quote, "a und b");

        let db = Db::memory();
        let todo = db.add("a und b", VOICE, 1).unwrap();
        db.set_status(todo, Status::Done).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.refine(id, true, &two).unwrap();
        assert!(db.todos().unwrap().is_empty());
    }

    #[test]
    fn a_chat_forgets_finished_todos_after_days_and_keeps_context() {
        let chat = |id: &str, sent_at| Message {
            source: "teams".into(),
            context: "Vorher".into(),
            ..msg(id, sent_at)
        };
        let db = Db::memory();
        db.store("c", &batch(vec![chat("1", 0)], "a")).unwrap();
        let (id, m) = db.next_pending().unwrap().unwrap();
        assert_eq!(m.context, "Vorher");
        db.finish(id, &[found("A", None, None)]).unwrap();
        let later = chat("2", CHAT_REMEMBERS_SECS + 1);
        assert_eq!(db.thread_todos(&later).unwrap().len(), 1, "still open");
        let todo = db.todos().unwrap()[0].id;
        db.set_status(todo, Status::Done).unwrap();
        assert_eq!(db.thread_todos(&chat("2", 60)).unwrap().len(), 1);
        assert!(db.thread_todos(&later).unwrap().is_empty());
        let last = db.last_in_thread("teams", "t").unwrap();
        assert_eq!(last, Some(("1".into(), 0)));
    }

    #[test]
    fn gives_up_on_a_broken_message() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        for _ in 0..MAX_ATTEMPTS {
            let (id, _) = db.next_pending().unwrap().unwrap();
            db.failed(id).unwrap();
        }
        assert!(db.next_pending().unwrap().is_none());
    }

    /// A regular to-do, accepted.
    fn series(db: &Db, every: Every, due: &str) -> i64 {
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        let f = Found {
            every: Some(every),
            time: Some("14:00".into()),
            ..found("A", Some(due), None)
        };
        db.finish(id, &[f]).unwrap();
        let todo = db.todos().unwrap()[0].id;
        db.set_status(todo, Status::Open).unwrap();
        todo
    }
    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn done_brings_the_next_one_and_undo_takes_it_back() {
        let db = Db::memory();
        let first = series(&db, Every::Month, "2027-01-31");
        let today = day("2027-01-30");
        db.set_status_on(first, Status::Done, today).unwrap();
        db.set_status_on(first, Status::Done, today).unwrap();
        let todos = db.todos().unwrap();
        assert_eq!(todos.len(), 1, "twice done is one next");
        assert_eq!(todos[0].due.as_deref(), Some("2027-02-28"));
        assert_eq!(todos[0].time.as_deref(), Some("14:00"));
        assert_eq!(todos[0].status, "open");

        db.set_status_on(todos[0].id, Status::Done, today).unwrap();
        assert_eq!(db.todos().unwrap()[0].due.as_deref(), Some("2027-03-31"));
        db.set_status_on(todos[0].id, Status::Open, today).unwrap();
        db.set_status_on(first, Status::Open, today).unwrap();
        let todos = db.todos().unwrap();
        assert_eq!((todos.len(), todos[0].id), (1, first));
    }

    #[test]
    fn a_mail_about_a_series_changes_and_adds_nothing() {
        let db = Db::memory();
        let first = series(&db, Every::Week, "2026-12-28");
        db.set_status_on(first, Status::Done, day("2026-12-28"))
            .unwrap();
        let known = db.thread_todos(&msg("2", 2)).unwrap();
        assert_eq!(known.len(), 1, "only the current one");
        let next = known[0].id;
        db.store("c", &batch(vec![msg("2", 2)], "b")).unwrap();
        let (item, _) = db.next_pending().unwrap().unwrap();
        db.finish(item, &[found("A", Some("2026-12-30"), Some(next))])
            .unwrap();
        let todos = db.todos().unwrap();
        assert_eq!(
            (todos.len(), todos[0].due.as_deref()),
            (1, Some("2027-01-04"))
        );
        assert!(db.entries(0).unwrap()[0].repeat);

        // Undo while something hangs below the next one.
        db.add("note", TYPED, 5).unwrap();
        let (own, _) = db.next_pending().unwrap().unwrap();
        db.refine(own, false, &[same("note", None, next)]).unwrap();
        db.set_status(first, Status::Open).unwrap();
        let todos = db.todos().unwrap();
        assert_eq!((todos.len(), todos[0].also.len()), (1, 1));
    }

    #[test]
    fn the_users_date_wins_over_the_model() {
        let db = Db::memory();
        let todo = db.add("Mama morgen anrufen", TYPED, 100).unwrap();
        let mine = Schedule {
            due: Some(day("2027-01-05")),
            time: Some("18:00".into()),
            before: Some(60),
            ..Default::default()
        };
        db.schedule(todo, &mine).unwrap();
        let (item, _) = db.next_pending().unwrap().unwrap();
        db.refine(item, false, &[found("x", Some("2026-12-23"), None)])
            .unwrap();
        db.finish(item, &[found("x", Some("2026-12-24"), Some(todo))])
            .unwrap();
        let t = &db.todos().unwrap()[0];
        assert_eq!(t.due.as_deref(), Some("2027-01-05"));
        assert_eq!((t.time.as_deref(), t.before), (Some("18:00"), Some(60)));

        // Cleared is the user's decision as well, and takes the time along.
        let none = Schedule {
            time: Some("18:00".into()),
            ..Default::default()
        };
        db.schedule(todo, &none).unwrap();
        let t = &db.todos().unwrap()[0];
        assert_eq!((&t.due, &t.time), (&None, &None));
        assert!(db.due().unwrap().is_empty());
    }

    #[test]
    fn the_users_wording_wins_over_the_model() {
        let db = Db::memory();
        let todo = db.add("ich muss einkaufen.", VOICE, 1).unwrap();
        db.rename(todo, "Milch holen").unwrap();
        let (item, _) = db.next_pending().unwrap().unwrap();
        db.refine(item, true, &[found("Einkaufen", Some("2026-12-23"), None)])
            .unwrap();
        let t = &db.todos().unwrap()[0];
        assert_eq!(
            (&t.title[..], t.due.as_deref()),
            ("Milch holen", Some("2026-12-23"))
        );
    }

    #[test]
    fn ending_a_series_and_keeping_its_start() {
        let db = Db::memory();
        let first = series(&db, Every::Month, "2027-01-31");
        db.set_status_on(first, Status::Done, day("2027-01-31"))
            .unwrap();
        let next = db.todos().unwrap()[0].id;
        let mut s = Schedule {
            due: Some(day("2027-02-28")),
            repeat: Some(Every::Month),
            ..Default::default()
        };
        // Only the time changed: March has 31 days again.
        db.schedule(next, &s).unwrap();
        db.set_status_on(next, Status::Done, day("2027-02-28"))
            .unwrap();
        let t = db.todos().unwrap().remove(0);
        assert_eq!(t.due.as_deref(), Some("2027-03-31"));
        s.repeat = None;
        db.schedule(t.id, &s).unwrap();
        db.set_status(t.id, Status::Done).unwrap();
        assert!(db.todos().unwrap().is_empty());
    }

    #[test]
    fn only_accepted_todos_remind_and_only_once() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1)], "a")).unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", Some("2027-01-05"), None)])
            .unwrap();
        assert!(db.due().unwrap().is_empty(), "still a suggestion");
        let todo = db.todos().unwrap()[0].id;
        db.set_status(todo, Status::Open).unwrap();
        assert!(
            db.due().unwrap()[0].quiet_until > 0,
            "nothing from the past"
        );
        let later = Utc::now().timestamp() + 1000;
        db.reminded(&[todo], later).unwrap();
        assert_eq!(db.due().unwrap()[0].quiet_until, later);
    }

    #[test]
    fn a_regular_request_makes_the_known_todo_regular() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1), msg("2", 2)], "a"))
            .unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", Some("2026-12-23"), None)])
            .unwrap();
        let first = db.todos().unwrap()[0].id;
        let (id, _) = db.next_pending().unwrap().unwrap();
        let weekly = Found {
            every: Some(Every::Week),
            ..same("A", Some("2026-12-28"), first)
        };
        db.finish(id, &[weekly]).unwrap();
        let t = &db.todos().unwrap()[0];
        assert_eq!((t.id, t.repeat), (first, Some(Every::Week)));
        assert_eq!(t.due.as_deref(), Some("2026-12-28"));
    }

    #[test]
    fn forgets_old_text_but_not_unread_items() {
        let db = Db::memory();
        db.store("c", &batch(vec![msg("1", 1), msg("2", 2)], "a"))
            .unwrap();
        let (id, _) = db.next_pending().unwrap().unwrap();
        db.finish(id, &[found("A", None, None)]).unwrap();
        assert_eq!(db.forget_before(100).unwrap(), 1);
        assert_eq!(db.todos().unwrap()[0].quote, "Bitte schicken");
        assert_eq!(db.next_pending().unwrap().unwrap().1.body, "Bitte schicken");
    }

    #[test]
    fn bulk_mail_is_skipped_without_keeping_text() {
        let db = Db::memory();
        let m = Message {
            bulk: true,
            ..msg("1", 1)
        };
        db.store("c", &batch(vec![m], "a")).unwrap();
        assert_eq!(db.count_pending().unwrap(), 0);
    }
}
