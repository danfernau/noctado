//! Reads new mail from the inbox through Microsoft Graph. Read-only scopes.

use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{Batch, Message};
use crate::error::{Error, Result};
use crate::extract::{is_bulk, strip_history};

const AUTH: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const SCOPE: &str = "offline_access User.Read Mail.Read";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
const FIRST_SYNC_DAYS: i64 = 7;
/// After Graph drops our cursor. Mail we already know is ignored by the database.
const RESYNC_DAYS: i64 = 30;

pub struct Outlook {
    http: Client,
    auth: String,
    graph: String,
    client_id: String,
    refresh_token: String,
    access: Option<(String, Instant)>,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub struct Account {
    pub name: String,
    pub address: String,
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

fn client() -> Result<Client> {
    Ok(Client::builder().timeout(Duration::from_secs(60)).build()?)
}

impl Outlook {
    pub fn new(client_id: &str, refresh_token: &str) -> Result<Self> {
        Ok(Self {
            http: client()?,
            auth: AUTH.into(),
            graph: GRAPH.into(),
            client_id: client_id.into(),
            refresh_token: refresh_token.into(),
            access: None,
        })
    }

    /// Microsoft rotates it; the caller stores the current one.
    pub fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    /// Browser login with PKCE. The answer arrives on a local port, no secret involved.
    pub async fn login(client_id: &str, open: impl FnOnce(&str) -> Result<()>) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!("http://localhost:{}", listener.local_addr()?.port());
        let verifier = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let state = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let url = url::Url::parse_with_params(
            &format!("{AUTH}/authorize"),
            [
                ("client_id", client_id),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("scope", SCOPE),
                ("state", &state),
                ("code_challenge", &challenge),
                ("code_challenge_method", "S256"),
                ("prompt", "select_account"),
            ],
        )
        .map_err(|e| Error::other(e.to_string()))?;
        open(url.as_str())?;

        let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(&listener, &state))
            .await
            .map_err(|_| Error::other("Anmeldung abgelaufen, bitte noch einmal."))??;
        let mut me = Self::new(client_id, "")?;
        me.token(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ])
        .await?;
        if me.refresh_token.is_empty() {
            return Err(Error::other(
                "Microsoft hat keine dauerhafte Anmeldung erlaubt.",
            ));
        }
        Ok(me)
    }

    async fn token(&mut self, grant: &[(&str, &str)]) -> Result<()> {
        let mut form = vec![("client_id", self.client_id.as_str()), ("scope", SCOPE)];
        form.extend_from_slice(grant);
        let res = self
            .http
            .post(format!("{}/token", self.auth))
            .form(&form)
            .send()
            .await?;
        if res.status() == StatusCode::BAD_REQUEST || res.status() == StatusCode::UNAUTHORIZED {
            #[derive(Deserialize, Default)]
            struct Failure {
                #[serde(default)]
                error: String,
                #[serde(default)]
                error_description: String,
            }
            let f: Failure = res.json().await.unwrap_or_default();
            return Err(match f.error.as_str() {
                "invalid_grant" | "interaction_required" => Error::SignedOut,
                _ => Error::other(first_line(&f.error_description)),
            });
        }
        let t: Tokens = ok(res)?.json().await?;
        if let Some(r) = t.refresh_token {
            self.refresh_token = r;
        }
        // One minute early, so a token never expires mid-request.
        let life = Duration::from_secs(t.expires_in.saturating_sub(60));
        self.access = Some((t.access_token, Instant::now() + life));
        Ok(())
    }

    async fn get(&mut self, url: &str) -> Result<Response> {
        // Cursors come from the database; never send the token anywhere but Graph.
        if !url.starts_with(&format!("{}/", self.graph)) {
            return Err(Error::other("Unerwartete Adresse von Microsoft."));
        }
        for retry in [false, true] {
            if retry
                || self
                    .access
                    .as_ref()
                    .is_none_or(|(_, until)| *until <= Instant::now())
            {
                let refresh = self.refresh_token.clone();
                self.token(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)])
                    .await?;
            }
            let token = self
                .access
                .as_ref()
                .map(|(t, _)| t.as_str())
                .unwrap_or_default();
            let res = self
                .http
                .get(url)
                .bearer_auth(token)
                .header("Prefer", "IdType=\"ImmutableId\"")
                .header("Prefer", "outlook.body-content-type=\"text\"")
                .header("Prefer", "odata.maxpagesize=25")
                .send()
                .await?;
            if res.status() != StatusCode::UNAUTHORIZED {
                return Ok(res);
            }
        }
        Err(Error::SignedOut)
    }

    pub async fn account(&mut self) -> Result<Account> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Me {
            display_name: Option<String>,
            mail: Option<String>,
            user_principal_name: Option<String>,
        }
        let url = format!(
            "{}/me?$select=displayName,mail,userPrincipalName",
            self.graph
        );
        let me: Me = ok(self.get(&url).await?)?.json().await?;
        let address = me.mail.or(me.user_principal_name).unwrap_or_default();
        Ok(Account {
            name: me.display_name.unwrap_or_else(|| address.clone()),
            address,
        })
    }

    fn first_page(&self, days: i64) -> String {
        let since =
            (Utc::now() - chrono::Duration::days(days)).to_rfc3339_opts(SecondsFormat::Secs, true);
        format!(
            "{}/me/mailFolders/inbox/messages/delta?$select=internetMessageId,conversationId,subject,\
             from,receivedDateTime,webLink,body,inferenceClassification,isDraft\
             &$filter=receivedDateTime+ge+{since}",
            self.graph
        )
    }

    /// One page. Call again with the returned cursor while `more` is set.
    pub async fn sync(&mut self, cursor: Option<&str>) -> Result<Batch> {
        let url = cursor.map_or_else(|| self.first_page(FIRST_SYNC_DAYS), Into::into);
        let mut res = self.get(&url).await?;
        if res.status() == StatusCode::GONE {
            let fresh = self.first_page(RESYNC_DAYS);
            res = self.get(&fresh).await?;
        }
        let page: Page = ok(res)?.json().await?;
        let more = page.next.is_some();
        let cursor = page
            .next
            .or(page.delta)
            .ok_or_else(|| Error::other("Microsoft hat keinen Sync-Stand geliefert."))?;
        Ok(Batch {
            messages: page.value.into_iter().filter_map(message).collect(),
            cursor,
            more,
        })
    }
}

