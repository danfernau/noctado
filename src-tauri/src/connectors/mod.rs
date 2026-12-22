pub mod apple_mail;
pub mod outlook;

/// One message from any source, already reduced to plain text.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub source: String,
    /// Unique across all sources; mail uses its Message-ID without angle brackets.
    pub external_id: String,
    pub thread_id: String,
    pub author: String,
    pub subject: String,
    pub body: String,
    pub url: String,
    /// Unix seconds.
    pub sent_at: i64,
    /// The source itself, or our rules, consider this bulk mail.
    pub bulk: bool,
}

/// One page of a sync. `cursor` must be stored together with `messages`,
/// otherwise a crash in between loses mail.
#[derive(Debug)]
pub struct Batch {
    pub messages: Vec<Message>,
    pub cursor: String,
    pub more: bool,
}
