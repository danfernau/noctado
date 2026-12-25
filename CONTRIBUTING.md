# Contributing

Bug reports, ideas and pull requests are welcome. For anything larger, please open an issue first, so nobody works for nothing.

## Never post real messages

Noctado reads private mail and chats. Issues, tests, evals and screenshots must contain **only invented messages, names and addresses**. If a real message caused a bug, rewrite it until nothing in it is real and the bug still shows.

## Pull requests

1. Fork the repository and create a branch.
2. Set up as described in [Development](docs/development.md). For the interface alone, `pnpm install && pnpm demo` is enough, on any system.
3. Run what CI runs:

   ```sh
   pnpm build && pnpm test
   scripts/fetch-llama.sh     # once, the Rust build needs it
   cd src-tauri
   cargo fmt --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

   The Rust part needs an Apple Silicon Mac with Xcode 26. Without one, leave it to CI and say so in the pull request.
4. Open a pull request against `main`: what changes, and why. On your first one, CI starts only after a maintainer approves it.

## Good to know

- [Decisions](docs/decisions.md) explains why things are the way they are, and what did not work.
- Text in the interface is always in both languages, where it is used: `t("deutsch", "english")`.
- If you change a prompt, run the [evals](docs/evals.md) and put the results before and after into the pull request.

Contributions are licensed under the [MIT license](LICENSE), like the rest of the project.
