//! Reads new mail, received and sent, out of the running Mail app, for every account set up there.
//! Needs the user's one-time consent, no registration with a mail provider.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use mail_parser::MessageParser;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::{Message, sent};
use crate::error::{Error, Result};
use crate::extract::{is_bulk, strip_history};
use crate::i18n::t;

pub const SOURCE: &str = "mail";
const SCRIPT: &str = include_str!("apple_mail.js");
/// Longer than the two minutes Mail gets to answer a single question.
const TIMEOUT: Duration = Duration::from_secs(180);
/// How long a message may stay without text before we stop waiting for it.
const TEXT_ARRIVES_SECS: i64 = 3600;

pub struct AppleMail {
    osascript: PathBuf,
}

/// Where a message sits in Mail right now, plus its lasting identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ref {
    #[serde(rename = "box")]
    mailbox: usize,
    id: i64,
    message_id: String,
    #[serde(default)]
    sent: bool,
}

impl Ref {
    pub fn external_id(&self) -> String {
        let id = self.plain_id();
        if self.sent { format!("sent:{id}") } else { id }
    }

    fn plain_id(&self) -> String {
        if self.message_id.is_empty() {
            format!("local-{}", self.id)
        } else {
            self.message_id.clone()
        }
    }
}

#[derive(Deserialize)]
struct Mail {
    received: i64,
    /// Headers and body as they came over the wire.
    source: String,
}

impl Default for AppleMail {
    fn default() -> Self {
        Self {
            osascript: "/usr/bin/osascript".into(),
        }
    }
}

impl AppleMail {
    /// The user's name. The first call makes macOS ask for permission.
    pub async fn name(&self) -> Result<String> {
        self.ask("name", "").await
    }

    /// Messages received or sent after `since`, without their content.
    pub async fn list(&self, since: i64) -> Result<Vec<Ref>> {
        self.ask("list", &since.to_string()).await
    }

    /// Reads from the front of `refs`. Returns how many it got through, and their messages.
    pub async fn read(&self, refs: &[Ref], now: i64) -> Result<(usize, Vec<Message>)> {
        let mails: Vec<Option<Mail>> = self.ask("read", &serde_json::to_string(refs)?).await?;
        if mails.is_empty() || mails.len() > refs.len() {
            return Err(Error::other(t(
                "Apple Mail hat unvollständig geantwortet.",
                "Apple Mail gave an incomplete answer.",
            )));
        }
        let messages = refs
            .iter()
            .zip(&mails)
            .filter_map(|(r, m)| message(r, m.as_ref()?, now))
            .collect();
        Ok((mails.len(), messages))
    }

    async fn ask<T: DeserializeOwned>(&self, command: &str, arg: &str) -> Result<T> {
        let run = Command::new(&self.osascript)
            .args(["-l", "JavaScript", "-e", SCRIPT, command, arg])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let out = tokio::time::timeout(TIMEOUT, run).await.map_err(|_| {
            Error::other(t(
                "Apple Mail antwortet nicht.",
                "Apple Mail does not answer.",
            ))
        })??;
        if !out.status.success() {
            let text = String::from_utf8_lossy(&out.stderr);
            return Err(if text.contains("-1743") {
                Error::MailNotAllowed
            } else {
                Error::other(t(
                    "Apple Mail konnte nicht gelesen werden, nächster Versuch gleich.",
                    "Apple Mail could not be read, next try in a moment.",
                ))
            });
        }
        serde_json::from_slice::<Option<T>>(&out.stdout)?.ok_or_else(|| {
            Error::other(t(
                "Apple Mail ist geschlossen. Noctado liest weiter, sobald es offen ist.",
                "Apple Mail is closed. Noctado reads on as soon as it is open.",
            ))
        })
    }
}

