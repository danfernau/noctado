pub mod apple_mail;
pub mod microsoft;
pub mod outlook;
pub mod teams;

use crate::i18n::t;

/// One message from any source, already reduced to plain text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Message {
    pub source: String,
    /// Unique across all sources; mail uses its Message-ID without angle brackets.
    pub external_id: String,
    pub thread_id: String,
    pub author: String,
    pub subject: String,
    pub body: String,
    /// What was said before in a chat, already read, or the attachments of a sent mail.
    /// Only helps to understand the body.
    pub context: String,
    pub url: String,
    /// Unix seconds.
    pub sent_at: i64,
    /// The source itself, or our rules, consider this bulk mail.
    pub bulk: bool,
    /// Written by the user alone. `author` is then the other side.
    pub mine: bool,
}

impl Message {
    /// What the user wrote in it themselves: all, some lines of a chat, or nothing.
    pub fn own_words(&self) -> String {
        if self.source == teams::SOURCE {
            teams::own_lines(&self.body)
        } else if self.mine {
            self.body.clone()
        } else {
            String::new()
        }
    }
}

/// "Jana Keller und 3 weitere"
fn and_more(first: &str, more: usize) -> String {
    let (and, others) = (t("und", "and"), t("weitere", "others"));
    format!("{first} {and} {more} {others}")
}

/// Completes a mail the user sent. `from` is their address, `to` name and address of others.
/// The id differs from the received copy, or a mail to oneself would hide it from the inbox.
fn sent(mut m: Message, from: &str, to: &[(String, String)]) -> Message {
    let others: Vec<&str> = to
        .iter()
        .filter(|(_, address)| !address.eq_ignore_ascii_case(from))
        .map(|(name, _)| name.as_str())
        .collect();
    m.external_id = format!("sent:{}", m.external_id);
    m.author = match others.len() {
        0..=2 => others.join(", "),
        n => and_more(others[0], n - 1),
    };
    m.mine = true;
    // Notes to oneself come in through the inbox.
    m.bulk = others.is_empty() || m.body.is_empty();
    m
}

/// One page of a sync. `cursor` must be stored together with `messages`,
/// otherwise a crash in between loses mail.
#[derive(Debug)]
pub struct Batch {
    pub messages: Vec<Message>,
    pub cursor: String,
    pub more: bool,
}