fn message(m: Mail) -> Option<Message> {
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
    Some(Message {
        source: "outlook".into(),
        thread_id: m.conversation_id.unwrap_or_else(|| id.clone()),
        external_id: id,
        author,
        subject: m.subject.unwrap_or_default(),
        bulk: is_bulk(&address, &body, other),
        body: strip_history(&body),
        url: m.web_link.unwrap_or_default(),
        sent_at: received.timestamp(),
    })
}

fn ok(res: Response) -> Result<Response> {
    match res.status() {
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            let wait = res
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.parse().ok());
            Err(Error::Throttled(wait.unwrap_or(60).clamp(1, 3600)))
        }
        StatusCode::FORBIDDEN => Err(Error::other(
            "Kein Zugriff aufs Postfach. Meist fehlt die Admin-Freigabe.",
        )),
        _ => Ok(res.error_for_status()?),
    }
}

fn first_line(s: &str) -> String {
    let line = s.lines().next().unwrap_or_default();
    if line.is_empty() {
        "Anmeldung fehlgeschlagen.".into()
    } else {
        line.into()
    }
}

async fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut s, _) = listener.accept().await?;
        let mut buf = vec![0; 16 * 1024];
        let read = tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf)).await;
        let Ok(Ok(n)) = read else { continue };
        let answer = parse_redirect(&String::from_utf8_lossy(&buf[..n]), state);
        // Browsers also ask for /favicon.ico; anything without our state is not the answer.
        let (status, text) = match &answer {
            None => ("404 Not Found", "Nicht gefunden."),
            Some(Ok(_)) => ("200 OK", "Angemeldet. Du kannst dieses Fenster schließen."),
            Some(Err(_)) => ("200 OK", "Anmeldung nicht möglich. Details stehen in Nox."),
        };
        let page = format!("<!doctype html><meta charset=utf-8><title>Nox</title><p>{text}</p>");
        let head = format!(
            "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\n\
             content-length: {}\r\nconnection: close\r\n\r\n",
            page.len()
        );
        let _ = s.write_all(format!("{head}{page}").as_bytes()).await;
        if let Some(answer) = answer {
            return answer;
        }
    }
}

