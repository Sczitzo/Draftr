<div align="center">

<img src="assets/draftr-icon.png" alt="Draftr app icon: rounded cobalt-blue blueprint tile with waveform bars and D-arc monogram" width="76" />

# Draftr

**The free, open-source, 100% local voice dictation, Screen Assistant, Prompt Lab, and bot-free meeting notetaker for Windows 10 & 11.**

*Hold one key to talk instead of typing — an offline, zero-subscription Windows alternative to Wispr Flow and Superwhisper.*  
*(Version **v1.4.1** — November 2026)*

[![Release v1.4.1](https://img.shields.io/github/v/release/Sczitzo/draftr?color=52A5FF&label=Release)](https://github.com/Sczitzo/draftr/releases/latest)
[![Platform: Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-1D4ED8.svg)](#quick-start-60-seconds)
[![License: MIT](https://img.shields.io/badge/License-MIT-48BB78.svg)](LICENSE)
[![Speech: 100% Offline](https://img.shields.io/badge/Speech-100%25%20Local-52A5FF.svg)](#privacy-at-a-glance)
[![Donate: Buy Me a Taco](https://img.shields.io/badge/Donate-Buy%20Me%20a%20Taco-D99B26.svg)](#support-draftr)

[Quick Start](#quick-start-60-seconds) · [How It Works](#how-does-local-voice-dictation-work) · [Features](#core-capabilities) · [Comparison](#draftr-vs-wispr-flow-superwhisper--local-wrappers) · [Privacy](#privacy-at-a-glance) · [FAQ](#frequently-asked-questions) · [Support](#support-draftr) · [Build from Source](#build-from-source)

<br />

<img src="docs/images/hero-dictate.png" alt="Draftr v1.4.1 Dictate window in the Classic blueprint theme showing the Draftr emblem, push-to-talk puck, Ask screen button, live voice monitor, audio file drop zone, custom vocabulary, and recent dictations" width="100%" />

</div>

---

## What Is Draftr?

**Draftr** is a free, open-source (MIT License) offline voice dictation, audio transcription, Screen Assistant, Prompt Lab, and meeting notetaker desktop application for 64-bit Windows 10 and Windows 11, created by [Sczitzo](https://github.com/Sczitzo/draftr). Built from scratch in pure Rust with zero external runtimes (no Electron, WebView2, Node.js, or Python), Draftr runs bundled `Parakeet 0.6B` and `Whisper` speech-to-text models directly on your PC via CPU or Vulkan GPU without accounts, telemetry, or monthly subscriptions. Hold one key to speak into any Windows app with filler cleanup and delayed-render clipboard auto-restore, drop in audio files for local transcription, record bot-free multi-speaker meetings via WASAPI loopback, engineer structured prompts in Prompt Lab, or ask questions about your active window on demand in Screen Assistant.

- **One key anywhere on Windows:** Dictate directly into emails, Slack, Discord, browsers, Word, VS Code, or terminals.
- **Zero Electron or Python bloat:** Pure-Rust native binary with **0 external runtimes** and a whisper-faint architectural blueprint interface.
- **Complete local voice workstation:** Combines App-Aware Tone, voice snippets, filler cleanup, **Screen Assistant**, Command Mode, local audio file import, and bot-free meeting notes.

---

## How Does Local Voice Dictation Work?

1. **Press & hold `Right Ctrl`** (or tap once for hands-free mode, or bind any key / Xbox controller button).
2. **Talk naturally** — pause, speak softly at night in Quiet mode, or fix yourself mid-sentence (*"Tuesday, actually make that Wednesday"*).
3. **Let go** — Draftr strips `"um"`/`"uh"` fillers, formats lists, and pastes straight into your active app **without losing what was on your clipboard**.
4. **Stay private** — microphone audio, transcripts, meeting recordings, and history stay on your hard drive in `%APPDATA%\Draftr`.

---

## Quick Start (60 Seconds)

1. Download **`Draftr-v1.4.1-windows-x64.zip`** from **[Releases](https://github.com/Sczitzo/draftr/releases/latest)**.
2. Unzip it anywhere (for example `C:\Tools\Draftr`).
3. Double-click **`Draftr.exe`**.
4. Hold **`Right Ctrl`** anywhere in Windows, speak, and release.

- **Requirements:** 64-bit Windows 10 (1903+) or Windows 11. Nothing extra to install (optional local [Ollama](https://ollama.com/) keeps LLM rewrite and Command Mode 100% offline; optional environment-variable API keys power cloud **Screen Assistant** or cloud Prompt Lab providers).
- **Signed in-place updates:** Open **Settings → System → Check for updates** for Ed25519-verified upgrades that keep all history, vocabulary, snippets, meeting notes, and Prompt Lab drafts intact.

---

## Core Capabilities

### Offline Voice Typing, Clipboard Safety & Media Comfort
- **Safe delayed-render clipboard restore:** Snapshots your Windows clipboard before pasting once into your original focused window, waits via delayed rendering, and restores your previous item automatically; failed pastes keep your text ready for one-click recovery.
- **Auto-pause music & videos:** Optionally pauses Spotify, YouTube, or Windows media playback via Windows SMTC while you talk and resumes cleanly when you finish.
- **Change your mind mid-sentence:**
  - *"Let's meet at 4, actually make that 3 PM"* → **`Let's meet at 3 PM`**
  - *"Send it Tuesday, no wait Wednesday"* → **`Send it Wednesday`**
- **Voice Snippets & spoken lists:** Say `"my email"` to expand saved templates, or *"Make a shopping list: apples, pears, and milk"* for clean bullets.
- **Quiet / Whisper mode:** Boosts soft speech so you can dictate quietly late at night or in shared rooms.

### Screen Assistant, Audio File Import, Meeting Archive, Command Mode & Prompt Lab
- **Screen Assistant:** Ask questions about your active window or screen via a dedicated hotkey or **Ask screen** button — powered by pure-Rust **Gemini Live** instant native voice replies or streaming Vision + TTS (`Esc` stops playback anytime), with one-click copy or handoff to Prompt Lab.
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

## Draftr vs. Wispr Flow, Superwhisper & Local Wrappers

*As of November 2026 — verified from public product info; commercial tiers may change.*

| Feature | Draftr (`v1.4.1`) | Wispr Flow | Superwhisper | Electron / Python Wrappers |
|---|---|---|---|---|
| **Price & account** | **$0 · MIT open source (no account)** | Freemium / paid subscription + account | Freemium / paid Pro (macOS & iOS focus) | Free, heavier runtime setup |
| **Offline speech-to-text** | **100% local (`Parakeet 0.6B` / `Whisper`)** | Cloud upload required | Local & cloud modes | Local (often requires Python/Node) |
| **Runtime overhead** | **0 external runtimes** *(pure-Rust native binary)* | Electron / cloud client | Native macOS / iOS app | Python + packages / WebView2 |
| **Windows 10 & 11 support** | **Native Windows x64** | Supported | Primarily macOS & iOS | Varies by project |
| **Screen Assistant** | **On-demand Gemini Live voice + streaming TTS** | Context awareness | Context modes | Usually separate tool |
| **Clipboard safety** | **Delayed-render auto-restore + recovery** | Varies by app | Varies by app | Often overwrites clipboard |
| **Audio file import** | **Built-in (`.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, `.aac`)** | Not core focus | Built-in | Separate CLI tool |
| **Bot-free meeting notes** | **Local mic + system audio + multi-speaker** | Not included | Not core focus | Usually separate app |
| **Automated verification** | **295 Rust tests (`293` app + `2` signer) + mechanics parity** | Closed source | Closed source | Varies |

**Honest trade-offs:** Draftr is built exclusively for **64-bit Windows 10 & 11** (there is no macOS, iOS, or Android client), keeps all dictation history and snippets local in `%APPDATA%\Draftr` with no cross-device cloud sync by design, and requires local [Ollama](https://ollama.com/) vision or your own environment-variable API key to run **Screen Assistant** or LLM rewrites.

---

## Privacy at a Glance

| Data | Where it runs & lives | Sent to the cloud? |
|---|---|---|
| **Voice dictation** (`Parakeet 0.6B` / `Whisper`) | On your PC (CPU or Vulkan GPU) | **Never** |
| **Meeting recordings & transcripts** | On your PC (`WASAPI loopback + mic`) | **Never** |
| **Audio file transcription** | On your PC (Windows Media Foundation + local STT) | **Never** |
| **History, snippets, drafts & vocabulary** | Local JSONL / JSON files in `%APPDATA%\Draftr` | **Never** |
| **Screen Assistant capture** | Single frame captured in RAM only when triggered (zero background screen watching) | **Only when you trigger Screen Assistant with a cloud provider** (local Ollama vision stays offline) |
| **AI rewrite, Prompt Lab & TTS keys** | Env vars only (`GEMINI_API_KEY`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `ELEVENLABS_API_KEY`) — never logged | **Only when you enable a cloud provider with your own API key** |

---

## Frequently Asked Questions

<details>
<summary><strong>Is Draftr a free offline alternative to Wispr Flow or Superwhisper on Windows?</strong></summary>

Yes. Draftr gives 64-bit Windows 10 and Windows 11 users push-to-talk voice dictation, filler removal, custom vocabulary, snippets, App-Aware Tone, and Command Mode under the MIT License with zero subscription fees or accounts. Speech recognition runs locally on your CPU or Vulkan GPU via bundled `Parakeet 0.6B` or `Whisper` models.

</details>

<details>
<summary><strong>Does Draftr work without an internet connection?</strong></summary>

Yes. Voice dictation, audio file transcription, multi-speaker meeting recording, filler cleanup, snippets, and delayed-render clipboard auto-restore work completely offline out of the box. Pairing Draftr with local [Ollama](https://ollama.com/) also keeps AI text rewriting, Command Mode, meeting summaries, and Prompt Lab 100% offline. (Cloud providers for Screen Assistant or Prompt Lab are strictly opt-in.)

</details>

<details>
<summary><strong>Which offline speech models and audio file formats does Draftr support?</strong></summary>

Draftr bundles `transcribe.dll 0.4.2` with the `Parakeet Unified 0.6B Q8_0` model and supports `Whisper` weights for local CPU or Vulkan GPU inference. For file transcription, drag and drop `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files onto the Dictate screen to transcribe locally via pure-Rust WAV decoding and Windows Media Foundation, then copy, send to Prompt Lab, or save to Meetings.

</details>

<details>
<summary><strong>How does Screen Assistant work and stay private?</strong></summary>

Screen Assistant never runs a background screen watcher. Pressing your Screen Assistant hotkey or **Ask screen** captures a single downscaled frame of your active window in RAM on demand and sends it with your voice question either to **Gemini Live** (pure-Rust WebSocket streaming native audio replies, staying warm for 15 seconds for follow-ups before closing to `$0` idle), to streaming Vision + TTS (`Claude`, `OpenAI`, `Gemini`, or local `Ollama` vision), or through free built-in Windows SAPI speech / optional `ELEVENLABS_API_KEY` audio.

</details>

<details>
<summary><strong>Can Draftr transcribe Zoom, Teams, or Discord meetings without a bot?</strong></summary>

Yes. Open the **Meetings** tab to record your microphone and Windows system audio (`WASAPI loopback`) together locally on your PC without inviting any bot into the call. Draftr outputs crash-safe, speaker-labeled dialogues (`System`, `Speaker 1–4`), summaries, and copyable action items.

</details>

<details>
<summary><strong>How does Draftr protect my clipboard and media playback?</strong></summary>

Draftr snapshots your Windows clipboard before pasting, waits for the target window to read the dictated text via delayed rendering, and restores your previous clipboard item automatically—falling back to one-click recovery if anything blocks restoration. You can also enable Windows SMTC media auto-pause/auto-resume in Settings so music or videos pause cleanly while you speak.

</details>

<details>
<summary><strong>How is Draftr built, verified, and updated?</strong></summary>

Draftr is written in 100% pure Rust (`draftr` + `draftr-sign` crates, with zero WebView2, Node.js, or Python runtime dependencies) and verified by **295 automated Rust tests** (`293` app + `2` signer tests) plus `tools/check_mechanics.py` parity checks. In-app updates from GitHub Releases verify SHA-256 digests and Ed25519 signatures before atomically swapping the binary.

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

## Support Draftr

<div align="center">
  <p>Building open-source tools takes time, dedication, and critically low levels of salsa.</p>

  <a href="https://www.paypal.com/donate/?hosted_button_id=7UZT2UBJ6E9XG" target="_blank" rel="noopener noreferrer">
    <img src="assets/donate-taco.svg" alt="Donate - Buy Me a Taco" width="244" height="62" />
  </a>

  <p><sub>Guaranteed 0% corporate overhead &bull; 100% cilantro &amp; lime fuel</sub></p>
</div>

---

## License & Attribution

- **License:** [MIT License](LICENSE) — Copyright (c) 2026 **Sczitzo** ([https://github.com/Sczitzo/draftr](https://github.com/Sczitzo/draftr))
- **Credit & redistribution:** You are free to use, copy, modify, merge, publish, distribute, sublicense, or sell copies of Draftr under the MIT License, provided that all copies or substantial portions of the Software include the original MIT permission notice and copyright credit to **Sczitzo** (`https://github.com/Sczitzo/draftr`).
- **More details:** See [NOTICE.md](NOTICE.md) for third-party speech runtime, font, and crate licenses, and [MECHANICS.md](MECHANICS.md) for technical architecture and verification notes.
