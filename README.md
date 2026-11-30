<div align="center">

# Listen (`listen-rs`)

**Talk to your Windows PC instead of typing — fast, free, and 100% private.**

[![Release v1.2.9](https://img.shields.io/github/v/release/Sczitzo/listen-rs?color=E8C38E&label=Release)](https://github.com/Sczitzo/listen-rs/releases/latest)
[![Platform: Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2D3748.svg)](#quick-start-60-seconds)
[![License: MIT](https://img.shields.io/badge/License-MIT-48BB78.svg)](LICENSE)
[![Speech: 100% Local](https://img.shields.io/badge/Speech-100%25%20Offline-5B8CFF.svg)](#privacy-at-a-glance)

[Quick Start](#quick-start-60-seconds) · [How It Works](#how-it-works-eli5) · [Features](#what-you-can-do) · [App Tour](#inside-listen) · [Privacy](#privacy-at-a-glance) · [Shortcuts](#keyboard-shortcuts)

<br />

<img src="docs/images/hero-dictate.png" alt="Listen v1.2.9 Dictate screen showing tactile record puck, live voice test monitor, custom vocabulary, and recent dictations" width="100%" />

</div>

---

## What is Listen?

- **Hold one key, speak normally, let go** — your words type straight into whatever app you are using.
- **No cloud servers or monthly fee** — speech recognition (Parakeet / Whisper) runs right on your PC.
- **Built from scratch in native Rust** — starts in ~98 ms with zero browser engines, Python installs, or WebView bloat.

---

## How It Works (ELI5)

1. **Press & hold `Right Ctrl`** (or tap once for hands-free mode, or bind any key / Xbox controller button).
2. **Talk naturally** — pause, whisper late at night, or even correct yourself mid-sentence.
3. **Let go** — Listen cleans up "um"s and fixes punctuation on your PC, then pastes into your active window without losing what you copied earlier.
4. **Stay private** — your microphone audio, transcripts, and history stay on your hard drive.

---

## Quick Start (60 Seconds)

1. Download **`Listen-v1.2.9-windows-x64.zip`** from **[Releases](https://github.com/Sczitzo/listen-rs/releases/latest)**.
2. Unzip it anywhere (for example `C:\Tools\Listen`).
3. Double-click **`Listen.exe`**.
4. Hold **`Right Ctrl`** anywhere in Windows, speak, and release.

**Good to know:**
- **Requirements:** Windows 10 (1903+) or Windows 11 (64-bit). Nothing extra to install.
- **Optional AI cleanup:** Works offline out of the box; install [Ollama](https://ollama.com/) locally if you also want LLM rewrite/Command Mode features.
- **Built-in updates:** Open **Settings → System → Check for updates** for Ed25519-signed one-click updates.

---

## What You Can Do

### Everyday Voice Typing
- **Works in any app:** Emails, Discord, Slack, Word, browsers, terminals, or VS Code — automatically restores your previous clipboard after pasting.
- **Speak & change your mind mid-sentence:**
  - *"Let's meet at 4, actually make that 3 PM"* → **`Let's meet at 3 PM`**
  - *"Send it Tuesday, no wait Wednesday"* → **`Send it Wednesday`**
- **Voice Snippets:** Say `"my email"` or `"my sig"` to insert full addresses, links, or multi-line templates safely.
- **Spoken lists:** Say *"Make a shopping list: apples, pears, and milk"* to format clean bullets or numbered steps.
- **Quiet / Whisper Mode:** Boosts soft speech so you can dictate quietly late at night or in shared rooms.

### Smart Editing, Meetings & Prompt Lab
- **Command Mode:** Highlight text in any app, press your Command Mode hotkey, and say *"make this shorter"* or *"turn into bullets"*.
- **App-Aware Tone:** Automatically writes casually in chat apps, cleanly in email/docs, and accurately in code editors.
- **Local Meeting Notes (`Meetings` tab):** Records **your mic + PC audio** together locally (zero meeting bots) into summaries, action items, and searchable transcripts.
- **Prompt Lab (`Prompt Lab` tab):** Turns rough spoken thoughts into clear, structured prompts for AI assistants or coding agents.
- **12 WCAG AA Themes & 3 Layouts:** Pick from dark, light, and high-contrast palettes across **Writer's desk**, **Sidebar**, or **Compact (`480×760`)** modes.

---

## Inside Listen

<table>
  <tr>
    <td width="50%">
      <strong>Prompt Lab</strong> — Write, highlight-to-annotate, and refine prompts.<br /><br />
      <img src="docs/images/tour-lab.png" alt="Prompt Lab dual-deck studio" width="100%" />
    </td>
    <td width="50%">
      <strong>Meeting archive</strong> — Local mic + system audio summaries &amp; tasks.<br /><br />
      <img src="docs/images/tour-meetings.png" alt="Meeting archive capture and summary" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>History &amp; Stats</strong> — Searchable log with per-metric trend charts.<br /><br />
      <img src="docs/images/tour-history.png" alt="History dashboard with centered KPIs and mini histograms" width="100%" />
    </td>
    <td width="50%">
      <strong>Power Workbench Settings</strong> — Filterable tabs, 12 themes, 3 layouts.<br /><br />
      <img src="docs/images/tour-settings.png" alt="Settings appearance themes and layouts" width="100%" />
    </td>
  </tr>
</table>

<details>
<summary><strong>See Paper light theme &amp; Compact mini mode</strong></summary>
<br />
<table>
  <tr>
    <td width="60%">
      <strong>Paper Theme</strong><br /><br />
      <img src="docs/images/tour-paper.png" alt="Paper light theme" width="100%" />
    </td>
    <td width="40%">
      <strong>Compact Mode (<code>480×760</code>)</strong><br /><br />
      <img src="docs/images/tour-compact.png" alt="Compact mode with pinned bottom dock" width="100%" />
    </td>
  </tr>
</table>
</details>

---

## Privacy at a Glance

| What | Where it runs | Sent to the cloud? |
|---|---|---|
| **Voice dictation** (`Parakeet 0.6B` / `Whisper`) | On your PC (CPU or Vulkan GPU) | **Never** |
| **Meeting audio** (`WASAPI loopback + mic`) | On your PC | **Never** |
| **History, snippets & vocabulary** | Local files in `%APPDATA%\ListenRs` | **Never** |
| **AI formatting & Prompt Lab** | Local **Ollama** by default | **Only if you add & enable your own API key** (Claude, OpenAI, Gemini) |

---

## Why Native Rust?

| Metric | Listen (`listen-rs`) | Python/JS Predecessor | Cloud Dictation Apps |
|---|---|---|---|
| **Cold startup** | **98.0 ms** *(6.9× faster)* | 672.7 ms | Network round-trip |
| **App size** *(excl. speech weights)* | **65.2 MB** | 1,950.5 MB | Electron / cloud client |
| **Extra runtimes needed** | **0** *(pure Rust GPU UI)* | Python + 14 packages | Account + cloud sync |
| **Offline speech** | **Yes** | Yes | No |
| **Price** | **Free (MIT open source)** | Free (MIT open source) | Monthly subscription |
| **Automated verification** | **238 Rust unit tests + 13 mechanics checks** | — | Closed |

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

# Run all Rust unit tests (236 app + 2 signer tests)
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