fn message(r: &Ref, m: &Mail, now: i64) -> Option<Message> {
    let mail = MessageParser::default()
        .parse(&m.source)
        .unwrap_or_default();
    let text = mail.body_text(0).unwrap_or_default();
    let body = strip_history(&text);
    // Fresh mail may still be downloading; it is listed again on the next check.
    if body.is_empty() && now - m.received < TEXT_ARRIVES_SECS {
        return None;
    }
    let from = mail.from().and_then(|f| f.first());
    let address = from.and_then(|f| f.address()).unwrap_or_default();
    let author = from.and_then(|f| f.name()).unwrap_or(address);
    let id = r.plain_id();
    // The first message of a conversation is the first one its replies refer to.
    let thread = [mail.references(), mail.in_reply_to()]
        .into_iter()
        .flatten()
        .find_map(|ids| ids.first())
        .map(str::to_string);
    if r.sent {
        let to: Vec<(String, String)> = mail
            .to()
            .into_iter()
            .flat_map(|to| to.mailboxes())
            .map(|a| {
                let address = a.address().unwrap_or_default();
                (a.name().unwrap_or(address).into(), address.into())
            })
            .collect();
        let files: Vec<&str> = mail
            .attachments()
            .filter_map(|a| a.attachment_name())
            .collect();
        return Some(sent(
            Message {
                source: SOURCE.into(),
                thread_id: thread.unwrap_or_else(|| id.clone()),
                subject: mail.subject().unwrap_or_default().into(),
                body,
                context: if files.is_empty() {
                    String::new()
                } else {
                    format!("Attachments: {}", files.join(", "))
                },
                url: link(&r.message_id),
                sent_at: m.received,
                external_id: id,
                ..Default::default()
            },
            address,
            &to,
        ));
    }
    let list = mail.headers().contains("List-Unsubscribe");
    Some(Message {
        source: SOURCE.into(),
        thread_id: thread.unwrap_or_else(|| id.clone()),
        author: author.into(),
        context: String::new(),
        subject: mail.subject().unwrap_or_default().into(),
        bulk: body.is_empty() || is_bulk(address, &text, list),
        body,
        url: link(&r.message_id),
        sent_at: m.received,
        external_id: id,
        mine: false,
    })
}

