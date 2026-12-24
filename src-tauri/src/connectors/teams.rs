//! Reads new chat messages from Microsoft Teams. Channels are not included.
//!
//! A single chat line says little ("can you do that by tomorrow?"), so everything new
//! in a chat becomes one message, with the lines before it as context.

use chrono::{DateTime, Local, Utc};
use mail_parser::decoders::html::html_to_text;
use reqwest::StatusCode;
use serde::Deserialize;

use super::Message;
use super::microsoft::{Access, Graph};
use crate::error::{Error, Result};
use crate::i18n::t;

pub const SOURCE: &str = "teams";
pub const ACCESS: Access = Access {
    scope: "offline_access User.Read Chat.Read",
    accounts: "organizations",
    denied: || {
        t(
            "Kein Zugriff auf Teams-Chats. Meist fehlt die Admin-Freigabe.",
            "No access to Teams chats. Usually an admin has to approve first.",
        )
    },
};
/// The user's own lines are marked with this instead of a name.
pub const ME: &str = "User";
const CONTEXT_LINES: usize = 6;
const MAX_LINE: usize = 1_500;
/// Below what the model gets to see at once.
const MAX_BODY: usize = 6_000;

#[derive(Deserialize)]
struct Page<T> {
    value: Vec<T>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

/// A chat with something in it that Noctado has not read.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    pub id: String,
    topic: Option<String>,
    chat_type: Option<String>,
    web_url: Option<String>,
    last_message_preview: Option<Preview>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Preview {
    id: String,
    created_date_time: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    id: String,
    created_date_time: DateTime<Utc>,
    deleted_date_time: Option<DateTime<Utc>>,
    message_type: Option<String>,
    from: Option<From>,
    body: Option<Body>,
    #[serde(default)]
    mentions: Vec<Mention>,
}
#[derive(Debug, Deserialize)]
struct Mention {
    /// The number in `<at id="0">`.
    id: i64,
    mentioned: Option<From>,
}
#[derive(Debug, Deserialize)]
struct From {
    /// Missing for bots.
    user: Option<User>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    id: String,
    display_name: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Body {
    content_type: Option<String>,
    content: Option<String>,
}

impl Chat {
    /// Message ids repeat between chats.
    fn external_id(&self, message: &str) -> String {
        format!("teams:{}:{message}", self.id)
    }
}

/// Chats with a last message after `since` that is not `known`, oldest first: if a later
/// one fails, the next check still finds it above the ones already read.
pub async fn changed(
    graph: &mut Graph,
    since: i64,
    known: impl Fn(&str) -> Result<bool>,
) -> Result<Vec<Chat>> {
    let mut url = format!(
        "{}/me/chats?$expand=lastMessagePreview\
         &$orderby=lastMessagePreview/createdDateTime+desc&$top=50",
        graph.base
    );
    let mut found = Vec::new();
    'pages: loop {
        let res = graph.get(&url).await?;
        let page: Page<Chat> = graph.ok(res)?.json().await?;
        for chat in page.value {
            let Some(last) = &chat.last_message_preview else {
                continue;
            };
            if last.created_date_time.timestamp() < since || known(&chat.external_id(&last.id))? {
                break 'pages;
            }
            found.push(chat);
        }
        match page.next {
            Some(next) => url = next,
            None => break,
        }
    }
    found.reverse();
    Ok(found)
}

/// Everything in `chat` that is newer than `last`, the external id and time read before,
/// but nothing older than `since`.
pub async fn read(
    graph: &mut Graph,
    chat: &Chat,
    me: &str,
    since: i64,
    last: Option<(&str, i64)>,
) -> Result<Vec<Message>> {
    let mut url = format!(
        "{}/me/chats/{}/messages?$orderby=createdDateTime+desc&$top=50",
        graph.base, chat.id
    );
    // By time as well: the last one may have been removed since.
    let since = last.map_or(since, |(_, at)| since.max(at));
    // Newest first, until there is enough old text for context.
    let (mut new, mut old): (Vec<Line>, Vec<Line>) = Default::default();
    loop {
        let res = graph.get(&url).await?;
        if [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND].contains(&res.status()) {
            // One closed chat must not block the others, nor come up on every check.
            return Ok(chat.unreadable().into_iter().collect());
        }
        let page: Page<Line> = graph.ok(res)?.json().await?;
        for line in page.value {
            let seen = !old.is_empty()
                || line.created_date_time.timestamp() < since
                || last.is_some_and(|(id, _)| id == chat.external_id(&line.id));
            if seen { &mut old } else { &mut new }.push(line);
        }
        match page.next {
            Some(next) if old.is_empty() => url = next,
            _ => break,
        }
    }
    old.truncate(CONTEXT_LINES);
    new.reverse();
    old.reverse();
    if new.is_empty() {
        // The preview counted something the chat itself does not list.
        return Ok(chat.unreadable().into_iter().collect());
    }
    Ok(chat.messages(&old, &new, me))
}

impl Chat {
    /// Remembers the chat as read without any text.
    fn unreadable(&self) -> Option<Message> {
        let last = self.last_message_preview.as_ref()?;
        Some(self.message(&last.id, last.created_date_time, &[], &[]))
    }

