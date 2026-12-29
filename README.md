# TinyNotes

A clean, native desktop Note App built in 100% Rust with **[Iced](https://iced.rs)** and **[TinyASR](https://github.com/dkaraush/tinyasr)** for fast, private, on-device speech-to-text dictation.

## Features

- **Simple Mic Button Dictation** — Click **Dictate** (or press `Ctrl+M` / `Ctrl+Space`) to speak directly into your active note. Watch words stream live as you talk, then automatically punctuate, capitalize, and format into paragraphs (`tinypar`) when committed.
- **100% Local & Private** — Runs quantized INT4 Zipformer models + Silero VAD locally on your CPU with multi-threaded SIMD. Audio never leaves your machine.
- **Auto Model Download & Caching** — On first run, automatically downloads the lightweight TinyASR language pack (~32 MiB) + Silero VAD (~1.9 MiB) + `tinypar` (~0.7 MiB) from Hugging Face (`TelegramMessenger/TinyASR`) and caches them locally.
- **Multilingual** — Switch between English, Spanish, Italian, Portuguese, French, German, Russian, Ukrainian, Japanese, Korean, Chinese, Dutch, Swedish, Polish, Turkish, Arabic, and Hindi directly in the toolbar.
- **Clean Note App Experience** — Sidebar note list, instant search, live word & character counts, light/dark themes, clipboard copy, and automatic local persistence.

## Running

```bash
cargo run --release
```

*(Debug builds also run TinyASR with `opt-level = 3`, so `cargo run` is smooth too.)*

## Shortcuts

- `Ctrl+M` or `Ctrl+Space` — Start / stop voice dictation
- `Ctrl+N` — Create a new note

## Data Locations

- **Notes:** `~/.local/share/tinynotes/notes.json` (Linux) / platform local data dir
- **Cached Models:** `~/.local/share/tinynotes/models/`

## Screenshots
![](image.png)

#### Dark mode
![](image_1.png)
