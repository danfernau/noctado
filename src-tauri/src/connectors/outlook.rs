//! Reads new mail, received and sent, through Microsoft Graph. Read-only scopes.

use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::StatusCode;
use serde::Deserialize;

use super::microsoft::{Access, Graph};
use super::{Batch, Message, sent};
use crate::error::{Error, Result};
use crate::extract::{is_bulk, strip_history};
use crate::i18n::t;

pub const ACCESS: Access = Access {
    scope: "offline_access User.Read Mail.Read",
    accounts: "common",
    denied: || {
        t(
            "Kein Zugriff aufs Postfach. Meist fehlt die Admin-Freigabe.",
            "No access to the mailbox. Usually an admin has to approve first.",
        )
    },
};
/// Sent mail only matters for what is open now.
const FIRST_SENT_DAYS: i64 = 1;
const FIRST_SYNC_DAYS: i64 = 7;
/// After Graph drops our cursor. Mail we already know is ignored by the database.
const RESYNC_DAYS: i64 = 30;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Folder {
    Inbox,
    Sent,
}

#[derive(Deserialize)]
struct Page {
    value: Vec<Mail>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
    #[serde(rename = "@odata.deltaLink")]
    delta: Option<String>,
}

// Everything optional: delta also reports deletions and partial changes.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mail {
    id: String,
    internet_message_id: Option<String>,
    conversation_id: Option<String>,
    subject: Option<String>,
    from: Option<From>,
    received_date_time: Option<DateTime<Utc>>,
    web_link: Option<String>,
    body: Option<Body>,
    inference_classification: Option<String>,
    is_draft: Option<bool>,
    #[serde(default)]
    to_recipients: Vec<From>,
    has_attachments: Option<bool>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct From {
    email_address: Address,
}
#[derive(Deserialize)]
struct Address {
    name: Option<String>,
    address: Option<String>,
}
#[derive(Deserialize)]
struct Body {
    content: String,
}

fn first_page(graph: &Graph, folder: Folder, days: i64) -> String {
    let name = match folder {
        Folder::Inbox => "inbox",
        Folder::Sent => "sentitems",
    };
    let since =
        (Utc::now() - chrono::Duration::days(days)).to_rfc3339_opts(SecondsFormat::Secs, true);
    format!(
        "{}/me/mailFolders/{name}/messages/delta?$select=internetMessageId,conversationId,subject,\
             from,receivedDateTime,webLink,body,inferenceClassification,isDraft,\
             toRecipients,hasAttachments\
             &$filter=receivedDateTime+ge+{since}",
        graph.base
    )
}

/// One page. Call again with the returned cursor while `more` is set.
pub async fn sync(graph: &mut Graph, folder: Folder, cursor: Option<&str>) -> Result<Batch> {
    let first = match folder {
        Folder::Inbox => FIRST_SYNC_DAYS,
        Folder::Sent => FIRST_SENT_DAYS,
    };
    let url = cursor.map_or_else(|| first_page(graph, folder, first), Into::into);
    let mut res = graph.get(&url).await?;
    if res.status() == StatusCode::GONE {
        let fresh = first_page(graph, folder, RESYNC_DAYS);
        res = graph.get(&fresh).await?;
    }
    let page: Page = graph.ok(res)?.json().await?;
    let more = page.next.is_some();
    let cursor = page.next.or(page.delta).ok_or_else(|| {
        Error::other(t(
            "Microsoft hat keinen Sync-Stand geliefert.",
            "Microsoft returned no sync state.",
        ))
    })?;
    Ok(Batch {
        messages: page
            .value
            .into_iter()
            .filter_map(|m| message(m, folder))
            .collect(),
        cursor,
        more,
    })
}

