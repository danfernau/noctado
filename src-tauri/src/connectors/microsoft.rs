//! Login and requests for Microsoft Graph. Read-only permissions.

use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::error::{Error, Result};
use crate::i18n::t;

const LOGIN: &str = "https://login.microsoftonline.com";
const GRAPH: &str = "https://graph.microsoft.com/v1.0";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// What one source asks for.
pub struct Access {
    pub scope: &'static str,
    /// "common", or "organizations" where personal accounts are not supported.
    pub accounts: &'static str,
    /// Shown when Microsoft refuses.
    pub denied: fn() -> &'static str,
}

/// One login with one permission. Each source has its own, so that Teams never
/// holds the right to read mail and either can be disconnected alone.
pub struct Graph {
    http: Client,
    pub(super) auth: String,
    pub(super) base: String,
    client_id: String,
    access_to: &'static Access,
    refresh_token: String,
    token: Option<(String, Instant)>,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

pub struct Account {
    pub id: String,
    pub name: String,
    pub address: String,
}

fn client() -> Result<Client> {
    Ok(Client::builder().timeout(Duration::from_secs(60)).build()?)
}

impl Graph {
    pub fn new(access_to: &'static Access, client_id: &str, refresh_token: &str) -> Result<Self> {
        Ok(Self {
            http: client()?,
            auth: format!("{LOGIN}/{}/oauth2/v2.0", access_to.accounts),
            base: GRAPH.into(),
            access_to,
            client_id: client_id.into(),
            refresh_token: refresh_token.into(),
            token: None,
        })
    }

    /// Microsoft rotates it; the caller stores the current one.
    pub fn refresh_token(&self) -> &str {
        &self.refresh_token
    }

    /// Browser login with PKCE. The answer arrives on a local port, no secret involved.
    pub async fn login(
        access_to: &'static Access,
        client_id: &str,
        open: impl FnOnce(&str) -> Result<()>,
    ) -> Result<Self> {
        let mut me = Self::new(access_to, client_id, "")?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let redirect = format!("http://localhost:{}", listener.local_addr()?.port());
        let verifier = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let state = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let url = url::Url::parse_with_params(
            &format!("{}/authorize", me.auth),
            [
                ("client_id", client_id),
                ("response_type", "code"),
                ("redirect_uri", &redirect),
                ("scope", access_to.scope),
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
            .map_err(|_| {
                Error::other(t(
                    "Anmeldung abgelaufen, bitte noch einmal.",
                    "The sign-in timed out, please try again.",
                ))
            })??;
        me.renew(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("code_verifier", &verifier),
        ])
        .await?;
        if me.refresh_token.is_empty() {
            return Err(Error::other(t(
                "Microsoft hat keine dauerhafte Anmeldung erlaubt.",
                "Microsoft did not allow a lasting sign-in.",
            )));
        }
        Ok(me)
    }

    async fn renew(&mut self, grant: &[(&str, &str)]) -> Result<()> {
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("scope", self.access_to.scope),
        ];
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
        let t: Tokens = self.ok(res)?.json().await?;
        if let Some(r) = t.refresh_token {
            self.refresh_token = r;
        }
        // One minute early, so a token never expires mid-request.
        let life = Duration::from_secs(t.expires_in.saturating_sub(60));
        self.token = Some((t.access_token, Instant::now() + life));
        Ok(())
    }

    pub(super) async fn get(&mut self, url: &str) -> Result<Response> {
        // Cursors come from the database; never send the token anywhere but Graph.
        if !url.starts_with(&format!("{}/", self.base)) {
            return Err(Error::other(t(
                "Unerwartete Adresse von Microsoft.",
                "Unexpected address from Microsoft.",
            )));
        }
        for retry in [false, true] {
            if retry
                || self
                    .token
                    .as_ref()
                    .is_none_or(|(_, until)| *until <= Instant::now())
            {
                let refresh = self.refresh_token.clone();
                self.renew(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)])
                    .await?;
            }
            let token = self
                .token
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
            id: String,
            display_name: Option<String>,
            mail: Option<String>,
            user_principal_name: Option<String>,
        }
        let url = format!(
            "{}/me?$select=id,displayName,mail,userPrincipalName",
            self.base
        );
        let res = self.get(&url).await?;
        let me: Me = self.ok(res)?.json().await?;
        let address = me.mail.or(me.user_principal_name).unwrap_or_default();
        Ok(Account {
            id: me.id,
            name: me.display_name.unwrap_or_else(|| address.clone()),
            address,
        })
    }

    pub(super) fn ok(&self, res: Response) -> Result<Response> {
        match res.status() {
            StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                let wait = res
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()?.parse().ok());
                Err(Error::Throttled(wait.unwrap_or(60).clamp(1, 3600)))
            }
            StatusCode::FORBIDDEN => Err(Error::other((self.access_to.denied)())),
            _ => Ok(res.error_for_status()?),
        }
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
            None => ("404 Not Found", t("Nicht gefunden.", "Not found.")),
            Some(Ok(_)) => (
                "200 OK",
                t(
                    "Angemeldet. Du kannst dieses Fenster schließen.",
                    "Signed in. You can close this window.",
                ),
            ),
            Some(Err(_)) => (
                "200 OK",
                t(
                    "Anmeldung nicht möglich. Details stehen in Noctado.",
                    "Sign-in failed. Noctado shows the details.",
                ),
            ),
        };
        let page =
            format!("<!doctype html><meta charset=utf-8><title>Noctado</title><p>{text}</p>");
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
impl Graph {
    pub fn fake(access_to: &'static Access, s: &crate::testserver::TestServer) -> Self {
        let mut g = Self::new(access_to, "app", "old").unwrap();
        g.auth = s.base.clone();
        g.base = s.base.clone();
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testserver::{TestServer, serve};

    fn graph(s: &TestServer) -> Graph {
        Graph::fake(&super::super::outlook::ACCESS, s)
    }

    #[tokio::test]
    async fn never_sends_the_token_to_another_host() {
        let s = serve(vec![]).await;
        assert!(graph(&s).get("https://evil.example/x").await.is_err());
        assert!(s.seen.lock().unwrap().is_empty());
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
