# Aloud

Talk with an agent that sees your screen and acts on it. A small pill stays
over your other windows: it listens, presses, types and draws for you, and
answers out loud. *Aloud is a working name, and this is an early version.*

- **Any agent.** It speaks the [Agent Client Protocol](https://agentclientprotocol.com):
  made with Claude first, with Codex, Gemini CLI and OpenCode in the same
  settings, not much tried yet. Each uses the account you sign in to it with.
- **On your screen.** It works in your own windows, and circles, points at or
  writes what it wants to show you. Your hands come first: it waits while you
  use the mouse or the keyboard, and Escape pressed twice stops it.
- **It asks when it matters.** It does what you ask, and asks before it pays,
  deletes for good, or sends something you didn't ask it to send.
- **Your voice for it.** Voices that run on your computer, in English and
  French, or any voice of your ElevenLabs account.
- **Your voice stays here.** Speech is understood on your computer. Your words
  go to your agent, with pictures of your screen while it works on it, and the
  answers go to ElevenLabs only if you choose it.

| System | State |
| --- | --- |
| Windows 10 and 11 | works |
| macOS (Apple silicon) | written for, never tried: it can talk, but not see the screen or act on it yet |
| Linux | may build, not looked after yet |

## Build and run it

You need:

- [Rust](https://rustup.rs): the version named in `rust-toolchain.toml` is
  installed by itself.
- On Windows, the C++ build tools of Visual Studio ("Desktop development with
  C++").
- [Node.js](https://nodejs.org) 22 or later, which Claude's side runs on, and
  an account with the agent you choose.
- A microphone, and better with headphones.

```sh
git clone https://github.com/ColinEspinas/aloud
cd aloud
cargo run --release -p aloud
```

The first build takes several minutes. On its first start, the pill offers to
install the agent, to sign in to it, and to download the speech models (about
600 MB). Then talk to it: "open Notepad and write hello", "where do I turn on dark
mode?". Click the pill to write instead, or press Ctrl+Shift+Space to mute it.

It really clicks and types on your computer: seeing and acting can be turned off
in the settings. `cargo run --release -p aloud -- --profile <folder>` runs a
second copy that keeps its settings, models, agents and log in that folder,
apart from yours.

| To | Run |
| --- | --- |
| test everything | `cargo test --workspace` |
| start it with neither microphone nor speakers | add `--silent` after `--profile <folder>` |
| see more in the log | set `ALOUD_LOG=info` |
| package it for Windows, into `dist/Aloud` | `scripts/package-windows.ps1` |
| package it for macOS, into `dist/Aloud-macos-*.dmg` | `sh scripts/package-macos.sh` |

Settings, models, agents and `log.txt` are in `%LOCALAPPDATA%\Aloud` on Windows
and `~/Library/Application Support/Aloud` on macOS. The ElevenLabs key is kept
by the system's own keychain.

## How it is made

It is written in Rust with [GPUI](https://www.gpui.rs) and
[fndn](https://github.com/ColinEspinas/fndn-ui).

| Crate | What it does |
| --- | --- |
| `speech` | the microphone and speakers, echo removal, recognition, turns, voices |
| `screen` | what the agent sees of the screen, does and draws on it, and what it must ask first |
| `agents` | installs and signs in to agents, and talks to them |
| `conversation` | the rules of the conversation (`talk.rs`, with no sound, network or clock of its own), and the engine that carries them out |
| `fndn` | the design system |
| `app` | the pill, what is drawn over the screen, and the settings |

The examples of `speech` and `conversation` check what tests can't, with real
models: each says at its top what it does and how to run it.

## License

GPL-3.0 or later. See `NOTICE` for the work of others it includes, and the
terms of the speech models it downloads.
