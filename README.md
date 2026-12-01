<div align="center">

<img src="assets/draftr-icon.png" alt="Draftr app icon: rounded cobalt-blue blueprint tile with waveform bars and D-arc monogram" width="76" />

# Draftr

**The free, open-source, 100% local voice dictation, Screen Assistant, Prompt Lab, and meeting notetaker for Windows 10 & 11.**

*Hold one key to talk instead of typing — no cloud servers, no account, and no monthly fee.*  
*(Version **v1.4.0** — November 2026)*

[![Release v1.4.0](https://img.shields.io/github/v/release/Sczitzo/draftr?color=52A5FF&label=Release)](https://github.com/Sczitzo/draftr/releases/latest)
[![Platform: Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-1D4ED8.svg)](#quick-start-60-seconds)
[![License: MIT](https://img.shields.io/badge/License-MIT-48BB78.svg)](LICENSE)
[![Speech: 100% Offline](https://img.shields.io/badge/Speech-100%25%20Local-52A5FF.svg)](#privacy-at-a-glance)

[Quick Start](#quick-start-60-seconds) · [How It Works](#how-it-works) · [Features](#what-you-can-do) · [Comparison](#draftr-vs-cloud-dictation-apps) · [FAQ](#frequently-asked-questions) · [Build from Source](#build-from-source)

<br />

<img src="docs/images/hero-dictate.png" alt="Draftr v1.4.0 Dictate window in the Classic blueprint theme showing the Draftr emblem, push-to-talk puck, Ask screen button, live voice monitor, audio file drop zone, custom vocabulary, and recent dictations" width="100%" />

</div>

---

## What is Draftr?

**Draftr** is a fast, 100% local voice dictation, audio transcription, Screen Assistant, Command Mode, Prompt Lab, and meeting notetaker app for Windows 10 & 11. Built from scratch in pure Rust with a whisper-faint architectural blueprint interface, it runs `Parakeet 0.6B` / `Whisper` speech recognition right on your PC and never charges a subscription or sends your voice to third-party servers.

- **One key anywhere on Windows:** Dictate into emails, Slack, Discord, browsers, Word, VS Code, or terminals.
- **Zero Electron or Python bloat:** Pure-Rust native binary with **0 external runtimes** (no WebView2, Node.js, or Python).
- **Complete voice workstation:** Combines app-aware tone, voice snippets, filler cleanup, **Screen Assistant** (pure-Rust Gemini Live instant voice + streaming TTS), Command Mode, local audio file import, and bot-free multi-speaker meeting notes.

---

## How It Works

1. **Press & hold `Right Ctrl`** (or tap once for hands-free mode, or bind any key / Xbox controller button).
2. **Talk naturally** — pause, speak softly at night in Quiet mode, or fix yourself mid-sentence (*"Tuesday, actually make that Wednesday"*).
3. **Let go** — Draftr strips `"um"`/`"uh"` fillers, formats lists, and pastes straight into your active app **without losing what was on your clipboard**.
4. **Stay private** — microphone audio, transcripts, meeting recordings, and history stay on your hard drive.

---

## Quick Start (60 Seconds)

1. Download **`Draftr-v1.4.0-windows-x64.zip`** from **[Releases](https://github.com/Sczitzo/draftr/releases/latest)**.
2. Unzip it anywhere (for example `C:\Tools\Draftr`).
3. Double-click **`Draftr.exe`**.
4. Hold **`Right Ctrl`** anywhere in Windows, speak, and release.

- **Requirements:** 64-bit Windows 10 (1903+) or Windows 11. Nothing extra to install (optional local [Ollama](https://ollama.com/) keeps LLM rewrite and Command Mode 100% offline; optional API keys power **Screen Assistant** / cloud Prompt Lab providers).
- **Signed in-place updates:** Open **Settings → System → Check for updates** for Ed25519-verified upgrades that keep all history, vocabulary, snippets, meeting notes, and Prompt Lab drafts intact.

---

## What You Can Do

### Everyday Voice Typing & Media Comfort
- **Safe delayed-render clipboard restore:** Snapshots your Windows clipboard before pasting once into your original focused window, waits via delayed rendering, and restores your previous item automatically; failed pastes keep your text ready for one-click recovery.
- **Auto-pause music & videos:** Optionally pauses Spotify, YouTube, or Windows media playback while you talk and resumes cleanly when you finish.
- **Change your mind mid-sentence:**
  - *"Let's meet at 4, actually make that 3 PM"* → **`Let's meet at 3 PM`**
  - *"Send it Tuesday, no wait Wednesday"* → **`Send it Wednesday`**
- **Voice Snippets & spoken lists:** Say `"my email"` to expand saved templates, or *"Make a shopping list: apples, pears, and milk"* for clean bullets.
- **Quiet / Whisper mode:** Boosts soft speech so you can dictate quietly late at night or in shared rooms.

### Screen Assistant, Audio Files, Meetings, Command Mode & Prompt Lab
- **Screen Assistant (`v1.4.0`):** Ask questions about your active window or screen via a dedicated hotkey or **Ask screen** button — powered by pure-Rust **Gemini Live** instant native voice replies or streaming text + TTS (`Esc` stops playback anytime), with one-click copy or handoff to Prompt Lab.
- **Local audio file import:** Drop in `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files to transcribe offline, copy, send to Prompt Lab, or save as a meeting note.
- **Bot-free multi-speaker Meeting Archive:** Records **your mic + Windows loopback audio** locally (zero meeting bots) into speaker-labeled dialogues (`System`, `Speaker 1–4`), crash-safe recovery, summaries, and action items.
- **Command Mode:** Highlight text in any window, hold your Command Mode hotkey, and say *"make this shorter"* or *"turn into bullet points"*.
- **Prompt Lab:** Turn rough spoken ideas into structured prompts with right-drag highlight-to-annotate, side-by-side diffs, 6-criteria Engineer & Refine scoring, and instant `Ctrl+Enter` paste back into coding agents.
- **18 WCAG AA Themes & 3 Layouts:** **6 whisper-faint architectural themes** (**Classic blueprint** default, **Blueprint paper**, **CAD slate**, **CAD paper**, **Graphite desk**, **Vellum graph**) plus **12 solid themes** across **Writer's desk**, **Sidebar**, and **Compact (`480×760`)** views.

---

## Inside Draftr

<table>
  <tr>
    <td width="50%">
      <strong>Prompt Lab</strong> — Write, right-drag highlight to annotate, and engineer prompts.<br /><br />
      <img src="docs/images/tour-lab.png" alt="Draftr Prompt Lab dual-deck studio in Classic blueprint theme" width="100%" />
    </td>
    <td width="50%">
      <strong>Meeting Archive</strong> — Bot-free mic + system audio transcripts &amp; action items.<br /><br />
      <img src="docs/images/tour-meetings.png" alt="Draftr Meeting archive showing local mic and system audio capture with summaries and action items" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>History &amp; Stats</strong> — Searchable log, per-app tone override, and KPI trend charts.<br /><br />
      <img src="docs/images/tour-history.png" alt="Draftr History dashboard showing centered metrics, mini trend charts, and searchable dictations" width="100%" />
    </td>
    <td width="50%">
      <strong>Appearance &amp; Workbench</strong> — Instant search, 18 WCAG AA themes, and 3 layouts.<br /><br />
      <img src="docs/images/tour-settings.png" alt="Draftr Settings workbench showing 18 WCAG AA color themes including 6 architectural grids and layout switcher" width="100%" />
    </td>
  </tr>
</table>

<details>
<summary><strong>See Blueprint paper, Vellum graph &amp; Compact (<code>480×760</code>) dock mode</strong></summary>
<br />
<table>
  <tr>
    <td width="36%">
      <strong>Blueprint paper</strong><br /><br />
      <img src="docs/images/tour-blueprint-paper.png" alt="Draftr Dictate screen in the Blueprint paper light theme" width="100%" />
    </td>
    <td width="36%">
      <strong>Vellum graph</strong><br /><br />
      <img src="docs/images/tour-vellum.png" alt="Draftr Dictate screen in the Vellum graph warm drafting-paper theme" width="100%" />
    </td>
    <td width="28%">
      <strong>Compact Mode (<code>480×760</code>)</strong><br /><br />
      <img src="docs/images/tour-compact.png" alt="Draftr Compact 480x760 window with pinned bottom navigation dock" width="100%" />
    </td>
  </tr>
</table>
</details>

---

## Draftr vs. Cloud Dictation Apps

| Feature | Draftr (`v1.4.0`) | Cloud Dictation Apps | Electron / Python Wrappers |
|---|---|---|---|
| **Price & account** | **$0 · Free MIT open source** (no login) | $12–$15/month subscription + account | Free, heavier setup |
| **Offline speech-to-text** | **100% local (`Parakeet 0.6B` / `Whisper`)** | Cloud upload required | Local (often requires Python/Node) |
| **Runtime overhead** | **0 external runtimes** *(pure-Rust native binary)* | Chromium/Electron bundle | Python + packages / WebView2 |
| **Screen Assistant** | **Pure-Rust Gemini Live voice + streaming TTS** | Not included / web-only | Usually separate tool |
| **Clipboard safety** | **Delayed-render auto-restore + recovery** | Varies by app | Often overwrites clipboard |
| **Audio file import** | **Built-in (`.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, `.aac`)** | Limited / paid tiers | Separate CLI tool |
| **Bot-free meeting notes** | **Local mic + system audio + multi-speaker** | Not included / cloud bot | Usually separate app |
| **Automated verification** | **295 Rust tests (`293` app + `2` signer) + mechanics parity** | Closed source | Varies |

---

## Privacy at a Glance

| Data | Where it runs & lives | Sent to the cloud? |
|---|---|---|
| **Voice dictation** (`Parakeet 0.6B` / `Whisper`) | On your PC (CPU or Vulkan GPU) | **Never** |
| **Meeting recordings & transcripts** | On your PC (`WASAPI loopback + mic`) | **Never** |
| **Audio file transcription** | On your PC (Windows Media Foundation + local STT) | **Never** |
| **History, snippets & custom vocabulary** | Local JSONL files in `%APPDATA%` | **Never** |
| **AI rewrite, Prompt Lab & Screen Assistant** | Local **Ollama** by default for rewrite/Lab | **Only when you enable a cloud provider with your own API key** (Claude, OpenAI, Gemini) |

---

## Frequently Asked Questions

<details>
<summary><strong>Is Draftr free and offline on Windows?</strong></summary>

Yes. Draftr gives Windows 10 and Windows 11 users push-to-talk dictation, filler removal, custom vocabulary, snippets, App-Aware Tone, and Command Mode without subscriptions or accounts. Speech recognition runs 100% offline on your CPU or GPU via bundled `Parakeet 0.6B` or `Whisper` weights.

</details>

<details>
<summary><strong>Does Draftr work without an internet connection?</strong></summary>

Yes. Voice dictation, audio file transcription, multi-speaker meeting recording, filler cleanup, snippets, and delayed-render clipboard auto-restore work completely offline out of the box. Pairing Draftr with local [Ollama](https://ollama.com/) also keeps AI text rewriting, Command Mode, meeting summaries, and Prompt Lab 100% offline. (Screen Assistant uses your configured cloud provider when you invoke it.)

</details>

<details>
<summary><strong>Can Draftr transcribe audio files and Zoom, Teams, or Discord meetings?</strong></summary>

Yes. Drag and drop `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files onto the Dictate screen to transcribe them locally, or open the **Meetings** tab to capture your microphone and PC audio together without inviting any bot into your call.

</details>

<details>
<summary><strong>How does Draftr protect my clipboard and media playback?</strong></summary>

Draftr snapshots your Windows clipboard before pasting, waits for the target window to read the dictation via delayed rendering, and restores your original item automatically right after—falling back to manual recovery if anything blocks restoration. You can also enable automatic Windows media pause/resume in Settings so music or videos pause cleanly while you speak.

</details>

---

## Keyboard Shortcuts

| Shortcut | What it does |
|---|---|
| `Right Ctrl` *(hold or tap)* | Start or finish voice dictation *(customizable + Xbox controller support)* |
| `Esc` | Cancel recording, stop Screen Assistant speech, or close an open popover |
| Custom Command Mode hotkey | Voice-edit highlighted text in any app |
| Custom Screen Assistant hotkey | Ask about your screen via Gemini Live voice or streaming TTS |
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
git clone https://github.com/Sczitzo/draftr.git
cd draftr

# Run all 295 Rust unit tests (293 app + 2 signer tests)
cargo test --locked

# Build optimized release binary
cargo build --release --locked
```

3. Optional packaging & checks:

```powershell
# Assemble portable dist\Draftr\ bundle + signed update manifest
.\package.bat

# Verify mechanics parity and headless UI check
python tools/check_mechanics.py
.\dist\Draftr\Draftr.exe --ui-check .\temp-ui-check
```

</details>

---

## License & Credits

- **License:** [MIT License](LICENSE) © 2026 [Sczitzo](https://github.com/Sczitzo/draftr)
- **More details:** See [NOTICE.md](NOTICE.md) for third-party speech runtime/model licenses, and [MECHANICS.md](MECHANICS.md) for technical architecture & verification notes.
