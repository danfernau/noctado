//! Runs `noctado-speech`, which listens and transcribes on this Mac. The microphone is open
//! exactly as long as that process lives and its stdin is open.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::error::{Error, Result};
use crate::i18n::t;

const FINISH_TIMEOUT: Duration = Duration::from_secs(10);

/// What the UI hears while the user speaks.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "lowercase")]
pub enum Heard {
    Text(String),
    Error(String),
    /// Stopped from outside, e.g. the window was closed.
    Closed,
}

pub struct Speech {
    helper: PathBuf,
    /// False on Macs before macOS 26, and until `check` has run.
    available: AtomicBool,
    heard: Arc<dyn Fn(Heard) + Send + Sync>,
    running: Mutex<Option<Running>>,
}

struct Running {
    child: Child,
    reader: JoinHandle<Option<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Line {
    Text(String),
    Final(String),
    Error(String),
}

impl Speech {
    pub fn new(helper: PathBuf, heard: impl Fn(Heard) + Send + Sync + 'static) -> Self {
        Self {
            available: AtomicBool::new(false),
            helper,
            heard: Arc::new(heard),
            running: Mutex::default(),
        }
    }

    /// Takes about half a second, so not while the app starts.
    pub async fn check(&self) {
        let check = Command::new(&self.helper).arg("check").output().await;
        let ok = check.is_ok_and(|o| o.stdout.starts_with(b"ok"));
        self.available.store(ok, Ordering::Relaxed);
    }

    pub fn available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }

    /// `language`: "de" or "en", None as the Mac.
    pub async fn start(&self, language: Option<&str>) -> Result<()> {
        let mut slot = self.running.lock().await;
        *slot = None; // kill_on_drop ends an earlier recording
        let mut child = Command::new(&self.helper)
            .arg("listen")
            .args(language)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let out = child.stdout.take().ok_or_else(|| {
            Error::other(t(
                "Aufnahme startet nicht.",
                "The recording does not start.",
            ))
        })?;
        let heard = self.heard.clone();
        let reader = tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                match serde_json::from_str(&line) {
                    Ok(Line::Text(t)) => heard(Heard::Text(t)),
                    Ok(Line::Final(t)) => return Some(t),
                    Ok(Line::Error(code)) => {
                        heard(Heard::Error(explain(&code)));
                        return None;
                    }
                    Err(_) => {}
                }
            }
            None
        });
        *slot = Some(Running { child, reader });
        Ok(())
    }

    /// Ends the recording and returns everything that was said.
    pub async fn stop(&self) -> Result<String> {
        let Some(mut run) = self.running.lock().await.take() else {
            return Err(Error::other(t(
                "Es läuft keine Aufnahme.",
                "Nothing is being recorded.",
            )));
        };
        drop(run.child.stdin.take());
        match tokio::time::timeout(FINISH_TIMEOUT, run.reader).await {
            Ok(Ok(Some(text))) => Ok(text),
            _ => Err(Error::other(t(
                "Aufnahme abgebrochen, bitte noch einmal.",
                "The recording was cut off, please try again.",
            ))),
        }
    }

    pub async fn cancel(&self) {
        if self.running.lock().await.take().is_some() {
            (self.heard)(Heard::Closed);
        }
    }
}

fn explain(code: &str) -> String {
    match code {
        "denied" => t("Noctado darf das Mikrofon nicht nutzen. Erlauben unter Systemeinstellungen → Datenschutz & Sicherheit → Mikrofon.", "Noctado may not use the microphone. Allow it in System Settings → Privacy & Security → Microphone."),
        "nomic" => t("Kein Mikrofon gefunden.", "No microphone found."),
        "unsupported" => t("Deine Sprache wird nicht unterstützt.", "Your language is not supported."),
        _ => t("Spracherkennung ist gerade nicht möglich.", "Speech recognition is not possible right now."),
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn speech(script: &str) -> (Speech, Arc<std::sync::Mutex<Vec<Heard>>>) {
        let path = std::env::temp_dir().join(format!("noctado-speech-{}", rand::random::<u64>()));
        let script = format!("#!/bin/sh\n[ $1 = check ] && echo ok && exit\n{script}\n");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let l = log.clone();
        (Speech::new(path, move |h| l.lock().unwrap().push(h)), log)
    }

    #[tokio::test]
    async fn closing_stdin_ends_the_recording() {
        // `cat` returns only once stdin is closed.
        let (s, log) = speech(r#"echo '{"text":"Mama"}'; cat; echo '{"final":"Mama anrufen"}'"#);
        s.check().await;
        assert!(s.available());
        s.start(None).await.unwrap();
        assert_eq!(s.stop().await.unwrap(), "Mama anrufen");
        assert_eq!(*log.lock().unwrap(), [Heard::Text("Mama".into())]);
        assert!(s.stop().await.is_err());
    }

    #[tokio::test]
    async fn explains_a_blocked_microphone() {
        let (s, log) = speech(r#"echo '{"error":"denied"}'; exit 1"#);
        s.start(None).await.unwrap();
        assert!(s.stop().await.is_err());
        assert!(matches!(&log.lock().unwrap()[0], Heard::Error(e) if e.contains("Mikrofon")));
    }

    #[tokio::test]
    async fn missing_helper_only_hides_the_feature() {
        let s = Speech::new("/nope".into(), |_| {});
        s.check().await;
        assert!(!s.available());
    }
}
