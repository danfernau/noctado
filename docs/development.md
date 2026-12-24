# Development

Needs an Apple Silicon Mac, Xcode 26 or newer, Rust, Node and pnpm.

```sh
pnpm install
scripts/fetch-llama.sh        # llama.cpp, once
pnpm tauri dev                # NOCTADO_DATA_DIR=/path keeps test data apart
pnpm demo                     # only the interface, in the browser, with invented messages
```

| | |
|---|---|
| `pnpm test`, `cargo test` in `src-tauri` | tests |
| [Evals](evals.md) | how good the model's answers are |
| `pnpm update-app` | builds Noctado and replaces the installed app; data and model stay |
| `pnpm release` | signed, notarized build with update files; uploads nothing |

`cargo test --lib real_mail -- --ignored --nocapture` checks reading against your real mailbox and prints only numbers. The speech helper can be tried without a microphone: `src-tauri/binaries/speech/noctado-speech file recording.wav`.

`pnpm update-app` signs with your own "Apple Development" certificate if there is one, so that macOS remembers permissions. That build contains your Apple ID address: do not hand it out.

## Where things are

| | |
|---|---|
| `src-tauri/src/pipeline.rs` | the loop: fetch, read, clean up, wait |
| `src-tauri/src/connectors/` | one module per source |
| `src-tauri/src/extract.rs` | prompt, schema and check for tasks in messages |
| `src-tauri/src/outgoing.rs` | promises and "waiting for" in the user's own messages |
| `src-tauri/src/settle.rs` | notices that something is done |
| `src-tauri/src/same.rs` | recognises the same task in other words |
| `src-tauri/src/repeat.rs`, `remind.rs` | rhythms and notifications |
| `src-tauri/src/history.rs` | search, what was read, hit rate |
| `src-tauri/src/update.rs` | finds and installs new versions |
| `src-tauri/src/legacy.rs` | takes over data from Nox, the app's name until December 2026 |
| `src/` | the interface, without access to network or tokens |
| `src/i18n.ts`, `src-tauri/src/i18n.rs` | `t("deutsch", "english")`: both texts stand where they are used |
| `src-tauri/lang/` | texts macOS shows when it asks for permission |
| `demo/` | stands in for the Rust side in `pnpm demo` |

## Releasing

Once:

1. **Certificate** "Developer ID Application", needs the paid Apple Developer Program ([guide](https://v2.tauri.app/distribute/sign/macos/)).
2. **Notarization:** create an API key in App Store Connect, set `APPLE_API_ISSUER`, `APPLE_API_KEY` (key ID) and `APPLE_API_KEY_PATH` (`.p8` file).
3. **Update key:** `pnpm tauri signer generate -w ~/.tauri/noctado.key`, put the content of `noctado.key.pub` as `pubkey` into `src-tauri/tauri.release.conf.json`. If the key has a password, set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. **Back up the private key:** without it no installed app ever gets an update again.
4. **Update address** as `endpoints` in the same file, on GitHub `https://github.com/NAME/noctado/releases/latest/download/latest.json`. It must be readable without a login and is fixed in every app handed out.

Each time: raise `version` in `src-tauri/Cargo.toml` (the only place), commit, `pnpm release`. It lists what is missing and prints the command to publish. `pnpm release --trial` builds the same with the development certificate and without notarization, only for checking.