/// Opens the message in Mail. Everything but letters and digits is escaped.
fn link(message_id: &str) -> String {
    if message_id.is_empty() {
        return String::new();
    }
    let id: String = url::form_urlencoded::byte_serialize(message_id.as_bytes()).collect();
    format!("message://%3C{}%3E", id.replace('+', "%20"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Stands in for osascript.
    fn fake(script: &str) -> AppleMail {
        let path = std::env::temp_dir().join(format!("noctado-osa-{}", rand::random::<u64>()));
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        AppleMail { osascript: path }
    }
    fn re(id: i64, message_id: &str) -> Ref {
        Ref {
            mailbox: 0,
            id,
            message_id: message_id.into(),
            sent: false,
        }
    }
    fn mail(headers: &str, body: &str) -> Mail {
        Mail {
            received: 1000,
            source: format!(
                "From: \"Roth, Jana\" <jana@firma.de>\r\nSubject: Angebot\r\n{headers}\r\n{body}"
            ),
        }
    }

    #[tokio::test]
    async fn explains_closed_mail_and_missing_permission() {
        let closed = fake("echo null").list(0).await.unwrap_err();
        assert!(closed.to_string().contains("geschlossen"));
        let denied = fake("echo 'execution error: Not authorized (-1743)' >&2; exit 1");
        assert!(matches!(denied.list(0).await, Err(Error::MailNotAllowed)));
    }

    #[tokio::test]
    async fn reads_a_part_and_skips_messages_that_are_gone() {
        let m = fake(r#"printf '%s' '[null,{"received":5,"source":"From: a@b.de\n\nHallo"}]'"#);
        let refs = [re(1, "x"), re(2, "y"), re(3, "z")];
        let (done, messages) = m.read(&refs, 10).await.unwrap();
        assert_eq!((done, messages.len()), (2, 1));
        assert_eq!(messages[0].external_id, "y");
        // No progress would loop forever.
        assert!(fake("echo '[]'").read(&refs, 10).await.is_err());
    }

    #[test]
    fn replies_share_the_thread_of_the_first_message() {
        let first = message(&re(1, "a@x"), &mail("", "Hi"), 0).unwrap();
        let headers = "References: <a@x>\r\n <b@x>\r\nIn-Reply-To: <b@x>\r\n";
        let reply = message(&re(2, "c@x"), &mail(headers, "Hi"), 0).unwrap();
        assert_eq!(first.thread_id, reply.thread_id);
        assert_eq!(reply.author, "Roth, Jana");
        let answer = message(&re(3, "d@x"), &mail("in-reply-to:\r\n <a@x>\r\n", "Hi"), 0).unwrap();
        assert_eq!(answer.thread_id, "a@x");
    }

    #[test]
    fn sent_mail_answers_in_the_same_thread() {
        let r = Ref {
            sent: true,
            ..re(1, "s@x")
        };
        let to = "To: \"Meier, Paul\" <paul@x.de>\r\nIn-Reply-To: <a@x>\r\n";
        let m = message(&r, &mail(to, "Anbei."), 0).unwrap();
        assert_eq!((&m.author[..], m.mine), ("Meier, Paul", true));
        assert_eq!((&m.external_id[..], &m.thread_id[..]), ("sent:s@x", "a@x"));
        assert!(!m.bulk);
        // The first mail of a conversation: answers refer to its real id.
        let first = message(&r, &mail("To: paul@x.de\r\n", "Hi"), 0).unwrap();
        assert_eq!(first.thread_id, "s@x");
        // To oneself: read from the inbox instead.
        assert!(
            message(&r, &mail("To: Jana@firma.de\r\n", "Hi"), 0)
                .unwrap()
                .bulk
        );
    }

    #[test]
    fn waits_for_text_but_not_forever() {
        assert!(message(&re(1, "a"), &mail("", " "), 1000 + 60).is_none());
        let old = message(&re(1, "a"), &mail("", " "), 1000 + TEXT_ARRIVES_SECS).unwrap();
        assert!(old.bulk, "nothing to read, so it never reaches the model");
    }

    #[test]
    fn newsletters_are_bulk() {
        let text = "Angebote! Hier abbestellen";
        let news = mail("List-Unsubscribe: <https://x>\r\n", text);
        assert!(message(&re(1, "a"), &news, 0).unwrap().bulk);
        assert!(!message(&re(1, "a"), &mail("", text), 0).unwrap().bulk);
    }

    #[test]
    fn decodes_html_and_umlauts() {
        let headers = "MIME-Version: 1.0\r\nContent-Type: text/html; charset=iso-8859-1\r\n\
             Content-Transfer-Encoding: quoted-printable\r\n";
        let html = "<style>p{color:red}</style><p>Sch=F6ne Gr=FC=DFe</p>";
        let m = message(&re(1, "a"), &mail(headers, html), 0).unwrap();
        assert_eq!(m.body, "Schöne Grüße");
    }

    /// Against the real Mail app: cargo test --lib real_mail -- --ignored --nocapture
    /// Prints numbers only, never content.
    #[tokio::test]
    #[ignore = "reads the user's mail"]
    async fn real_mail() {
        let (app, now) = (AppleMail::default(), chrono::Utc::now().timestamp());
        let start = std::time::Instant::now();
        let refs = app.list(now - 86_400).await.unwrap();
        println!("{} listed, {:?}", refs.len(), start.elapsed());
        let (mut rest, mut all) = (&refs[..], Vec::new());
        while !rest.is_empty() {
            let (done, messages) = app.read(&rest[..rest.len().min(10)], now).await.unwrap();
            all.extend(messages);
            rest = &rest[done..];
        }
        let count = |f: fn(&Message) -> bool| all.iter().filter(|m| f(m)).count();
        println!("{} read, {:?}", all.len(), start.elapsed());
        println!("bulk {}", count(|m| m.bulk));
        println!("sent {}", count(|m| m.mine));
        println!("sent and read {}", count(|m| m.mine && !m.bulk));
        println!("no text {}", count(|m| m.body.is_empty()));
        println!("no author {}", count(|m| m.author.is_empty()));
        println!("no subject {}", count(|m| m.subject.is_empty()));
        println!("replies {}", count(|m| m.thread_id != m.external_id));
        println!(
            "broken characters {}",
            count(|m| m.body.contains(['\u{fffd}', 'Ã']))
        );
        println!(
            "html left {}",
            count(|m| m.body.contains("</") || m.body.contains("{color"))
        );
    }

    #[test]
    fn links_are_escaped() {
        assert_eq!(link("a+b/c@x.de"), "message://%3Ca%2Bb%2Fc%40x.de%3E");
        assert_eq!(link(""), "");
    }
}