    /// One message per day, because "tomorrow" depends on it, and per `MAX_BODY`.
    fn messages(&self, old: &[Line], new: &[Line], me: &str) -> Vec<Message> {
        let mut before: Vec<Said> = old.iter().filter_map(|l| said(l, me)).collect();
        let mut out = Vec::new();
        let mut rest = new;
        while let Some(first) = rest.first() {
            let day = |l: &Line| l.created_date_time.with_timezone(&Local).date_naive();
            let (mut lines, mut size, mut n) = (Vec::new(), 0, 0);
            for l in rest {
                let s = said(l, me);
                let more = s.as_ref().map_or(0, |s| s.text.chars().count() + 40);
                if n > 0 && (day(l) != day(first) || size + more > MAX_BODY) {
                    break;
                }
                size += more;
                n += 1;
                lines.extend(s);
            }
            let last = &rest[n - 1];
            let from = before.len().saturating_sub(CONTEXT_LINES);
            out.push(self.message(&last.id, last.created_date_time, &before[from..], &lines));
            before.append(&mut lines);
            rest = &rest[n..];
        }
        out
    }

    fn message(&self, id: &str, at: DateTime<Utc>, before: &[Said], lines: &[Said]) -> Message {
        let text = |lines: &[Said]| {
            let lines: Vec<_> = lines
                .iter()
                .map(|l| format!("{}: {}", l.author, l.text))
                .collect();
            lines.join("\n")
        };
        let mut authors: Vec<&str> = Vec::new();
        // Only the user wrote something new: the other side is whoever spoke before.
        let mine = !lines.is_empty() && lines.iter().all(|l| l.author == ME);
        for l in if mine { before } else { lines } {
            if l.author != ME && !authors.contains(&l.author.as_str()) {
                authors.push(&l.author);
            }
        }
        let topic = self.topic.as_deref().unwrap_or_default().trim();
        Message {
            source: SOURCE.into(),
            external_id: self.external_id(id),
            thread_id: self.id.clone(),
            author: match authors.len() {
                0 if mine && topic.is_empty() => "Chat".into(),
                0 if mine => topic.into(),
                0..=2 => authors.join(", "),
                n => super::and_more(authors[0], n - 1),
            },
            subject: match (topic, self.chat_type.as_deref()) {
                ("", Some("oneOnOne") | None) => String::new(),
                ("", _) => t("Gruppenchat", "Group chat").into(),
                (topic, _) => topic.into(),
            },
            body: text(lines),
            context: text(before),
            url: self
                .web_url
                .clone()
                .filter(|u| u.starts_with("https://"))
                .unwrap_or_default(),
            sent_at: at.timestamp(),
            // Nothing anyone wrote.
            bulk: lines.is_empty(),
            mine,
        }
    }
}

struct Said {
    author: String,
    text: String,
}

/// None for joins, calls, bots, deleted messages and pictures without text.
fn said(l: &Line, me: &str) -> Option<Said> {
    if l.deleted_date_time.is_some() || l.message_type.as_deref() != Some("message") {
        return None;
    }
    let user = l.from.as_ref()?.user.as_ref()?;
    let body = l.body.as_ref()?;
    let raw = body.content.as_deref().unwrap_or_default();
    let text = if body.content_type.as_deref() == Some("html") {
        html_to_text(&mentions(raw, &l.mentions, me))
    } else {
        raw.to_string()
    };
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = text.chars().take(MAX_LINE).collect();
    let author = if user.id == me {
        ME.to_string()
    } else {
        user.display_name
            .clone()
            .unwrap_or_else(|| "Unbekannt".into())
    };
    (!text.is_empty()).then_some(Said { author, text })
}

/// Mentions decide who is asked: "@Name", or "@User" for the user and for everyone.
fn mentions(html: &str, all: &[Mention], me: &str) -> String {
    let mut out = html.to_string();
    for m in all {
        let user = m.mentioned.as_ref().and_then(|f| f.user.as_ref());
        let open = format!("<at id=\"{}\">", m.id);
        let Some(start) = out.find(&open) else {
            continue;
        };
        let name = start + open.len();
        let Some(len) = out[name..].find("</at>") else {
            continue;
        };
        if user.is_none_or(|u| u.id == me) {
            out.replace_range(start..name + len, &format!("@{ME}"));
        } else {
            out.replace_range(start..name, "@");
        }
    }
    out
}

/// Whether a line of `Message::body` was written by the user, or starts by addressing
/// somebody else. Neither asks the user for anything.
pub fn asks_others(line: &str) -> bool {
    let (author, text) = line.split_once(": ").unwrap_or(("", line));
    let user = format!("@{ME}");
    author == ME || (text.starts_with('@') && !text.contains(&user))
}

/// The user's own lines of `Message::body`, without the marker.
pub fn own_lines(body: &str) -> String {
    let own = body
        .lines()
        .filter_map(|l| l.strip_prefix(ME)?.strip_prefix(": "));
    own.collect::<Vec<_>>().join("\n")
}

/// Whether a failed check is about the login and not about one chat.
pub fn is_denied(e: &Error) -> bool {
    matches!(e, Error::Other(text) if text == (ACCESS.denied)())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Reply, serve};
    use serde_json::{Value, json};

