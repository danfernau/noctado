//! The background loop: fetch mail, let the model read it, tidy up, sleep.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::Notify;

use crate::connectors::apple_mail::AppleMail;
use crate::connectors::microsoft::{Access, Graph};
use crate::connectors::outlook::Folder;
use crate::connectors::{Batch, Message, outlook, teams};
use crate::db::{Db, TYPED, VOICE};
use crate::error::{Error, Result};
use crate::extract::{Found, Kind};
use crate::llm::Llm;
use crate::model::{QWEN_4B, installed};
use crate::same::{self, Entry};
use crate::{extract, keychain, outgoing, settle};

const EVERY: Duration = Duration::from_secs(120);
const KEEP_TEXT_DAYS: i64 = 30;
/// The first check of Mail and Teams looks this far back. Later ones for Mail overlap by
/// as much, for mail that Mail itself received late; known messages are skipped.
const MAIL_WINDOW_SECS: i64 = 86_400;
const MAIL_BATCH: usize = 10;

pub const CURSOR: &str = "outlook_cursor";
/// The same for sent mail.
pub const SENT_CURSOR: &str = "outlook_sent_cursor";
pub const CLIENT_ID: &str = "outlook_client_id";
pub const ACCOUNT: &str = "outlook_account";
/// Set while Apple Mail is connected.
pub const MAIL: &str = "mail";
/// Unix seconds of the last complete look into Apple Mail.
pub const MAIL_CURSOR: &str = "mail_cursor";
/// Name shown while Teams is connected, and the user's id there.
pub const TEAMS: &str = "teams_account";
pub const TEAMS_ME: &str = "teams_me";
/// Unix seconds; nothing older is ever read.
pub const TEAMS_SINCE: &str = "teams_since";
pub const MY_NAME: &str = "my_name";
/// "HH:MM" for to-dos without a time, and minutes of the reminder before.
pub const REMIND_AT: &str = "remind_at";
pub const REMIND_BEFORE: &str = "remind_before";
/// Set once the introduction was seen.
pub const WELCOMED: &str = "welcomed";
/// Set across the restart that ends an update.
pub const UPDATED: &str = "updated";

/// What the UI shows besides to-dos. Lost on restart, on purpose.
#[derive(Default, Clone, Serialize)]
pub struct Live {
    /// Bytes loaded while a download runs.
    pub downloading: Option<u64>,
    pub model_error: Option<String>,
    /// The source whose login is open in the browser.
    pub connecting: Option<&'static str>,
    pub outlook_error: Option<String>,
    pub teams_error: Option<String>,
    pub mail_error: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
    /// Unix seconds of the last complete check.
    pub checked_at: Option<i64>,
    /// A newer version that can be installed.
    pub update: Option<String>,
    pub updating: bool,
    pub update_error: Option<String>,
}

