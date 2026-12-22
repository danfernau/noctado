pub mod apple_mail;
pub mod microsoft;
pub mod outlook;
pub mod teams;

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
    /// What was said before in a chat, already read. Only helps to understand the body.
    pub context: String,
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