    fn ok(v: Value) -> Reply {
        (200, "", v.to_string())
    }
    fn token() -> Reply {
        ok(json!({"access_token":"a","refresh_token":"r","expires_in":3600}))
    }
    fn chat(id: &str, last: &str, at: &str) -> Value {
        json!({"id": id, "topic": null, "chatType": "oneOnOne", "webUrl": "https://teams/x",
            "lastMessagePreview": {"id": last, "createdDateTime": at}})
    }
    fn line(id: &str, at: &str, who: &str, html: &str) -> Value {
        json!({"id": id, "messageType": "message", "createdDateTime": at, "deletedDateTime": null,
            "from": {"user": {"id": who, "displayName": who}},
            "body": {"contentType": "html", "content": html}})
    }
    fn one() -> Chat {
        serde_json::from_value(chat("c", "9", "2026-12-22T12:00:00Z")).unwrap()
    }
    fn lines(v: Vec<Value>) -> Vec<Line> {
        v.into_iter()
            .map(|l| serde_json::from_value(l).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn finds_changed_chats_until_the_first_known_one() {
        let s = serve(vec![
            token(),
            ok(json!({"value": [chat("a", "3", "2026-12-22T12:00:00Z"),
                chat("b", "2", "2026-12-22T11:00:00Z")], "@odata.nextLink": "{base}/more"})),
            ok(json!({"value": [chat("c", "1", "2026-12-22T10:00:00Z"),
                chat("d", "0", "2026-12-22T09:00:00Z")]})),
        ])
        .await;
        let mut g = Graph::fake(&ACCESS, &s);
        let found = changed(&mut g, 0, |id| Ok(id == "teams:c:1"))
            .await
            .unwrap();
        assert_eq!(
            found.iter().map(|c| &c.id[..]).collect::<Vec<_>>(),
            ["b", "a"]
        );
        let seen = s.seen.lock().unwrap();
        assert!(seen[0].contains("Chat.Read") && !seen[0].contains("Mail.Read"));
    }

    #[tokio::test]
    async fn reads_only_what_is_new_and_keeps_context() {
        let s = serve(vec![
            token(),
            ok(json!({"value": [
                line("3", "2026-12-22T12:02:00Z", "Jana", "<p>bis <b>morgen</b>?</p>"),
                line("2", "2026-12-22T12:01:00Z", "ich", "<p>welches?</p>"),
                line("1", "2026-12-22T12:00:00Z", "Jana", "<p>Es geht ums Angebot</p>"),
            ], "@odata.nextLink": "{base}/never-asked"})),
        ])
        .await;
        let mut g = Graph::fake(&ACCESS, &s);
        let got = read(&mut g, &one(), "ich", 0, Some(("teams:c:2", 0)))
            .await
            .unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].body, "Jana: bis morgen?");
        assert_eq!(got[0].context, "Jana: Es geht ums Angebot\nUser: welches?");
        assert_eq!(got[0].external_id, "teams:c:3");
        assert_eq!((&got[0].author[..], got[0].bulk), ("Jana", false));
    }