pub struct Core {
    pub db: Db,
    pub models: PathBuf,
    pub server: PathBuf,
    pub pidfile: PathBuf,
    pub outlook: tokio::sync::Mutex<Option<Graph>>,
    pub teams: tokio::sync::Mutex<Option<Graph>>,
    /// Ends a login the user gave up on.
    pub cancel: Notify,
    pub mail: AppleMail,
    pub wake: Notify,
    live: Mutex<Live>,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Core {
    pub fn new(data: &Path, server: PathBuf, changed: Box<dyn Fn() + Send + Sync>) -> Result<Self> {
        Ok(Self {
            db: Db::open(&data.join("noctado.db"))?,
            models: data.join("models"),
            server,
            pidfile: data.join("llama.pid"),
            outlook: Default::default(),
            teams: Default::default(),
            cancel: Notify::new(),
            mail: Default::default(),
            wake: Notify::new(),
            live: Default::default(),
            changed,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn live(&self) -> Live {
        self.lock().clone()
    }
    pub fn update(&self, f: impl FnOnce(&mut Live)) {
        f(&mut self.lock());
        self.changed();
    }
    pub fn changed(&self) {
        (self.changed)();
    }

    pub async fn run(&self) {
        kill_leftover(&self.pidfile);
        if let Err(e) = self
            .restore(ACCOUNT, "outlook", &outlook::ACCESS, &self.outlook)
            .await
        {
            self.update(|l| l.outlook_error = Some(e.to_string()));
        }
        if let Err(e) = self
            .restore(TEAMS, teams::SOURCE, &teams::ACCESS, &self.teams)
            .await
        {
            self.update(|l| l.teams_error = Some(e.to_string()));
        }
        loop {
            self.update(|l| l.busy = true);
            // All run, whatever happens to the others.
            let outlook = self.fetch_outlook().await;
            let mail = self.fetch_mail().await;
            let fetched = outlook.and(mail).and(self.fetch_teams().await);
            let read = self.read_pending().await;
            let old = chrono::Utc::now().timestamp() - KEEP_TEXT_DAYS * 86_400;
            let result = fetched
                .and(read)
                .and(self.db.forget_before(old).map(|_| ()));
            let wait = match &result {
                Err(Error::Throttled(s)) => Duration::from_secs(*s),
                _ => EVERY,
            };
            self.update(|l| {
                l.busy = false;
                match result {
                    Ok(()) => {
                        l.error = None;
                        l.checked_at = Some(chrono::Utc::now().timestamp());
                    }
                    Err(e) => l.error = Some(e.to_string()),
                }
            });
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = self.wake.notified() => {}
            }
        }
    }

    async fn restore(
        &self,
        account: &str,
        source: &str,
        access: &'static Access,
        slot: &tokio::sync::Mutex<Option<Graph>>,
    ) -> Result<()> {
        // Ask the keychain only if there is an account, otherwise macOS may prompt for nothing.
        let (Some(id), Some(_)) = (self.db.get(CLIENT_ID)?, self.db.get(account)?) else {
            return Ok(());
        };
        let token = keychain::load(source)?.ok_or(Error::SignedOut)?;
        *slot.lock().await = Some(Graph::new(access, &id, &token)?);
        Ok(())
    }

    async fn fetch_outlook(&self) -> Result<()> {
        let mut slot = self.outlook.lock().await;
        let Some(graph) = slot.as_mut() else {
            return Ok(());
        };
        // Received mail first: what was sent refers to it.
        let folders = [(Folder::Inbox, CURSOR), (Folder::Sent, SENT_CURSOR)];
        let mut rest = folders.iter();
        let mut next = rest.next();
        while let Some((folder, cursor)) = next {
            let before = graph.refresh_token().to_string();
            let batch = outlook::sync(graph, *folder, self.db.get(cursor)?.as_deref()).await;
            if graph.refresh_token() != before {
                keychain::save("outlook", graph.refresh_token())?;
            }
            let batch = match batch {
                Err(Error::SignedOut) => {
                    *slot = None;
                    self.update(|l| l.outlook_error = Some(Error::SignedOut.to_string()));
                    return Err(Error::SignedOut);
                }
                other => other?,
            };
            self.db.store(cursor, &batch)?;
            if !batch.more {
                next = rest.next();
            }
        }
        Ok(())
    }

    async fn fetch_teams(&self) -> Result<()> {
        let mut slot = self.teams.lock().await;
        let Some(graph) = slot.as_mut() else {
            return Ok(());
        };
        let before = graph.refresh_token().to_string();
        let result = self.new_chats(graph).await;
        if graph.refresh_token() != before {
            keychain::save(teams::SOURCE, graph.refresh_token())?;
        }
        if matches!(result, Err(Error::SignedOut)) {
            *slot = None;
        }
        let error = match &result {
            Err(e) if matches!(e, Error::SignedOut) || teams::is_denied(e) => Some(e.to_string()),
            _ => None,
        };
        self.update(|l| l.teams_error = error);
        result
    }

    async fn new_chats(&self, graph: &mut Graph) -> Result<()> {
        let since = self.db.get(TEAMS_SINCE)?.and_then(|s| s.parse().ok());
        let since: i64 = since.unwrap_or(chrono::Utc::now().timestamp() - MAIL_WINDOW_SECS);
        let me = self.db.get(TEAMS_ME)?.unwrap_or_default();
        let cursor = since.to_string();
        self.db.set(TEAMS_SINCE, Some(&cursor))?;
        for chat in teams::changed(graph, since, |id| self.db.knows(id)).await? {
            let last = self.db.last_in_thread(teams::SOURCE, &chat.id)?;
            let last = last.as_ref().map(|(id, at)| (id.as_str(), *at));
            let messages = teams::read(graph, &chat, &me, since, last).await?;
            self.db.store(
                TEAMS_SINCE,
                &Batch {
                    messages,
                    cursor: cursor.clone(),
                    more: true,
                },
            )?;
            self.changed();
        }
        Ok(())
    }

    async fn fetch_mail(&self) -> Result<()> {
        if self.db.get(MAIL)?.is_none() {
            return Ok(());
        }
        let result = self.new_mail().await;
        let error = match &result {
            Err(e @ Error::MailNotAllowed) => Some(e.to_string()),
            _ => None,
        };
        self.update(|l| l.mail_error = error);
        result
    }

    async fn new_mail(&self) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        let last = self.db.get(MAIL_CURSOR)?.and_then(|c| c.parse().ok());
        let last: i64 = last.unwrap_or(now);
        let mut new = Vec::new();
        for r in self.mail.list(last - MAIL_WINDOW_SECS).await? {
            if !self.db.knows(&r.external_id())? {
                new.push(r);
            }
        }
        let mut rest = &new[..];
        while !rest.is_empty() {
            let part = &rest[..rest.len().min(MAIL_BATCH)];
            let (done, messages) = self.mail.read(part, now).await?;
            // Disconnected while reading: keep nothing more.
            if self.db.get(MAIL)?.is_none() {
                return Ok(());
            }
            let cursor = last.to_string();
            self.db.store(
                MAIL_CURSOR,
                &Batch {
                    messages,
                    cursor,
                    more: true,
                },
            )?;
            self.changed();
            rest = &rest[done..];
        }
        self.db.set(MAIL_CURSOR, Some(&now.to_string()))
    }

    /// The model is loaded only while there is mail to read, then its memory is freed.
    async fn read_pending(&self) -> Result<()> {
        let Some(model) = installed(&self.models, &QWEN_4B) else {
            return Ok(());
        };
        if self.db.count_pending()? == 0 {
            return Ok(());
        }
        let remember = |pid: u32| {
            let _ = std::fs::write(&self.pidfile, pid.to_string());
        };
        let result = match Llm::start(&self.server, &model, 1, remember).await {
            Ok(mut llm) => {
                let result = self.read_all(&mut llm).await;
                llm.stop().await;
                result
            }
            Err(e) => Err(e),
        };
        let _ = std::fs::remove_file(&self.pidfile);
        result
    }

    async fn read_all(&self, llm: &mut Llm) -> Result<()> {
        let me = self
            .db
            .get(MY_NAME)?
            .unwrap_or_else(|| "the recipient".into());
        while let Some((id, message)) = self.db.next_pending()? {
            let result = if [TYPED, VOICE].contains(&message.source.as_str()) {
                self.read_own(llm, id, &message).await
            } else {
                self.read_message(llm, id, &message, &me).await
            };
            match result {
                Ok(()) => {}
                // A full disk is not the message's fault.
                Err(e @ Error::Db(_)) => return Err(e),
                Err(_) => {
                    self.db.failed(id)?;
                    if !llm.alive() {
                        return Err(Error::other(crate::i18n::t(
                            "Modell ist abgestürzt, nächster Versuch gleich.",
                            "The model crashed, next try in a moment.",
                        )));
                    }
                }
            }
            self.changed();
        }
        Ok(())
    }
}

impl Core {
    async fn read_message(&self, llm: &Llm, id: i64, m: &Message, me: &str) -> Result<()> {
        let known = self.db.thread_todos(m)?;
        let mut found = Vec::new();
        // One question at a time: a small model gets worse with every further one.
        if !m.mine {
            let known: Vec<_> = known
                .iter()
                .filter(|k| k.kind != Kind::Waiting)
                .cloned()
                .collect();
            let (system, user) = extract::prompt(m, me, &known);
            let schema = extract::schema(m, &known);
            let raw = llm.complete(&system, &user, &schema).await?;
            found = extract::check(&raw, m, &known)?;
            self.find_same(llm, id, m, &mut found, &[]).await?;
        }
        if !m.own_words().is_empty() {
            let (system, user) = outgoing::prompt(m, &known);
            let schema = outgoing::schema(&known);
            let raw = llm.complete(&system, &user, &schema).await?;
            let mut mine = outgoing::check(&raw, m, &known)?;
            // Read late, e.g. after a week offline: the answer may be here already.
            if self.db.answered(m)? {
                mine.retain(|f| f.kind != Kind::Waiting);
            }
            // "Kannst du …?" and "mach ich bis Freitag" in one chat are one to-do.
            self.find_same(llm, id, m, &mut mine, &found).await?;
            for f in mine {
                let twin = f.same_as.filter(|id| *id < 0);
                match twin.and_then(|id| found.get_mut((-id - 1) as usize)) {
                    Some(asked) if asked.due.is_none() => {
                        (asked.due, asked.time) = (f.due, f.time);
                    }
                    Some(_) => {}
                    None => found.push(f),
                }
            }
            let day = extract::local_date(m.sent_at);
            for f in &mut found {
                if f.kind == Kind::Waiting && f.due.is_none() && f.existing_id.is_none() {
                    f.due = Some(outgoing::follow_up(day).to_string());
                }
            }
        }
        let open = self.db.open_in_thread(m)?;
        let mut settled = Vec::new();
        if !open.is_empty() {
            let (system, user) = settle::prompt(m, &open);
            let raw = llm.complete(&system, &user, &settle::schema(&open)).await?;
            settled = settle::check(&raw, m, &open)?;
        }
        self.db.finish(id, &found, &settled)
    }

    async fn read_own(&self, llm: &Llm, id: i64, m: &Message) -> Result<()> {
        let (system, user) = extract::own_prompt(m);
        let raw = llm.complete(&system, &user, &extract::own_schema()).await?;
        let mut found = extract::own_check(&raw, m)?;
        self.find_same(llm, id, m, &mut found, &[]).await?;
        self.db.refine(id, m.source == VOICE, &found)
    }

    /// Marks what is already on the list, whatever source it came from. `siblings` were found
    /// in the same message before and count as -1, -2 and so on.
    async fn find_same(
        &self,
        llm: &Llm,
        id: i64,
        m: &Message,
        found: &mut [Found],
        siblings: &[Found],
    ) -> Result<()> {
        let entry = |id: i64, f: &Found| Entry {
            id,
            title: f.title.clone(),
            due: f.due.clone(),
            quote: f.quote.clone(),
            author: m.author.clone(),
            subject: m.subject.clone(),
            repeat: f.every.is_some(),
        };
        let mut todo = self.db.entries(id, false)?;
        todo.extend((1..).zip(siblings).map(|(n, f)| entry(-n, f)));
        let mut waiting = self.db.entries(id, true)?;
        for f in found.iter_mut().filter(|f| f.existing_id.is_none()) {
            let list = if f.kind == Kind::Waiting {
                &mut waiting
            } else {
                &mut todo
            };
            let new = entry(0, f);
            let near = same::candidates(&new, list);
            if near.is_empty() {
                continue;
            }
            let (system, user) = same::prompt(&new, &near);
            // No answer means a possible duplicate, never a lost to-do.
            let raw = llm.complete(&system, &user, &same::schema(&near)).await;
            f.same_as = raw.ok().and_then(|raw| same::check(&raw, &new, &near));
            // Two tasks of one message are different ones.
            list.retain(|e| Some(e.id) != f.same_as);
        }
        Ok(())
    }
}

/// Stops a model process this app started and lost, e.g. after a crash.
/// A recycled pid belongs to some other program, so check the name first.
pub fn kill_leftover(pidfile: &Path) {
    let Ok(pid) = std::fs::read_to_string(pidfile) else {
        return;
    };
    let name = std::process::Command::new("/bin/ps")
        .args(["-o", "comm=", "-p", &pid])
        .output();
    if name.is_ok_and(|o| {
        String::from_utf8_lossy(&o.stdout)
            .trim()
            .ends_with("llama-server")
    }) {
        let _ = std::process::Command::new("/bin/kill").arg(&pid).status();
    }
    let _ = std::fs::remove_file(pidfile);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One task three times: by mail, as a reminder, as the user's own note.
    /// NOCTADO_DATA_DIR=<folder with models/> cargo test --lib real_model -- --ignored --nocapture
    #[tokio::test]
    #[ignore = "needs the model"]
    async fn real_model_merges_the_same_task() {
        let source = PathBuf::from(std::env::var("NOCTADO_DATA_DIR").unwrap());
        let data = std::env::temp_dir().join(format!("noctado-same-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&data).unwrap();
        let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/llama/llama-server");
        let mut core = Core::new(&data, server, Box::new(|| {})).unwrap();
        core.models = source.join("models");
        let now = chrono::Utc::now().timestamp();
        let mail = |id: &str, body: &str, sent_at| Message {
            source: "mail".into(),
            external_id: id.into(),
            thread_id: id.into(),
            author: "Jana Keller".into(),
            subject: String::new(),
            body: body.into(),
            context: String::new(),
            url: format!("message://%3C{id}%3E"),
            sent_at,
            bulk: false,
            mine: false,
        };
        let messages = vec![
            mail("1", "Hi, kannst du mir das Angebot schicken?", now - 9),
            mail(
                "2",
                "Kannst du mir bitte die Teilnehmerliste schicken?",
                now - 8,
            ),
            mail(
                "3",
                "Kurze Erinnerung: Bitte schick mir noch das Angebot.",
                now - 7,
            ),
        ];
        let batch = |messages| Batch {
            messages,
            cursor: String::new(),
            more: false,
        };
        core.db.store("c", &batch(messages)).unwrap();
        core.read_pending().await.unwrap();
        core.db
            .add("Jana das Angebot schicken", TYPED, now)
            .unwrap();
        core.db.add("Jana anrufen", TYPED, now).unwrap();
        core.read_pending().await.unwrap();
        let todos = core.db.todos().unwrap();
        for t in &todos {
            println!("{} [{}] +{}", t.title, t.status, t.also.len());
        }
        std::fs::remove_dir_all(&data).unwrap();
        assert_eq!(todos.len(), 3);
        let offer = todos.iter().find(|t| t.title.contains("Angebot")).unwrap();
        assert_eq!((offer.status.as_str(), offer.also.len()), ("open", 2));
    }

    /// A request, the promise and the delivery; then the user's own request and its answer.
    /// NOCTADO_DATA_DIR=<folder with models/> cargo test --lib real_model_follows -- --ignored
    #[tokio::test]
    #[ignore = "needs the model"]
    async fn real_model_follows_a_conversation() {
        let source = PathBuf::from(std::env::var("NOCTADO_DATA_DIR").unwrap());
        let data = std::env::temp_dir().join(format!("noctado-talk-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&data).unwrap();
        let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/llama/llama-server");
        let mut core = Core::new(&data, server, Box::new(|| {})).unwrap();
        core.models = source.join("models");
        let start = chrono::Utc::now().timestamp() - 100;
        let mail = |n: i64, thread: &str, mine: bool, body: &str| Batch {
            messages: vec![Message {
                source: "mail".into(),
                external_id: n.to_string(),
                thread_id: thread.into(),
                author: "Jana Keller".into(),
                body: body.into(),
                sent_at: start + n,
                mine,
                ..Default::default()
            }],
            cursor: String::new(),
            more: false,
        };
        let db = &core.db;
        db.store(
            "c",
            &mail(1, "a", false, "Hi, kannst du mir das Angebot schicken?"),
        )
        .unwrap();
        db.store(
            "c",
            &mail(2, "a", true, "Hi Jana, das Angebot kommt bis Freitag."),
        )
        .unwrap();
        core.read_pending().await.unwrap();
        let todos = db.todos().unwrap();
        println!("{todos:#?}");
        assert_eq!(todos.len(), 1, "request and promise are one");
        assert!(todos[0].due.is_some() && todos[0].settled.is_none());
        db.store("c", &mail(3, "a", true, "Hi Jana, anbei das Angebot."))
            .unwrap();
        db.store(
            "c",
            &mail(4, "b", true, "Hi Jana, schickst du mir bitte den Vertrag?"),
        )
        .unwrap();
        core.read_pending().await.unwrap();
        let todos = db.todos().unwrap();
        println!("{todos:#?}");
        assert_eq!(todos.len(), 2);
        let (wait, offer): (Vec<_>, Vec<_>) = todos.iter().partition(|t| t.kind == Kind::Waiting);
        assert!(offer[0].settled.is_some());
        assert!(wait[0].due.is_some() && wait[0].settled.is_none());
        db.store("c", &mail(5, "b", false, "Hallo, hier ist der Vertrag."))
            .unwrap();
        core.read_pending().await.unwrap();
        let settled = db
            .todos()
            .unwrap()
            .iter()
            .filter(|t| t.settled.is_some())
            .count();
        std::fs::remove_dir_all(&data).unwrap();
        assert_eq!(settled, 2);
    }
}
