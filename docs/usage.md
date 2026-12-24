# Using Noctado

Interface and messages can be German or English. Noctado starts in the language of the Mac; settings (`⌘,`) → Language changes it at once. Dictation follows that choice. To-dos keep the language of the message they come from.

## Keys

| Key | |
|---|---|
| `↵` | accept a suggestion, or mark as done |
| `X` | dismiss, or "not done yet" |
| `D` | date, time, repeat, early reminder |
| `M` / `W` | move to tomorrow / next Monday |
| `O` | open the original message |
| `N` / `S` | new to-do: type / speak |
| `Z` | undo |
| `Space` / `Esc` | show / hide the details |
| `↑` `↓` or `K` `J` | move through the list |
| `⌘F` | search, finished to-dos, everything read |
| `⌘,` | settings |

A click into the title changes it. What you change yourself, the model no longer touches.

## What ends up on the list

- **Requests** to you, from mail and chats.
- **Promises** you make: "I'll send it by Friday".
- **Waiting for:** what you asked others for. Without a deadline Noctado reminds you to follow up after three workdays.
- **Your own notes**, typed or spoken. The to-do is there at once, the model adds the date afterwards. Speech needs macOS 26, audio is not stored.

Everything found in messages is a suggestion until you accept it.

## Done

If a later message in the same conversation says that something is done, the to-do moves to "Erledigt" at the bottom with the sentence that says so. `↵` confirms, `X` keeps it open. Noctado never ticks anything off by itself.

## Repeats and reminders

Daily, on workdays, weekly, monthly, yearly. Finishing one creates the next, missed ones are skipped. Other rhythms, such as every two weeks, are not supported.

Reminders come for accepted to-dos, at their time or at the usual one from the settings (9:00). Noctado has to be running, the window may be closed. If none arrive: Settings → "Test senden", then System Settings → Notifications → Noctado.

## Duplicates

The same mail from two sources counts once. If a new to-do means the same task as one on the list, it is attached to that one. "Als eigenes To-do" separates them again. Two different dates are always two tasks.

## What was read

`⌘F` → "Gelesen" shows what Noctado made of every message. From there you can turn a missed one into a to-do. At the top it says how often the suggestions of the last 30 days were right.
