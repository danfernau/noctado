<h1 align="center">Noctado</h1>

<p align="center"><strong>Your to-do list that fills itself.</strong><br>
A Mac app that reads your mail and Teams chats, finds what you have to do, and never sends a word of it anywhere.</p>

<p align="center"><a href="https://noctado.com">noctado.com</a></p>

<p align="center">
  <a href="https://github.com/danfernau/noctado/actions/workflows/ci.yml"><img src="https://github.com/danfernau/noctado/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/macOS-13.3%2B%20·%20Apple%20Silicon-lightgrey" alt="macOS 13.3 or newer, Apple Silicon">
</p>

![A moon looks at Apple Mail, Teams, Slack and Granola in turn. A sentence in each becomes a to-do in Noctado, and two minutes later it looks again](docs/images/sources.gif)

<p align="center"><sub>Animation with invented messages. Apple Mail, Outlook and Teams work today, <strong>Slack and Granola are coming soon</strong>.</sub></p>

## What it does

- **Finds tasks** in Apple Mail, Outlook and Teams, with deadline and the sentence that proves it.
- **Keeps your promises:** "I'll send it by Friday" becomes a to-do.
- **Knows who owes you:** what you asked others for waits in its own section and reminds you to follow up.
- **Notices what is done** when a later message says so, and asks. It never ticks anything off by itself.
- **Merges duplicates**, even in other words and from different sources.
- **Takes notes** typed or spoken: "call Jana every Monday at 2 pm".

![Suggestions arrive on the list, one is accepted, one dismissed](docs/images/demo.gif)

<p align="center"><sub>The real interface, in English or German. Messages can be in either language too.</sub></p>

You decide with one key: `↵` accept, `X` dismiss, `Z` undo. [All keys and features](docs/usage.md)

## Private by design

A 4B language model (Qwen3.5, via llama.cpp) runs on your Mac. There is no server, no account and no tracking. Noctado goes online only to load the model once, to fetch your messages from Microsoft if you connect Outlook or Teams, and, in released builds, to look for updates. It cannot send, change or delete messages. Message bodies are deleted after 30 days, logins are kept in the macOS keychain.

## How it works

```mermaid
flowchart LR
  M[Apple Mail] --> Q[(SQLite)]
  O[Outlook] --> Q
  T[Teams] --> Q
  N[Your notes] --> Q
  Q --> L[Local model<br>claims]
  L --> C[Rust code<br>checks]
  C -->|quote is real| S[Suggestion]
  C -->|quote is not there| D[dropped]
  S --> Y{You decide}
```

A small model makes mistakes, so nothing it says is trusted. **The model claims, the code checks:** every to-do needs a quote that really occurs in the message, dates need words that state them, and weekdays and rhythms are worked out in Rust. The model has no tools, so a mail that tries to give it orders can cause a silly suggestion at worst.

[Decisions, and what did not work](docs/decisions.md)

## How well it works

Measured with the app's own code on invented German and English messages, on a Mac with M4. "Check" counts only sets written after the prompts were finished; the others helped to improve them.

| | Check: found | Check: wrong | All: found | All: wrong |
|---|---|---|---|---|
| Tasks in mail, chats and notes | 12 of 12 | 0 | 88 of 89 | 1 |
| The same task in other words | 7 of 9 | 0 | 57 of 64 | 1 |
| A later message says it is done | 10 of 11 | 0 | 50 of 54 | 1 |
| Promises, and what others owe you | 6 of 7 | 1 | 26 of 28 | 2 |

The sets are small and cleaner than real mail, so read this as a direction, not a promise. [All results and how to run them](docs/evals.md)

## Known limits

- A deadline that is only named in a forwarded mail, or only as "today", is sometimes missed; the to-do is there without a date.
- Teams usually needs approval by your company's Microsoft admin.
- Every two weeks, or "the last Friday of the month", are not understood as rhythms.

## Try it

**Only look**, on any system with Node and pnpm:

```sh
pnpm install && pnpm demo
```

**Build the app**, on an Apple Silicon Mac with Xcode 26, Rust, Node and pnpm:

```sh
pnpm install
scripts/fetch-llama.sh
pnpm update-app               # builds and puts Noctado into Applications
```

On first start it loads the model (3 GB) and asks for access to Apple Mail. There is no ready-made download yet. [Teams and Outlook](docs/microsoft.md) · [Development](docs/development.md)

## Contributing

Issues and pull requests are welcome: [how to contribute](CONTRIBUTING.md). Please report vulnerabilities [privately](SECURITY.md).

## License

[MIT](LICENSE). Bundled or downloaded parts have their own: llama.cpp (MIT), the font Inter (OFL 1.1), the model Qwen3.5-4B (Apache 2.0).
