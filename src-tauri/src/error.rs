#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Datenbank: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("Netzwerk: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Datei: {0}")]
    Io(#[from] std::io::Error),
    #[error("Antwort nicht lesbar: {0}")]
    Json(#[from] serde_json::Error),
    /// The stored login no longer works, the user has to sign in again.
    #[error("Bitte neu anmelden.")]
    SignedOut,
    /// macOS keeps the user's answer; only they can change it.
    #[error(
        "Noctado darf Apple Mail nicht lesen. Erlauben unter Systemeinstellungen → Datenschutz & Sicherheit → Automation → Noctado."
    )]
    MailNotAllowed,
    /// The server asked us to wait this many seconds.
    #[error("Dienst ist gerade ausgelastet, nächster Versuch in {0} s.")]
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
