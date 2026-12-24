//! Runs `llama-server` as a child process, reachable from this machine only.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::{Child, Command};

use crate::error::{Error, Result};
use crate::i18n::t;

/// Tokens per request: clipped mail, prompt and answer fit with room to spare.
const CONTEXT: usize = 8192;
const START_TIMEOUT: Duration = Duration::from_secs(90);

pub struct Llm {
    child: Child,
    base: String,
    key: String,
    http: reqwest::Client,
}

impl Llm {
    /// `slots`: requests answered at the same time. The app uses one, the evaluation more.
    /// `spawned` gets the pid before the model has loaded, so it can always be cleaned up.
    pub async fn start(
        server: &Path,
        model: &Path,
        slots: usize,
        spawned: impl FnOnce(u32),
    ) -> Result<Self> {
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let key = format!("{:032x}", rand::random::<u128>());
        let child = Command::new(server)
            .arg("--model")
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--ctx-size", &(CONTEXT * slots).to_string()])
            .args(["--parallel", &slots.to_string(), "--gpu-layers", "99"])
            // Via the environment: arguments are visible to every process on the Mac.
            .env("LLAMA_API_KEY", &key)
            // The server logs prompts, and prompts contain mail.
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                Error::other(format!(
                    "{}: {e}",
                    t("Modell startet nicht", "The model does not start")
                ))
            })?;
        if let Some(pid) = child.id() {
            spawned(pid);
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(120))
            .build()?;
        let mut llm = Self {
            child,
            base: format!("http://127.0.0.1:{port}"),
            key,
            http,
        };
        llm.wait_ready().await?;
        Ok(llm)
    }

    async fn wait_ready(&mut self) -> Result<()> {
        let start = std::time::Instant::now();
        while start.elapsed() < START_TIMEOUT {
            if let Some(status) = self.child.try_wait()? {
                return Err(Error::other(format!(
                    "{} ({status}).",
                    t(
                        "Modell beendet sich beim Start",
                        "The model quits at the start"
                    )
                )));
            }
            let health = self.http.get(format!("{}/health", self.base)).send().await;
            if health.is_ok_and(|r| r.status().is_success()) {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        Err(Error::other(t(
            "Modell antwortet nicht.",
            "The model does not answer.",
        )))
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }

    /// The server enforces `schema` while sampling, so the reply is always valid JSON
    /// unless it was cut off.
    pub async fn complete(&self, system: &str, user: &str, schema: &Value) -> Result<String> {
        let reply: Value = self
            .http
            .post(format!("{}/v1/chat/completions", self.base))
            .bearer_auth(&self.key)
            .json(&json!({
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user }
                ],
                "temperature": 0,
                "max_tokens": 700,
                "cache_prompt": true,
                "chat_template_kwargs": { "enable_thinking": false },
                "response_format": {
                    "type": "json_schema",
                    "json_schema": { "name": "todos", "strict": true, "schema": schema }
                }
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        reply["choices"][0]["message"]["content"]
            .as_str()
            .map(Into::into)
            .ok_or_else(|| {
                Error::other(t(
                    "Modell hat nichts geliefert.",
                    "The model returned nothing.",
                ))
            })
    }
}