fn message(m: Mail, folder: Folder) -> Option<Message> {
    // Deleted entries and pure flag changes arrive without a body.
    let (body, received) = (m.body?.content, m.received_date_time?);
    if m.is_draft == Some(true) {
        return None;
    }
    let from = m.from.map(|f| f.email_address);
    let address = from
        .as_ref()
        .and_then(|f| f.address.clone())
        .unwrap_or_default();
    let author = from.and_then(|f| f.name).unwrap_or_else(|| address.clone());
    let other = m.inference_classification.as_deref() == Some("other");
    // Written like Apple Mail does, so a mail that arrives both ways is one message.
    let id = m
        .internet_message_id
        .map(|id| id.trim().trim_matches(['<', '>']).to_string())
        .filter(|id| !id.is_empty())
        .unwrap_or(m.id);
    let thread_id = m.conversation_id.unwrap_or_else(|| id.clone());
    let subject = m.subject.unwrap_or_default();
    let text = strip_history(&subject, &body);
    if folder == Folder::Sent {
        let to: Vec<(String, String)> = m
            .to_recipients
            .into_iter()
            .map(|t| t.email_address)
            .map(|a| {
                let address = a.address.unwrap_or_default();
                (a.name.unwrap_or_else(|| address.clone()), address)
            })
            .collect();
        let attached = m.has_attachments == Some(true);
        return Some(sent(
            Message {
                source: "outlook".into(),
                thread_id,
                external_id: id,
                subject,
                body: text,
                context: if attached { "Attachments: yes" } else { "" }.into(),
                url: m.web_link.unwrap_or_default(),
                sent_at: received.timestamp(),
                ..Default::default()
            },
            &address,
            &to,
        ));
    }
    Some(Message {
        source: "outlook".into(),
        thread_id,
        external_id: id,
        author,
        context: String::new(),
        subject,
        bulk: is_bulk(&address, &body, other),
        body: text,
        url: m.web_link.unwrap_or_default(),
        sent_at: received.timestamp(),
        mine: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{Reply, TestServer, serve};

    fn token(refresh: &str) -> Reply {
        (
            200,
            "",
            format!(r#"{{"access_token":"acc","refresh_token":"{refresh}","expires_in":3600}}"#),
        )
    }
    fn page(ids: &[&str], link: &str) -> Reply {
        let mails: Vec<String> = ids
            .iter()
            .map(|id| {
                format!(
                    r#"{{"id":"{id}","conversationId":"c","subject":"Angebot",
                    "from":{{"emailAddress":{{"name":"Jana","address":"jana@firma.de"}}}},
                    "receivedDateTime":"2026-12-22T09:00:00Z","webLink":"https://o/x",
                    "body":{{"content":"Bitte schicken"}},"isDraft":false}}"#
                )
            })
            .collect();
        (
            200,
            "",
            format!(r#"{{"value":[{}],{link}}}"#, mails.join(",")),
        )
    }
    fn outlook(s: &TestServer) -> Graph {
        Graph::fake(&ACCESS, s)
    }

    #[tokio::test]
    async fn pages_until_delta_link_and_rotates_token() {
        let s = serve(vec![
            token("new"),
            page(&["1", "2"], r#""@odata.nextLink":"{base}/next""#),
            page(&["3"], r#""@odata.deltaLink":"{base}/delta""#),
        ])
        .await;
        let mut o = outlook(&s);
        let a = sync(&mut o, Folder::Inbox, None).await.unwrap();
        assert_eq!((a.messages.len(), a.more), (2, true));
        assert_eq!(a.messages[0].author, "Jana");
        let b = sync(&mut o, Folder::Inbox, Some(&a.cursor)).await.unwrap();
        assert_eq!((b.messages.len(), b.more), (1, false));
        assert_eq!(o.refresh_token(), "new");
        let seen = s.seen.lock().unwrap();
        assert!(seen[1].contains("ImmutableId") && seen[1].contains("Bearer acc"));
        assert!(seen[2].starts_with("GET /next "));
    }

    #[tokio::test]
    async fn lost_cursor_starts_over() {
        let s = serve(vec![
            token("r"),
            (410, "", "{}".into()),
            page(&["1"], r#""@odata.deltaLink":"{base}/d""#),
        ])
        .await;
        let cursor = format!("{}/stale", s.base);
        assert_eq!(
            sync(&mut outlook(&s), Folder::Inbox, Some(&cursor))
                .await
                .unwrap()
                .messages
                .len(),
            1
        );
        assert!(s.seen.lock().unwrap()[2].contains("/me/mailFolders/inbox/messages/delta?"));
    }

    #[tokio::test]
    async fn reports_throttling_and_sign_out() {
        let s = serve(vec![token("r"), (429, "retry-after: 17\r\n", "{}".into())]).await;
        assert!(matches!(
            sync(&mut outlook(&s), Folder::Inbox, None).await,
            Err(Error::Throttled(17))
        ));
        let s = serve(vec![(400, "", r#"{"error":"invalid_grant"}"#.into())]).await;
        assert!(matches!(
            sync(&mut outlook(&s), Folder::Inbox, None).await,
            Err(Error::SignedOut)
        ));
    }

    #[tokio::test]
    async fn expired_access_token_is_renewed_once() {
        let s = serve(vec![
            token("r"),
            (401, "", "{}".into()),
            token("r2"),
            page(&["1"], r#""@odata.deltaLink":"{base}/d""#),
        ])
        .await;
        assert_eq!(
            sync(&mut outlook(&s), Folder::Inbox, None)
                .await
                .unwrap()
                .messages
                .len(),
            1
        );
    }

    #[test]
    fn ignores_deletions_and_drafts() {
        let gone: Mail =
            serde_json::from_str(r#"{"id":"1","@removed":{"reason":"deleted"}}"#).unwrap();
        assert!(message(gone, Folder::Inbox).is_none());
        let draft = r#"{"id":"1","isDraft":true,"receivedDateTime":"2026-12-22T09:00:00Z","body":{"content":"x"}}"#;
        assert!(message(serde_json::from_str(draft).unwrap(), Folder::Sent).is_none());
    }

    #[test]
    fn mail_id_matches_apple_mail() {
        let mail = |id: &str| {
            let json = format!(
                r#"{{"id":"AAk","internetMessageId":{id},"receivedDateTime":"2026-12-22T09:00:00Z",
                "body":{{"content":"x"}}}}"#
            );
            message(serde_json::from_str(&json).unwrap(), Folder::Inbox)
                .unwrap()
                .external_id
        };
        assert_eq!(mail(r#""<a.b@firma.de>""#), "a.b@firma.de");
        assert_eq!(mail("null"), "AAk");
    }

    #[tokio::test]
    async fn sent_mail_is_mine_and_names_the_other_side() {
        let mail = r#"{"value":[{"id":"1","internetMessageId":"<s@x>","conversationId":"c",
            "from":{"emailAddress":{"name":"Ich","address":"ich@firma.de"}},
            "toRecipients":[{"emailAddress":{"name":"Jana","address":"jana@firma.de"}}],
            "receivedDateTime":"2026-12-22T09:00:00Z","hasAttachments":true,
            "body":{"content":"Anbei"},"isDraft":false}],"@odata.deltaLink":"{base}/d"}"#;
        let s = serve(vec![token("r"), (200, "", mail.into())]).await;
        let got = sync(&mut outlook(&s), Folder::Sent, None).await.unwrap();
        let m = &got.messages[0];
        assert_eq!((&m.author[..], m.mine, m.bulk), ("Jana", true, false));
        assert_eq!((&m.external_id[..], &m.thread_id[..]), ("sent:s@x", "c"));
        assert_eq!(m.context, "Attachments: yes");
        assert!(s.seen.lock().unwrap()[1].contains("/me/mailFolders/sentitems/messages/delta?"));
    }
}