fn parse_redirect(request: &str, state: &str) -> Option<Result<String>> {
    let path = request.strip_prefix("GET ")?.split(' ').next()?;
    let url = url::Url::parse(&format!("http://localhost{path}")).ok()?;
    let get = |k: &str| {
        url.query_pairs()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.into_owned())
    };
    if get("state")? != state {
        return None;
    }
    Some(match get("code") {
        Some(code) => Ok(code),
        None => Err(Error::other(first_line(
            &get("error_description")
                .or(get("error"))
                .unwrap_or_default(),
        ))),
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
    fn outlook(s: &TestServer) -> Outlook {
        let mut o = Outlook::new("app", "old").unwrap();
        o.auth = s.base.clone();
        o.graph = s.base.clone();
        o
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
        let a = o.sync(None).await.unwrap();
        assert_eq!((a.messages.len(), a.more), (2, true));
        assert_eq!(a.messages[0].author, "Jana");
        let b = o.sync(Some(&a.cursor)).await.unwrap();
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
            outlook(&s)
                .sync(Some(&cursor))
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
            outlook(&s).sync(None).await,
            Err(Error::Throttled(17))
        ));
        let s = serve(vec![(400, "", r#"{"error":"invalid_grant"}"#.into())]).await;
        assert!(matches!(
            outlook(&s).sync(None).await,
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
        assert_eq!(outlook(&s).sync(None).await.unwrap().messages.len(), 1);
    }

    #[tokio::test]
    async fn never_sends_the_token_to_another_host() {
        let s = serve(vec![]).await;
        assert!(
            outlook(&s)
                .sync(Some("https://evil.example/x"))
                .await
                .is_err()
        );
        assert!(s.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn ignores_deletions_and_drafts() {
        let gone: Mail =
            serde_json::from_str(r#"{"id":"1","@removed":{"reason":"deleted"}}"#).unwrap();
        assert!(message(gone).is_none());
        let draft = r#"{"id":"1","isDraft":true,"receivedDateTime":"2026-12-22T09:00:00Z","body":{"content":"x"}}"#;
        assert!(message(serde_json::from_str(draft).unwrap()).is_none());
    }

    #[test]
    fn mail_id_matches_apple_mail() {
        let mail = |id: &str| {
            let json = format!(
                r#"{{"id":"AAk","internetMessageId":{id},"receivedDateTime":"2026-12-22T09:00:00Z",
                "body":{{"content":"x"}}}}"#
            );
            message(serde_json::from_str(&json).unwrap())
                .unwrap()
                .external_id
        };
        assert_eq!(mail(r#""<a.b@firma.de>""#), "a.b@firma.de");
        assert_eq!(mail("null"), "AAk");
    }

    #[test]
    fn redirect_needs_our_state() {
        let ok = parse_redirect("GET /?code=abc&state=s HTTP/1.1\r\n", "s");
        assert_eq!(ok.unwrap().unwrap(), "abc");
        assert!(parse_redirect("GET /?code=abc&state=x HTTP/1.1\r\n", "s").is_none());
        assert!(parse_redirect("GET /favicon.ico HTTP/1.1\r\n", "s").is_none());
        assert!(
            parse_redirect("GET /?error=access_denied&state=s HTTP/1.1\r\n", "s")
                .unwrap()
                .is_err()
        );
    }
}
