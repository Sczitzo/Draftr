<div align="center">

<img src="assets/keywick-icon.png" alt="Keywick app icon: smoked translucent keycap with a molten tangerine microphone flame" width="76" />

# Keywick

**The free, open-source, 100% local Wispr Flow alternative for Windows 10 & 11.**

*Hold one key to talk instead of typing — no cloud servers, no account, and no monthly fee.*  
*(Formerly **Listen** / `listen-rs` · Last updated: **v1.3.0** — November 2026)*

[![Release v1.3.0](https://img.shields.io/github/v/release/Sczitzo/listen-rs?color=FF8C1A&label=Release)](https://github.com/Sczitzo/listen-rs/releases/latest)
[![Platform: Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2D3748.svg)](#quick-start-60-seconds)
[![License: MIT](https://img.shields.io/badge/License-MIT-48BB78.svg)](LICENSE)
[![Speech: 100% Offline](https://img.shields.io/badge/Speech-100%25%20Local-5B8CFF.svg)](#privacy-at-a-glance)

[Quick Start](#quick-start-60-seconds) · [How It Works](#how-it-works-eli5) · [Features](#what-you-can-do) · [Comparison](#keywick-vs-wispr-flow--cloud-apps) · [FAQ](#frequently-asked-questions) · [Build from Source](#build-from-source)

<br />

<img src="docs/images/hero-dictate.png" alt="Keywick v1.3.0 Dictate window showing the Keywick keycap badge, push-to-talk puck, live voice monitor, audio file drop zone, custom vocabulary, and recent dictations" width="100%" />

</div>

---

## What is Keywick?

**Keywick** is a fast, 100% local voice dictation, audio transcription, Command Mode, Prompt Lab, and meeting notetaker app for Windows 10 & 11. Built from scratch in pure Rust, it starts in ~98 ms, runs `Parakeet 0.6B` / `Whisper` speech recognition right on your PC, and never charges a subscription or sends your voice to third-party servers.

- **One key anywhere on Windows:** Dictate into emails, Slack, Discord, browsers, Word, VS Code, or terminals.
- **Zero Electron or Python bloat:** Runs natively with **0 external runtimes** (`65.2 MB` app binary without speech weights).
- **Drop-in Wispr Flow alternative:** Includes app-aware tone, voice snippets, filler cleanup, Command Mode, audio file import, and bot-free meeting notes.

---

## How It Works (ELI5)

1. **Press & hold `Right Ctrl`** (or tap once for hands-free mode, or bind any key / Xbox controller button).
2. **Talk naturally** — pause, whisper softly at night, or fix yourself mid-sentence (*"Tuesday, actually make that Wednesday"*).
3. **Let go** — Keywick strips `"um"`/`"uh"` fillers, formats lists, and pastes straight into your active app **without losing what was on your clipboard**.
4. **Stay private** — microphone audio, transcripts, meeting recordings, and history stay on your hard drive.

---

## Quick Start (60 Seconds)

1. Download **`Keywick-v1.3.0-windows-x64.zip`** from **[Releases](https://github.com/Sczitzo/listen-rs/releases/latest)**.
2. Unzip it anywhere (for example `C:\Tools\Keywick`).
3. Double-click **`Keywick.exe`**.
4. Hold **`Right Ctrl`** anywhere in Windows, speak, and release.

**Upgrading from Listen `v1.2.9`?**
- Open **Settings → System → Check for updates** for a one-click Ed25519-signed in-place upgrade — all history, vocabulary, snippets, meeting notes, and Prompt Lab drafts stay intact.
- **Requirements:** 64-bit Windows 10 (1903+) or Windows 11. Nothing extra to install (optional local [Ollama](https://ollama.com/) adds LLM rewrite/Command Mode offline).

---

## What You Can Do

### Everyday Voice Typing & Media Comfort
- **Safe clipboard paste in every app:** Pastes once into your original focused window and restores your previous clipboard automatically; failed pastes keep your text ready cleanly.
- **Auto-pause music & videos (`v1.3.0`):** Optionally pauses Spotify, YouTube, or Windows media playback while you talk and resumes when you finish.
- **Change your mind mid-sentence:**
  - *"Let's meet at 4, actually make that 3 PM"* → **`Let's meet at 3 PM`**
  - *"Send it Tuesday, no wait Wednesday"* → **`Send it Wednesday`**
- **Voice Snippets & spoken lists:** Say `"my email"` to expand saved templates, or *"Make a shopping list: apples, pears, and milk"* for clean bullets.
- **Quiet / Whisper mode:** Boosts soft speech so you can dictate quietly late at night or in shared rooms.

### Audio Files, Meetings, Command Mode & Prompt Lab
- **Local audio file transcription (`v1.3.0`):** Drop in `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files to transcribe offline, copy, send to Prompt Lab, or save as a meeting note.
- **Multi-speaker Meeting Archive (`v1.3.0`):** Records **your mic + Windows loopback audio** locally (zero meeting bots) into color-coded speaker dialogues (`System`, `Speaker 1–4`), crash-safe recovery, summaries, and action items.
- **Command Mode:** Highlight text in any window, hold your Command Mode hotkey, and say *"make this shorter"* or *"turn into bullet points"*.
- **Prompt Lab:** Turn rough spoken ideas into structured prompts with right-drag highlight-to-annotate, side-by-side diffs, and instant `Ctrl+Enter` paste back into coding agents.
- **12 WCAG AA Themes & 3 Layouts:** Dark, Light (`Paper`), and High-Contrast themes across **Desk**, **Sidebar**, and **Compact (`480×760`)** views.

---

## Inside Keywick

<table>
  <tr>
    <td width="50%">
      <strong>Prompt Lab</strong> — Write, right-drag highlight to annotate, and refine prompts.<br /><br />
      <img src="docs/images/tour-lab.png" alt="Keywick Prompt Lab dual-deck studio for turning rough voice notes into structured prompts" width="100%" />
    </td>
    <td width="50%">
      <strong>Meeting archive</strong> — Bot-free mic + system audio transcripts &amp; action items.<br /><br />
      <img src="docs/images/tour-meetings.png" alt="Keywick Meeting archive showing local mic and system audio capture with summaries and action items" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>History &amp; Stats</strong> — Searchable log, per-app tone override, and KPI trend charts.<br /><br />
      <img src="docs/images/tour-history.png" alt="Keywick History dashboard showing centered metrics, mini trend charts, and searchable dictations" width="100%" />
    </td>
    <td width="50%">
      <strong>Power Workbench Settings</strong> — Instant search, 12 WCAG AA themes, and 3 layouts.<br /><br />
      <img src="docs/images/tour-settings.png" alt="Keywick Settings workbench showing 12 WCAG AA color themes and layout switcher" width="100%" />
    </td>
  </tr>
</table>

<details>
<summary><strong>See Paper light theme &amp; Compact (`480×760`) dock mode</strong></summary>
<br />
<table>
  <tr>
    <td width="60%">
      <strong>Paper Light Theme</strong><br /><br />
      <img src="docs/images/tour-paper.png" alt="Keywick Dictate screen in the Paper light theme" width="100%" />
    </td>
    <td width="40%">
      <strong>Compact Mode (<code>480×760</code>)</strong><br /><br />
      <img src="docs/images/tour-compact.png" alt="Keywick Compact 480x760 window with pinned bottom navigation dock" width="100%" />
    </td>
  </tr>
</table>
</details>

---

## Keywick vs. Wispr Flow & Cloud Apps

| Feature | Keywick (`v1.3.0`) | Wispr Flow / Cloud Dictation Apps | Python / Electron Local Wrappers |
|---|---|---|---|
| **Price & account** | **$0 · Free MIT open source** (no login) | $12–$15/month subscription + account | Free, heavier setup |
| **Offline speech-to-text** | **100% local (`Parakeet 0.6B` / `Whisper`)** | Cloud upload required | Local (often requires Python/Node) |
| **Cold startup time** | **98.0 ms** *(measured release binary)* | Network + Electron startup | 672.7 ms+ *(Python predecessor)* |
| **Runtime overhead** | **0 external runtimes** *(65.2 MB app)* | Chromium/Electron bundle | Python + packages / WebView2 |
| **Clipboard safety** | **Auto-restores prior clipboard + recovery** | Varies by app | Often overwrites clipboard |
| **Audio file import** | **Built-in (`.mp3`, `.wav`, `.m4a`, `.flac`, `.aac`)** | Limited / paid tiers | Separate CLI tool |
| **Bot-free meeting notes** | **Local mic + system audio + multi-speaker** | Not included / cloud bot | Usually separate app |
| **Automated verification** | **273 Rust tests + 13 mechanics checks** | Closed source | Varies |

---

## Privacy at a Glance

| Data | Where it runs & lives | Sent to the cloud? |
|---|---|---|
| **Voice dictation** (`Parakeet 0.6B` / `Whisper`) | On your PC (CPU or Vulkan GPU) | **Never** |
| **Meeting recordings & transcripts** | On your PC (`WASAPI loopback + mic`) | **Never** |
| **Audio file transcription** | On your PC (Windows Media Foundation + local STT) | **Never** |
| **History, snippets & custom vocabulary** | Local JSONL files in `%APPDATA%\ListenRs` | **Never** |
| **AI rewrite & Prompt Lab** | Local **Ollama** by default | **Only if you add & enable your own API key** (Claude, OpenAI, Gemini) |

---

## Frequently Asked Questions

<details>
<summary><strong>Is Keywick a free offline alternative to Wispr Flow on Windows?</strong></summary>

Yes. Keywick gives Windows 10 and Windows 11 users push-to-talk dictation, filler removal, custom vocabulary, snippets, App-Aware Tone, and Command Mode without subscriptions or accounts. Speech recognition runs 100% offline on your CPU or GPU via bundled `Parakeet 0.6B` or `Whisper` weights.

</details>

<details>
<summary><strong>Does Keywick work without an internet connection?</strong></summary>

Yes. Voice dictation, audio file transcription, multi-speaker meeting recording, filler cleanup, snippets, and clipboard auto-restore work completely offline out of the box. Pairing Keywick with local [Ollama](https://ollama.com/) also keeps AI text rewriting, Command Mode, meeting summaries, and Prompt Lab 100% offline.

</details>

<details>
<summary><strong>Can Keywick transcribe MP3/WAV files and Zoom, Teams, or Discord meetings?</strong></summary>

Yes. Drag and drop `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files onto the Dictate screen to transcribe them locally, or open the **Meetings** tab to capture your microphone and PC audio together without inviting any bot into your call.

</details>

<details>
<summary><strong>Will updating from Listen v1.2.9 keep my history, vocabulary, and settings?</strong></summary>

Yes. Keywick `v1.3.0` is published directly to the Listen update feed with Ed25519 signature verification and keeps reading your existing `%APPDATA%\ListenRs` folder, so every transcript, snippet, meeting note, vocabulary word, and Prompt Lab draft stays right where you left it.

</details>

<details>
<summary><strong>How does Keywick protect my clipboard and media playback?</strong></summary>

Keywick snapshots your Windows clipboard before pasting, waits for the target window to read the dictation via delayed rendering, and restores your original item automatically right after—falling back to manual recovery if anything blocks restoration. You can also enable automatic Windows media pause/resume in Settings so music or videos pause cleanly while you speak.

</details>

---

## Keyboard Shortcuts

| Shortcut | What it does |
|---|---|
| `Right Ctrl` *(hold or tap)* | Start or finish voice dictation *(customizable + Xbox controller support)* |
| `Esc` | Cancel recording or close an open popover |
| Custom Command Mode hotkey | Voice-edit highlighted text in any app |
| `Ctrl+1` … `Ctrl+5` | Switch tabs (*Dictate, Prompt Lab, Meetings, History, Settings*) |
| `Ctrl+K` | Open quick Command Palette |
| `Ctrl+F` | Search History or Meetings |
| `Ctrl+Enter` | Paste active Prompt Lab draft into your previous app |

---

## Build from Source

<details>
<summary><strong>Developer instructions (Rust + Windows SDK)</strong></summary>

1. Install **[Rust stable (MSVC)](https://rustup.rs/)** and the **Windows 10/11 SDK** (`rc.exe`).
2. Clone, test, and build:

```powershell
git clone https://github.com/Sczitzo/listen-rs.git
cd listen-rs

# Run all Rust unit tests (271 app + 2 signer tests)
cargo test --locked

# Build optimized release binary (target\release\listen-rs.exe)
cargo build --release --locked
```

3. Optional packaging & checks:

```powershell
# Assemble portable dist\Listen\ bundle + signed update manifest
.\package.bat

# Verify mechanics parity and headless UI check
python tools/check_mechanics.py
.\target\release\listen-rs.exe --ui-check .\temp-ui-check
```

</details>

---

## License & Credits

- **License:** [MIT License](LICENSE) © 2026 [Sczitzo](https://github.com/Sczitzo/listen-rs)
- **More details:** See [NOTICE.md](NOTICE.md) for third-party speech runtime/model licenses, and [MECHANICS.md](MECHANICS.md) for technical architecture & benchmark notes.
