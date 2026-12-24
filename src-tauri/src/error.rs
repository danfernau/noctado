use crate::i18n::t;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{what}: {0}", what = t("Datenbank", "Database"))]
    Db(#[from] rusqlite::Error),
    #[error("{what}: {0}", what = t("Netzwerk", "Network"))]
    Http(#[from] reqwest::Error),
    #[error("{what}: {0}", what = t("Datei", "File"))]
    Io(#[from] std::io::Error),
    #[error("{what}: {0}", what = t("Antwort nicht lesbar", "Answer not readable"))]
    Json(#[from] serde_json::Error),
    /// The stored login no longer works, the user has to sign in again.
    #[error("{}", t("Bitte neu anmelden.", "Please sign in again."))]
    SignedOut,
    /// macOS keeps the user's answer; only they can change it.
    #[error(
        "{}",
        t(
            "Noctado darf Apple Mail nicht lesen. Erlauben unter Systemeinstellungen → Datenschutz & Sicherheit → Automation → Noctado.",
            "Noctado may not read Apple Mail. Allow it in System Settings → Privacy & Security → Automation → Noctado."
        )
    )]
    MailNotAllowed,
    /// The server asked us to wait this many seconds.
    #[error("{busy} {0} s.", busy = t(
            "Dienst ist gerade ausgelastet, nächster Versuch in",
            "The service is busy, next try in"
        )
    )]
    Throttled(u64),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn other(msg: impl Into<String>) -> Self {
        Self::Other(msg.into())
    }
}

// Tauri commands need a serializable error; the UI only shows the text.
impl serde::Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