    #[tokio::test]
    async fn a_closed_chat_is_marked_as_read() {
        let s = serve(vec![token(), (403, "", "{}".into())]).await;
        let mut g = Graph::fake(&ACCESS, &s);
        let got = read(&mut g, &one(), "ich", 0, None).await.unwrap();
        assert!(got[0].bulk && got[0].external_id == "teams:c:9");
    }

    #[tokio::test]
    async fn missing_permission_is_explained() {
        let s = serve(vec![token(), (403, "", "{}".into())]).await;
        let mut g = Graph::fake(&ACCESS, &s);
        let e = changed(&mut g, 0, |_| Ok(false)).await.unwrap_err();
        assert!(is_denied(&e), "{e}");
    }

    #[test]
    fn splits_by_day_and_size() {
        let long = "x".repeat(1_400);
        let mut all = vec![line("0", "2026-12-20T12:00:00Z", "Jana", "Alt")];
        all.extend((1..6).map(|i| line(&i.to_string(), "2026-12-22T12:00:00Z", "Jana", &long)));
        let got = one().messages(&[], &lines(all), "ich");
        let ids: Vec<_> = got.iter().map(|m| &m.external_id[8..]).collect();
        assert_eq!(ids, ["0", "4", "5"]);
        assert_eq!(got[1].context, "Jana: Alt");
    }

    #[test]
    fn ignores_bots_and_events_but_remembers_them() {
        let mut call = line("4", "2026-12-22T12:03:00Z", "x", "");
        call["messageType"] = json!("unknownFutureValue");
        call["from"] = Value::Null;
        let mut bot = line("3", "2026-12-22T12:02:00Z", "x", "Build kaputt");
        bot["from"] = json!({"application": {"displayName": "CI"}, "user": null});
        let mut gone = line("2", "2026-12-22T12:01:00Z", "Jana", "Upps");
        gone["deletedDateTime"] = json!("2026-12-22T12:02:00Z");
        let own = line("1", "2026-12-22T12:00:00Z", "ich", "Schick mir das Angebot");
        let got = one().messages(&[], &lines(vec![own, gone, bot, call]), "ich");
        assert_eq!((got.len(), got[0].bulk, got[0].mine), (1, false, true));
        assert_eq!(got[0].external_id, "teams:c:4");
        assert_eq!(got[0].body, "User: Schick mir das Angebot");
        assert_eq!(got[0].own_words(), "Schick mir das Angebot");
        assert_eq!(got[0].author, "Chat", "nobody else has spoken yet");
    }

    #[test]
    fn mentions_say_who_is_asked() {
        let html = r#"<p><at id="0">Tom Brandt</at>&nbsp;und <at id="1">Ich Selbst</at>, <at id="2">Everyone</at>?</p>"#;
        let mut l = line("1", "2026-12-22T12:00:00Z", "Jana", html);
        l["mentions"] = json!([
            {"id": 0, "mentionText": "Tom Brandt", "mentioned": {"user": {"id": "tom", "displayName": "Tom Brandt"}}},
            {"id": 1, "mentionText": "Ich Selbst", "mentioned": {"user": {"id": "ich", "displayName": "Ich"}}},
            {"id": 2, "mentionText": "Everyone", "mentioned": {"conversation": {"id": "c"}, "user": null}},
        ]);
        let l = lines(vec![l]);
        assert_eq!(
            said(&l[0], "ich").unwrap().text,
            "@Tom Brandt und @User, @User?"
        );
    }

    #[test]
    fn lines_to_others_ask_the_user_nothing() {
        assert!(asks_others("User: Schickst du mir das?"));
        assert!(asks_others("Jana: @Tom Brandt schickst du mir das?"));
        assert!(!asks_others("Jana: @Tom Brandt @User schickt ihr mir das?"));
        assert!(!asks_others("Jana: Klärst du das mit @Tom Brandt?"));
    }
}
