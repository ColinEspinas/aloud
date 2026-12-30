<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/readme/hero-dark.webp">
    <img alt="Aloud. Talk with an agent that sees your screen and acts on it." src="assets/readme/hero-light.webp" width="100%">
  </picture>
</h1>

<p align="center">
  <a href="https://github.com/ColinEspinas/aloud/actions/workflows/build.yml"><img alt="Build" src="https://github.com/ColinEspinas/aloud/actions/workflows/build.yml/badge.svg?branch=main"></a>
  <a href="#license"><img alt="License: GPL-3.0 or later" src="https://img.shields.io/badge/license-GPL--3.0-ff4f79"></a>
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#build-and-run-it">Build and run it</a> ·
  <a href="#on-a-mac">On a Mac</a> ·
  <a href="#how-it-is-made">How it is made</a>
</p>

A small pill stays over your other windows. It listens, presses, types and draws
for you, and answers out loud. *Aloud is a working name, and this is an early
version.*

<sub>In these pictures, the pill, the orb, the window, the pointer and the drawings
are Aloud's own. What is around them and in them is made up, and the waits are
shortened.</sub>

## Download

- **Windows 10 and 11**: [the installer](https://github.com/ColinEspinas/aloud/releases/latest/download/Aloud-windows-x64-setup.exe),
  for you alone, with no administrator rights.
- **macOS 14.2 or later (Apple silicon)**: [the disk image](https://github.com/ColinEspinas/aloud/releases/latest/download/Aloud-macos-arm64.dmg).
  Drag Aloud to the Applications folder.

You need [Node.js](https://nodejs.org) 22 or later, and an account with the agent
you choose. Aloud isn't signed by a known developer yet, so Windows and macOS warn
you the first time: [the release's page](https://github.com/ColinEspinas/aloud/releases/latest)
says how to open it. It then updates itself.

## What it does

### It shows you

Ask where something is. It circles it, points at it, or writes beside it, right
on your screen. Where a program says little of what is in it, the words are read
in the picture, on your computer.

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/see-light.webp">
  <img alt="Asked “Where do I turn on dark mode?”, Aloud circles the setting. Asked to turn it on, it presses it, and the desktop turns dark." src="assets/readme/shows.webp" width="100%">
</picture>

### It does it for you

It presses, types and scrolls in your own windows. Your hands come first: it
waits while you use the mouse or the keyboard, and Escape pressed twice stops
it. Speaking while it works doesn't stop it, unless what you say does.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/act-dark.webp">
  <img alt="Aloud's pointer, labelled “Writing to Lina”, types a message in a chat window." src="assets/readme/act-light.webp" width="100%">
</picture>

### It works behind you

"Fill that form in while I finish my mail": it does it in the other window, and
leaves you your mouse, your keyboard and the window you are in. "Tell me when the
export is over", and it keeps an eye on it. What is under way is behind the ball,
where you look at it or stop it.

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="assets/readme/behind-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/behind-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/behind-moves-dark.webp">
  <img alt="A mail is being written. Told “Fill that form in while I finish my mail”, Aloud fills the form in the window behind, then tells that it is filled in." src="assets/readme/behind-moves-light.webp" width="100%">
</picture>

### It takes notes

"Take notes", in a call, a lecture or a video: what you and the others say is
written down on your computer, and the sound isn't kept. When it is over, you have
what was decided and what is to be done.

In a room too: "Take notes, I'm with Lina and Tom". It tells the voices apart,
puts a name on those it knows, and finds other names in what is said: "Was that
Lina and Tom?" Nobody's voice is learnt without your yes. Call it by its name to
ask it something: it answers in writing. With four people around a table,
it is right about who said what more than eight times in ten, and less when
someone is far from the microphone.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/notes-dark.webp">
  <img alt="The notes of a meeting in Aloud's window: a summary, what was decided, what is to be done and by whom, and what the user wrote." src="assets/readme/notes-light.webp" width="100%">
</picture>

### It asks when it matters

It does what you ask, and asks before it pays, deletes for good, or sends
something you didn't ask it to send. Answer aloud, or press.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/ask-dark.webp">
  <img alt="Six drafts are selected in a mail window. Aloud asks: “Delete these six drafts for good?”" src="assets/readme/ask-light.webp" width="100%">
</picture>

### It can answer in writing

In large words on the screen, and in notes beside what it speaks of.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/write-dark.webp">
  <img alt="Beside a calendar, Aloud writes “Three things tomorrow, then your afternoon is free from 1:30”, with notes next to two of the events." src="assets/readme/write-light.webp" width="100%">
</picture>

### It has the voice you choose

Voices that run on your computer, in English and French, more natural ones if it
has a graphics card with 6 GB of memory (Windows) or an Apple chip and 16 GB of
memory (Mac), or any voice of your ElevenLabs account.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/voices-dark.webp">
  <img alt="The list of voices in Aloud's settings, each with a button to hear it." src="assets/readme/voices-light.webp" width="100%">
</picture>

### And the face you choose

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/orbs-dark.webp">
  <img alt="The four orbs: Drop, Veil, Mochi and Nebula." src="assets/readme/orbs-light.webp" width="100%">
</picture>

### It can know your voice

Read it three sentences while it downloads, or just talk to it: it then leaves
alone what others say around you. When it isn't sure, it counts it as yours, and
the key you hold works for anyone. "That was me", "that wasn't me", "forget my
voice" are enough to put it right.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/yours-dark.webp">
  <img alt="While it downloads, Aloud shows the first of three sentences to read aloud: “On Sunday we walked along the river, and the children counted eleven boats.”" src="assets/readme/yours-light.webp" width="100%">
</picture>

### It knows when you talk to someone else

To a friend beside you, on the phone, in a call or to yourself: it answers nothing,
does nothing, and leaves it out of the conversation. It goes by what is said, and
can be wrong. What you type, and what you say with the key held, is always for it.
If you would rather call it each time, have it listen "When I say “Aloud”", in the
settings: it then answers to its name only.

<picture>
  <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="assets/readme/aside-dark.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="assets/readme/aside-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/aside-moves-dark.webp">
  <img alt="“Shall we eat at one?”, said to Tom: Aloud answers nothing. “Aloud, when is my next meeting?”: it answers “At half past two, with Lina.”" src="assets/readme/aside-moves-light.webp" width="100%">
</picture>

### A friend can talk to it too

When someone else calls it by its name, it asks you whether to listen to them.
"Listen to Lina too" works as well, and "stop listening to Lina" ends it. They
are answered as you are, but what is yours stays so: before it looks at your
calendar, your files or your screen for them, it asks you. With Claude, nothing
is opened for them until you say yes; other agents are only told to ask.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/friend-dark.webp">
  <img alt="Over a window of photos, Aloud asks: “Someone else is calling me. ‘Can you send me the third one?’ Shall I listen to them too?”, with No and Yes." src="assets/readme/friend-light.webp" width="100%">
</picture>

### Nothing to learn by heart

You talk: that is all there is to it. "Speak slower", "remember that I use
Firefox", "don't look at this", "go on with yesterday's". One key, if you want
one: hold it to talk, press it once for quiet. In a call, it goes quiet by itself.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/words-dark.webp">
  <img alt="Four things said, and what Aloud answers, each with a way to undo it. “Speak slower”: “Speed: slower”. “Remember that I use Firefox”: “I'll remember”. “Don't look at this”: “I don't look at My bank any more”. “Go on with yesterday's”: “The invoices of May”." src="assets/readme/words-light.webp" width="100%">
</picture>

### Any agent

It speaks the [Agent Client Protocol](https://agentclientprotocol.com): made with
Claude first, with Codex, Gemini CLI and OpenCode in the same settings, not much
tried yet. Each uses the account you sign in to it with.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/agent-dark.webp">
  <img alt="The choice of an agent in Aloud's settings: Claude, Gemini CLI, opencode and Codex." src="assets/readme/agent-light.webp" width="100%">
</picture>

### Your voice stays here

Speech is understood on your computer. Your words go to your agent, with pictures
of your screen while it works on it, and the answers go to ElevenLabs only if you
choose it. Your conversations, notes and what it remembers are text files on your
computer, that you can read and delete. While it takes notes, what the others say
goes to your agent too, as text.

If you let it learn your voice, it keeps a print of it: a few hundred numbers, in
a file that only your computer can read, sent nowhere. The sound isn't kept. It
isn't a lock: a recording, or a voice close to yours, can pass, so what it asks
before acting never relies on it. The same is kept of someone you let in, and
forgotten within the day if they have no name.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/stays-dark.webp">
  <img alt="On your computer: what you say, turned into words; the print of your voice; conversations and notes; what it remembers. To the agent you chose: words as text, and pictures of your screen while it works on it. To ElevenLabs, only if you choose it: its answers." src="assets/readme/stays-light.webp" width="100%">
</picture>

## Where it works

| System | State |
| --- | --- |
| Windows 10 and 11 | works |
| macOS 14.2 and later (Apple silicon) | sees and acts in the trials made on GitHub's Macs; not yet used by hand |
| Linux | may build, not looked after yet |

## Build and run it

You need:

- [Rust](https://rustup.rs): the version named in `rust-toolchain.toml` is
  installed by itself.
- On Windows, the C++ build tools of Visual Studio ("Desktop development with
  C++").
- [Node.js](https://nodejs.org) 22 or later, which Claude's side runs on, and
  an account with the agent you choose.
- On a Mac, Xcode with its Metal compiler: `xcodebuild -downloadComponent MetalToolchain`.
- A microphone, and better with headphones.

```sh
git clone https://github.com/ColinEspinas/aloud
cd aloud
cargo run --release -p aloud
```

The first build takes several minutes. On its first start, the pill offers to
install the agent, to sign in to it, and to download the speech models (about
600 MB). Then talk to it: "open Notepad and write hello", "where do I turn on dark
mode?". Click the pill to write instead. Hold the right Ctrl key (the right Option
key on a Mac) to talk when it isn't listening, and press it once for quiet. Drag
the ball to any edge of a screen. The rest is behind its icon, by the clock on
Windows, among the hidden ones until you take it out, and in the menu bar on a
Mac: it opens the window with your conversations, notes and settings, and quits.

It really clicks and types on your computer: seeing and acting can be turned off
in the settings. `cargo run --release -p aloud -- --profile <folder>` runs a
second copy that keeps its settings, models, agents and log in that folder,
apart from yours.

### On a Mac

On its first start, it only asks for the microphone, to hear you: without it,
you write instead. The rest is asked for the first time something you want takes
it: accessibility, to read the window in front, press and type; screen
recording, to see the screen; the sound of the other apps, so that a video in
your speakers isn't taken for you. Once screen recording is on, macOS offers to
quit and reopen Aloud: accept, and it goes on with what you asked. A no holds
for the conversation, and it does without.

If you build it yourself, make it an application rather than starting it from a
terminal, which macOS would ask you to allow in its place:

```sh
sh scripts/local-identity.sh   # once: macOS then keeps what you allow from one build to the next
sh scripts/build-natural-macos.sh   # once, with CMake: what makes the more natural voices
cargo build --release && sh scripts/package-macos.sh
open dist/Aloud.app
```

The one made on GitHub isn't signed with an Apple Developer ID yet. The first
time, macOS refuses to open it: allow it in System Settings › Privacy &
Security › Open Anyway.

| To | Run |
| --- | --- |
| test everything | `cargo test --workspace` |
| start it with neither microphone nor speakers | add `--silent` after `--profile <folder>` |
| see more in the log, with what is said and done | set `ALOUD_LOG=debug` |
| build what makes the voices of a graphics card, for the package | `scripts\build-natural.cmd`, with the Vulkan SDK (`scripts/vulkan-windows.ps1` brings it), `sh scripts/build-natural-macos.sh` on a Mac |
| package it for Windows, into `dist/Aloud` | `scripts/package-windows.ps1` |
| make an installer of that | `cargo install cargo-packager --locked`, then `scripts/installer-windows.ps1` |
| draw its icons | `cargo run --release -p companion --example icons -- assets` |
| package it for macOS, into `dist/Aloud-macos-*.dmg` | `sh scripts/package-macos.sh` |

Settings, models, agents and `log.txt` are in `%LOCALAPPDATA%\Aloud` on Windows
and `~/Library/Application Support/Aloud` on macOS. The ElevenLabs key, and the
one that the print of your voice is written with, are kept by the system's own
keychain.

The versions made on GitHub update themselves: new ones are fetched from there,
checked, and installed when nothing is going on. The settings turn that off.
[Releasing](docs/releasing.md) says how.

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
| `companion` | the ball that lives in the pill: how it moves, and its picture |
| `updater` | what puts a new version in the place of the one there is |
| `app` | the pill, what is drawn over the screen, and the window |

The examples of `speech` and `conversation` check what tests can't, with real
models: each says at its top what it does and how to run it.

## License

GPL-3.0 or later. See `NOTICE` for the work of others it includes, and the
terms of the speech models it downloads.
