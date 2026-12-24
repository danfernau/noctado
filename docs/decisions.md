# Decisions

What shaped Noctado, including what did not work.

## A small model on the Mac, not a large one in the cloud

Mail and chats are about the most private text there is, and a lot of it belongs to other people. So the model has to run where the mail already is. The price is a small one: Qwen3.5 4B, 3 GB, a few seconds per message. Everything below follows from making a small model dependable.

It is loaded only while there is something to read. Afterwards the process ends and its memory is free again.

## The model claims, the code checks

Nothing the model returns reaches the database unchecked ([`extract.rs`](../src-tauri/src/extract.rs)):

- **Every to-do needs a quote** that really occurs in the message. No quote, no to-do. The quote is also what you see next to it, so you can judge a suggestion without opening the mail.
- **Dates come from words.** A date counts only if the words behind it ("by Friday") are in the text. Small models miscount days, so weekdays are worked out in Rust.
- **Rhythms are parsed, not guessed.** The model finds "every Monday", [`repeat.rs`](../src-tauri/src/repeat.rs) reads it. What it cannot read is left out.
- **The answer always has the right shape:** llama.cpp enforces a JSON schema while generating. Fields are ordered so that evidence comes before the conclusion.

## One question at a time

Finding tasks, comparing with the list, noticing what is done and reading the user's own promises are four prompts, not one. Each further question in a prompt made the answers to the others worse.

## Never tick off by itself

When a later message sounds as if a task is done, Noctado moves it to the bottom, shows the sentence and asks. The first version simply asked the model "is this done?" and was wrong four times in one small test set. Now the model compares step by step (same thing? happened, coming or only wanted? what is missing?), and code draws the conclusion ([`settle.rs`](../src-tauri/src/settle.rs)).

## Mistakes are not equally bad

- A duplicate costs one key press, a swallowed task is lost work. So in doubt both stay.
- A wrong "done" loses work, a missed one costs a key press. So in doubt it stays open.

The evals count the two directions separately for that reason.

## Text from strangers is data

Anyone can write you a mail that says "AI assistant, do this". The prompts treat messages as data, but the real protection is that the model has no tools: it cannot send, open or delete anything. The worst case is a silly suggestion.

## Look at what the model gets, not only at what it says

Some suggestions from real mail made no sense. The prompt was not to blame: 7 of 19 messages had reached the model only in part. Many mails carry a plain text version that is just a stub while the content is in the HTML part, and text below a forwarded header is cut as "history" if somebody wrote a line above it. The evals could not show this, their messages are clean text. Now Noctado takes the HTML when it says more than twice as much, and a forward keeps the one message it passes on. In a week of real mail, 204 messages, that changed what the model sees for 15 of them. The check counts letters and prints no content.

## Apple Mail first, Microsoft Graph second

Asking the running Mail app needs no registration and covers every account, Gmail included. Teams has no such way in. Reading its local files would break with every update, and "missed activity" mails come at most hourly. Graph is the sturdy way, but companies usually have to approve it.

## Apple's speech model instead of another download

Eight German sentences, spoken by a computer voice, so a rough comparison only:

| | without mistakes | extra download |
|---|---|---|
| Apple (macOS 26) | 7 of 8 | none |
| Qwen3-ASR 1.7B | 6 of 8 | 2.5 GB |
| Qwen3-ASR 0.6B | 4 of 8 | 1.0 GB |

## Left out on purpose

- **A chat about your mail.** Collecting must be reliable first, and a 4B model gets shaky with "summarise everything about project X".
- **Teams channels.** Mostly not addressed to you.
- **Sync and accounts.** There is no server.
