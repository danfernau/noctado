# Evals

Every prompt is measured with the app's own code against messages with known answers. All messages in `eval/` are invented, German and English.

Measured on 24 December 2026 with Qwen3.5-4B Q4_K_M, temperature 0, on a Mac with M4 and 24 GB. "Seconds" is the time for the whole set divided by its messages, four at a time.

## Tasks in messages

"Right" is the share of suggestions that are correct, "found" the share of tasks that were noticed.

| Set | Messages | Right | Found | Date right |
|---|---|---|---|---|
| synthetic (mail) | 40 | 22/23 | 22/22 | 21/22 |
| chats-1 | 16 | 9/9 | 9/9 | 8/9 |
| chats-2 | 16 | 8/8 | 8/8 | 8/8 |
| chats-3 | 16 | 8/8 | 8/9 | 7/8 |
| **chats-4** | 12 | 7/7 | 7/7 | 7/7 |
| **forwards-1** (mail) | 8 | 5/5 | 5/5 | 3/5 |
| repeat-1 (own notes, rhythms) | 18 | 16/16 | 16/16 | 16/16 |
| repeat-2 (own notes, rhythms) | 15 | 13/13 | 13/13 | 12/13 |

Mail takes 2.2 seconds per message. No rhythm was wrong.

## The same task in other words

| Set | Cases | Duplicates found | Wrongly merged |
|---|---|---|---|
| duplicates-1 | 34 | 13/15 | 0/19 |
| duplicates-2 | 29 | 12/13 | 0/16 |
| duplicates-3 | 26 | 11/12 | 1/14 |
| duplicates-4 | 18 | 8/8 | 0/10 |
| duplicates-5 | 16 | 6/7 | 0/9 |
| **duplicates-6** | 20 | 7/9 | 0/11 |

The one wrong merge took a dentist's appointment for a paediatrician's.

## Is it done?

| Set | Messages | Noticed | Wrong | Missed |
|---|---|---|---|---|
| settle-1 | 30 | 15 | 0 | 1 |
| settle-2 | 30 | 15 | 0 | 1 |
| settle-3 | 24 | 10 | 1 | 1 |
| **settle-4** | 24 | 10 | 0 | 1 |

## Promises, and what others owe you

| Set | Messages | Found | Wrong | Missed | Date wrong |
|---|---|---|---|---|---|
| outgoing-1 | 24 | 11 | 0 | 0 | 0 |
| outgoing-2 | 24 | 9 | 1 | 1 | 0 |
| **outgoing-3** | 20 | 6 | 1 | 1 | 0 |

## How much this proves

- **The sets are small.** One message more or less moves a result by several percent.
- **Most sets were used to improve the prompts.** Only the last set of each family, in bold, was written afterwards to check. Those are the numbers to trust.
- **Invented messages are cleaner than real ones.** They have no HTML, no signatures over ten lines and no half-read text. What went wrong with real mail is in [Decisions](decisions.md#look-at-what-the-model-gets-not-only-at-what-it-says).

## Run them

In `src-tauri`, with llama.cpp from `scripts/fetch-llama.sh` and any GGUF model:

```sh
M="$HOME/Library/Application Support/com.noctado.desktop/models/qwen3.5-4b-q4_k_m.gguf"
L=binaries/llama/llama-server
cargo run --example eval       -- $L "$M" ../eval/chats-4.jsonl        # tasks
cargo run --example duplicates -- $L "$M" ../eval/duplicates-6.json    # same task
cargo run --example replies    -- $L "$M" ../eval/settle-4.jsonl       # done; outgoing-3.jsonl for promises
```

The tools print every wrong answer with the model's reasoning.

**With your own mail:** `cargo run --example export -- "$HOME/Library/Application Support/com.noctado.desktop/noctado.db" ../eval/real.jsonl` turns what you accepted and dismissed into cases for `eval`. That file contains real messages. Git ignores it; keep it that way.
