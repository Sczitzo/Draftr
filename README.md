<div align="center">

<img src="assets/draftr-icon.png" alt="Draftr app icon: rounded cobalt-blue blueprint tile with waveform bars and D-arc monogram" width="76" />

# Draftr — Free Offline Voice Dictation for Windows & macOS

**Talk instead of typing anywhere on Windows or Apple Silicon Mac — a free, private, 100% offline speech-to-text and dictation app.**

*Hold one key, speak naturally, and your words appear in any app in a fraction of a second. No subscription, no account, and no cloud uploads — a free native alternative to Wispr Flow and Superwhisper.*  
*(Version **v1.6.2** — Windows Stable Release on `main` · macOS Apple Silicon Native Port on `macos-native`)*

[![Latest Release](https://img.shields.io/github/v/release/Sczitzo/draftr?color=52A5FF&label=Windows%20Release)](https://github.com/Sczitzo/draftr/releases/latest)
[![Platform: Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-1D4ED8.svg)](#windows-install-in-60-seconds)
[![Platform: macOS Apple Silicon](https://img.shields.io/badge/macOS-Apple%20Silicon%20(macos--native)-111827.svg)](#macos--apple-silicon-build--setup)
[![License: MIT](https://img.shields.io/badge/License-MIT-48BB78.svg)](LICENSE)
[![Speech: 100% Offline](https://img.shields.io/badge/Speech-100%25%20Local-52A5FF.svg)](#your-privacy-at-a-glance)
[![Donate: Buy Me a Taco](https://img.shields.io/badge/Donate-Buy%20Me%20a%20Taco-D99B26.svg)](#support-draftr)

[Install (Windows & macOS)](#install--setup-windows-vs-macos) · [Windows vs. macOS](#windows-vs-macos-at-a-glance) · [How It Works](#how-it-works) · [Features](#key-features-offline-voice-typing-meeting-notes--file-transcription) · [Benchmarks](#draftr-vs-wispr-flow-superwhisper--other-free-local-tools) · [Privacy](#your-privacy-at-a-glance) · [FAQ](#frequently-asked-questions) · [For Developers](#for-developers-build-from-source)

<br />

<img src="docs/images/hero-dictate.png" alt="Draftr Home screen in the light CAD paper theme and Sidebar layout showing the Setup checklist, push-to-talk control with Right Ctrl keycap and Ask screen button, local AI and Quiet Mode strip, voice test monitor, audio file drop zone, Dictionary & snippets card, and recent dictations" width="100%" />

</div>

---

## What Is Draftr?

**Draftr** is a free, open-source voice typing and dictation app (speech-to-text) with audio file transcription, a writing studio (Prompt Lab), Ask Screen, and bot-free meeting notes for **Windows 10 / 11** (`main` stable release) and **Apple Silicon macOS** (`macos-native` native port), created by [Sczitzo](https://github.com/Sczitzo/draftr). Dictation and file transcription work 100% offline; optional AI features (Ask Screen, writing studio, voice editing, and smart cleanup) connect to built-in `llama.cpp` GGUFs, local [Ollama](https://ollama.com/), or your own paid AI account.

- **Voice typing in any app:** Dictate into emails, Slack, Discord, web browsers, Word, Notion, or code editors just by holding one key.
- **Private and offline by default:** Your voice, meeting audio, transcripts, and history stay on your own computer — never uploaded to the cloud.
- **Bot-free meeting notes & file transcription:** Record calls locally without inviting a bot *(Windows WASAPI loopback today; mic recording on both platforms)*, or drop in saved audio and video files to turn them into text.
- **Built-in Ask Screen & writing tools:** Ask spoken questions about what is on your screen, edit highlighted text by voice, or turn rough spoken notes into clear, ready-to-use AI prompts.

### Windows vs. macOS at a Glance

| Capability | Windows 10 / 11 (`main` — Stable Release) | macOS Apple Silicon (`macos-native` — Native Port) |
|---|---|---|
| **Distribution & Install** | Portable `Draftr-v1.6.2-windows-x64.zip` (`Draftr.exe`, zero setup) | Native source build (`cargo build --release --locked --bin draftr`) + Homebrew `whisper-cpp` & `llama.cpp` |
| **Offline Speech Engines** | **Built-in Parakeet Unified 0.6B** (`transcribe.dll` CPU) + optional `whisper.cpp` (Vulkan / CPU) | **Apple `SpeechAnalyzer`** (macOS 26+ Neural Engine), **Whisper Large v3 Turbo** (`whisper-server` Metal), **Qwen3-ASR 0.6B** (Accelerate BLAS), **Moonshine v2 Medium** (`libmoonshine` CPU) |
| **Built-in Local AI (`llama.cpp` + Ollama)** | Shared Apache-2.0 catalog (**Qwen 3.5 2B**, **Granite 4.0 H-Micro 3B**, **Granite 4.0 H-1B**, Qwen 2.5 1.5B / 7B, Qwen 3 4B) via `llama-server.exe` (Vulkan / CPU fallback) | Same Apache-2.0 catalog via Homebrew `llama-server` on **Apple Metal** (`--n-gpu-layers 99 --flash-attn on --cache-type-k q8_0 --cache-type-v q8_0`) |
| **Hotkeys, Focus & Paste** | Win32 low-level hooks (`Right Ctrl` default + Xbox controller), `Ctrl+V` / `Ctrl+C`, delayed-render clipboard, UIPI elevation checks | CoreGraphics / ApplicationServices FFI, `Cmd+V` / `Cmd+C`, clipboard restore, Accessibility + Microphone TCC permissions |
| **Data & Models Folder** | `%APPDATA%\Draftr\` and `%LOCALAPPDATA%\Draftr\` | `~/Library/Application Support/Draftr/` |
| **Platform-Specific Scope** | Full feature set: WASAPI loopback meeting call capture, SMTC media auto-pause, Win32 Lantern DWM transparency, signed Ed25519 self-updater | Native STT, local LLM cleanup, Command Mode, Prompt Lab, TTS (`say`), clipboard restore, and Settings pickers; **Windows-only today:** WASAPI call loopback, SMTC media auto-pause, Win32 Lantern DWM transparency, Xbox controller hotkeys, and one-click `Draftr.exe` self-updater |

---

## How It Works

1. **Hold your Push-to-Talk key** (`Right Ctrl` on Windows by default, or pick any supported key — plus Xbox controller buttons on Windows).
2. **Talk naturally** — pause, speak quietly at night in Quiet mode, or fix what you said mid-sentence (*"Tuesday, actually make that Wednesday"*).
3. **Let go** — Draftr removes filler words and formats lists (when text cleanup is enabled) and pastes straight into whatever app you were using (`Ctrl+V` on Windows, `Cmd+V` on macOS) **without erasing what you already had copied**.

---

## Install & Setup (Windows vs. macOS)

### Windows (Install in 60 Seconds)

1. Download **`Draftr-v1.6.2-windows-x64.zip`** from **[Releases](https://github.com/Sczitzo/draftr/releases/latest)**.
2. Unzip it anywhere you like (for example `Documents\Draftr`).
3. Double-click **`Draftr.exe`**.
4. Hold **`Right Ctrl`** anywhere in Windows, speak, and let go.

- **Nothing extra to install:** Voice typing (`Parakeet 0.6B`), meeting recording (including WASAPI call audio), and audio/video file transcription work right away on 64-bit Windows 10 and Windows 11.
- **Optional AI features:** Use Draftr's built-in `llama.cpp` local AI downloader, pair with free local [Ollama](https://ollama.com/), or connect your own paid AI account key.
- **One-click updates:** Open **Settings → System → Check for updates** inside Draftr to update safely while keeping all your history, custom words, voice shortcuts, meeting notes, and drafts intact.

### macOS — Apple Silicon (Build & Setup)

1. Install **Xcode Command Line Tools**, **[Rust](https://rustup.rs/)**, and Homebrew's Metal-accelerated speech & LLM runtimes:

```zsh
xcode-select --install
brew install whisper-cpp llama.cpp
```

2. Clone the **`macos-native`** branch and build Draftr:

```zsh
git clone -b macos-native https://github.com/Sczitzo/draftr.git
cd draftr
cargo build --release --locked --bin draftr
```

3. *(Optional, recommended for lowest latency or highest technical accuracy)* Install the native speech helpers into `~/Library/Application Support/Draftr/runtimes/`:
   - **Apple `SpeechAnalyzer` (macOS 26+ Apple Silicon, fastest — ~125 ms):**
     ```zsh
     mkdir -p "$HOME/Library/Application Support/Draftr/runtimes/apple-speech"
     swiftc -O -parse-as-library -target arm64-apple-macosx26.0 \
       tools/macos/draftr_apple_speech.swift \
       -o "$HOME/Library/Application Support/Draftr/runtimes/apple-speech/draftr-apple-speech"
     ```
   - **Qwen3-ASR 0.6B (`antirez/qwen-asr` MIT + Apple Accelerate BLAS, highest technical/vocab accuracy):** build via `tools/macos/qwen3-asr/build.sh` and place Apache-2.0 `Qwen/Qwen3-ASR-0.6B` files in `~/Library/Application Support/Draftr/models/speech/qwen3-asr-0.6b/`.
   - **Moonshine v2 Medium (MIT, 245M CPU):** install `libmoonshine.dylib` + `libonnxruntime.1.23.2.dylib` in `~/Library/Application Support/Draftr/runtimes/moonshine/` and `moonshine-v2-medium` weights in `~/Library/Application Support/Draftr/models/speech/moonshine-v2-medium/` (see [NOTICE.md](NOTICE.md)).
4. Launch `./target/release/draftr`, grant **Microphone** and **Accessibility** permissions in **System Settings → Privacy & Security** when prompted, and pick your speech engine & built-in Metal GGUF in **Settings → Voice & AI**.

---

## Key Features: Offline Voice Typing, Meeting Notes & File Transcription

### Fast Offline Voice Typing That Protects Your Clipboard
- **Keeps your clipboard safe:** Saves whatever you had copied before pasting your dictated text, then puts your original copy right back. If a picky app ever blocks pasting, Draftr keeps your text ready for one-click recovery.
- **Auto-pauses music and videos:** Optionally pauses Spotify, YouTube, or other media while you talk and resumes cleanly when you finish.
- **Optional cleanup & mid-sentence fixes:** Turn on text cleanup (using built-in local rules or your optional AI helper) to strip `"um"`/`"uh"` fillers and keep only your final phrasing — e.g., *"Send it Tuesday, no wait Wednesday"* → **`Send it Wednesday`**.
- **Voice shortcuts & spoken lists:** Say `"my email"` to insert a saved template, or dictate shopping and to-do lists into tidy bullet points (with cleanup enabled).
- **Quiet mode:** Boosts soft speech so you can talk quietly late at night or in a shared room.
- **Matches the app you are in:** Adjusts writing tone automatically for casual chats, emails, or work tools — and lets you override any app's style.

### Built-In Meeting Notes, Ask Screen & Audio File Transcription
- **Bot-free meeting notes:** Records your microphone and computer call audio together on your PC (without adding a bot to your call) and creates speaker-labeled transcripts, summaries, and action items.
- **Audio & video file transcription:** Drag and drop `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, or `.aac` files onto Draftr to turn recordings into text offline for free.
- **Ask Screen (Screen Assistant):** Press a shortcut key or click **Ask screen** to ask a spoken question about your current window and hear a spoken answer (`Esc` stops playback anytime). Nothing watches your screen in the background.
- **Voice editing (Command Mode):** Highlight text in any app, hold your shortcut key, and say *"make this shorter"* or *"turn into bullet points"*.
- **Writing Studio (Prompt Lab):** Turn rough spoken ideas into clear, structured prompts with side-by-side comparisons and instant `Ctrl+Enter` paste back into your previous app.
- **18 high-contrast themes & 3 layouts:** Pick from 6 subtle blueprint and paper grid themes (including **Classic blueprint** by default) plus 12 solid themes across **Writer's desk**, **Sidebar**, and **Compact (small dock window)** views.

---

## See Draftr in Action

<table>
  <tr>
    <td width="50%">
      <strong>Writing Studio (Prompt Lab)</strong> — Turn rough voice notes into clear, ready-to-use prompts.<br /><br />
      <img src="docs/images/tour-lab.png" alt="Draftr Prompt Lab screen in CAD paper light theme showing the draft editor, Models on-device selector, New draft button, and Annotations panel with Try a sample prompt" width="100%" />
    </td>
    <td width="50%">
      <strong>Meeting Notes</strong> — Record calls locally without a bot, with summaries &amp; action items.<br /><br />
      <img src="docs/images/tour-meetings.png" alt="Draftr Meeting archive screen in CAD paper light theme and Sidebar layout showing the local capture deck, search bar, saved summary, and action items" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>Insights &amp; History</strong> — Track speaking pace, review Draftr fixes, and search past dictations.<br /><br />
      <img src="docs/images/tour-history.png" alt="Draftr Insights screen in CAD paper light theme showing the speaking pace gauge, fixes made by Draftr, total words dictated, desktop usage breakdown, and 16-week activity grid" width="100%" />
    </td>
    <td width="50%">
      <strong>Themes &amp; Settings</strong> — Search any setting, switch between 18 high-contrast themes, and pick a layout.<br /><br />
      <img src="docs/images/tour-settings.png" alt="Draftr 6-tab Settings Appearance screen in CAD paper light theme showing all 18 high-contrast color schemes and 3 layout options" width="100%" />
    </td>
  </tr>
</table>

<details>
<summary><strong>See dark Classic blueprint, warm Vellum graph &amp; Compact small-window view</strong></summary>
<br />
<table>
  <tr>
    <td width="36%">
      <strong>Classic blueprint (dark)</strong><br /><br />
      <img src="docs/images/tour-classic-blueprint.png" alt="Draftr Home screen in the dark Classic blueprint theme and Sidebar layout" width="100%" />
    </td>
    <td width="36%">
      <strong>Vellum graph (warm)</strong><br /><br />
      <img src="docs/images/tour-vellum.png" alt="Draftr Home screen in the warm Vellum graph paper theme and Sidebar layout" width="100%" />
    </td>
    <td width="28%">
      <strong>Compact small dock window</strong><br /><br />
      <img src="docs/images/tour-compact.png" alt="Draftr Home screen in CAD paper light theme using the Compact small-window dock layout with bottom navigation bar" width="100%" />
    </td>
  </tr>
</table>
</details>

---

## Draftr vs. Wispr Flow, Superwhisper & Other Free Local Tools

<p align="center">
  <img src="docs/images/benchmark-hero.png" alt="Draftr v1.4.3 vs. Superwhisper Free Local vs. Wispr Flow Free Cloud headline summary: 75 ms average paste, 19x faster than Wispr Flow and 5.7x faster than Superwhisper" width="100%" />
</p>

*As of December 1, 2026 — verified from our side-by-side Windows 11 test across Draftr v1.4.3, Superwhisper 1.7.7 (Free Local &amp; Pro Cloud), and Wispr Flow (Free Cloud), plus official product websites.*

### Paste Speed: 75 ms Average

<p align="center">
  <img src="docs/images/benchmark-speed.png" alt="Average paste speed chart across 5 spoken clips on Windows 11 comparing Draftr (75 ms average), Superwhisper Free Local (422 ms), and Wispr Flow Free Cloud (1,408 ms)" width="100%" />
</p>

Across 15 timed runs on Windows 11, **Draftr pasted in `75 ms` on average** (`0.075` seconds) — **`19×` faster** than Wispr Flow Free Cloud (`1,408 ms` average) and **`5.7×` faster** than Superwhisper Free Local (`422 ms` average). Even compared against Superwhisper's paid Pro Cloud `S1-Voice` mode (`172 ms` average), Draftr was still **`2.3×` faster** while staying completely offline.

### Accuracy, Clipboard Safety & System Footprint

<p align="center">
  <img src="docs/images/benchmark-footprint.png" alt="Accuracy rings (96.2% Draftr, 96.4% Superwhisper, 94.1% Wispr Flow), clipboard protection (15/15 vs 0/15), and vertical column comparisons for Memory (498 MB vs 921 MB vs 2,911 MB) and Install Size (766 MB vs 1,016 MB vs 1,711 MB)" width="100%" />
</p>

- **Lightest memory & disk footprint:** Draftr used **`498 MB` RAM** (**83% less** than Superwhisper Free Local's `2,911 MB`, **60% less** than Superwhisper Pro Cloud's `1,233 MB`, and **46% less** than Wispr Flow's `921 MB`) and **`766 MB`** total folder size (`15 MB` app, **55% smaller** than Superwhisper Local's `1,711 MB` and **25% smaller** than Wispr Flow's `1,016 MB`).
- **Clipboard safety:** Draftr and Wispr Flow both restored whatever you already had copied in **`15/15` test runs (`100%`)**, whereas Superwhisper overwrote the clipboard with dictated text in **`15/15` runs (`0/15` restored)** under its default Windows setting.
- **Where Superwhisper & Wispr Flow led:** **Superwhisper** delivered the highest raw word accuracy (**`98.7%`** on paid Pro Cloud `S1-Voice` and **`96.4%`** on Free Local Whisper, compared with Draftr's **`96.2%`** and Wispr Flow's **`94.1%`**) and stronger exact technical jargon (`9/18` exact vs. `0/18` on Draftr with AI off). **Wispr Flow** led on messy-speech rewriting (`0` fillers left and `3/3` mid-sentence self-corrections resolved automatically).

### Feature-by-Feature Comparison

<p align="center">
  <img src="docs/images/benchmark-features.png" alt="4-app standout and core feature comparison matrix across Draftr v1.4.3, Wispr Flow, Superwhisper, and Other Local Tools" width="100%" />
</p>

#### Full Comparison Table (With Clickable Sources)

*`★` marks the category leader in each row.*

| Feature or Metric | Draftr (`v1.4.3`) | Wispr Flow | Superwhisper (`v1.7.7`) | Other Free Local Tools |
|---|---|---|---|---|
| **Speed after you stop talking** *(Win 11 test)* | **★ `75 ms` average** *(0.075 sec; offline speech only, AI cleanup off)* [⁵](tools/benchmark/README.md) | `1,408 ms` average *(1.4 sec; cloud AI; **`19×` slower**)* [⁵](tools/benchmark/README.md) | `422 ms` average Free Local *(**`5.7×` slower**)* · `172 ms` Pro Cloud (`S1-Voice`, **`2.3×` slower**) [⁵](tools/benchmark/README.md) | *Not tested here* *(varies by computer)* |
| **Word accuracy** *(Win 11 test, `717` words)* | **`96.2%` accurate** *(offline speech only, AI cleanup off; messy clip excluded)* [⁵](tools/benchmark/README.md) | `94.1%` accurate *(cloud AI; messy clip excluded)* [⁵](tools/benchmark/README.md) | **★ `96.4%` accurate** Free Local · **`98.7%` accurate** Pro Cloud (`S1-Voice`, AI off) [⁵](tools/benchmark/README.md) | *Not tested here* *(varies by speech model)* |
| **Memory (RAM)** *(Win 11 test)* | **★ `498 MB`** [⁵](tools/benchmark/README.md) | `921 MB` *(cloud voice)* [⁵](tools/benchmark/README.md) | `2,911 MB` Free Local · `1,233 MB` Pro Cloud [⁵](tools/benchmark/README.md) | *Not tested here* [⁵](tools/benchmark/README.md) |
| **Install & disk size** *(Win 11 test)* | **★ `15 MB` app** *(`766 MB` full offline folder)* [⁵](tools/benchmark/README.md) | `1,016 MB` install [⁵](tools/benchmark/README.md) | `1,711 MB` Free Local *(`162 MB` app + `1,549 MB` Whisper)* · `162 MB` Pro Cloud app-only [⁵](tools/benchmark/README.md) | *Not tested here* [⁵](tools/benchmark/README.md) |
| **Keeps your clipboard safe** *(Win 11 test)* | **★ Saves & restores your clipboard + recovery** *(`15/15` verified)* [⁵](tools/benchmark/README.md) | **★ Restored clipboard in `15/15` test runs** [⁵](tools/benchmark/README.md) | **Overwrites clipboard by default** *(`0/15` restored in local &amp; cloud tests)* [⁵](tools/benchmark/README.md) | Often overwrites clipboard |
| **Cleans up "um", "uh" & mid-sentence fixes** | **Built-in cleanup + optional free Ollama / AI account** *(turned off during speed test)* | **★ Cloud AI cleanup, fillers & mid-sentence fixes** *(`3/3` fixed in test)* [¹](https://wisprflow.ai) [⁵](tools/benchmark/README.md) | AI modes & custom prompts *(paid Pro; off in our Free Local &amp; `S1-Voice` tests)* [⁴](https://superwhisper.com/docs/billing/plans) [⁵](tools/benchmark/README.md) | Usually raw text unless you set up an AI model yourself |
| **Matches tone per app** | **★ Built-in App-Aware Tone + per-app rules** | **Auto Styles per app** *(Formal / Casual / Chat)* [¹](https://wisprflow.ai) | App-activated Modes *(paid Pro)* [⁴](https://superwhisper.com/docs/billing/plans) | Rarely built in |
| **Custom words & voice shortcuts** | **★ Unlimited local Custom Words & Voice Snippets** | **Auto-learning Dictionary & Snippets** *(team sync on paid plans)* [¹](https://wisprflow.ai) | Custom Vocabulary & Text Replacements *(Free & Pro)* [⁴](https://superwhisper.com/docs/billing/plans) | Varies / manual setup |
| **Quiet / soft-voice talking** | **★ Built-in Quiet mode** | **Quiet voice & noisy-room speech model** [¹](https://wisprflow.ai) | Standard microphone input *(no dedicated quiet boost listed)* [⁴](https://superwhisper.com/docs/get-started/windows) | Rarely built in |
| **Voice editing & Ask Screen** | **★ Command Mode + Prompt Lab + Ask Screen voice answers** | Command Mode & active-app context *(cloud)* [²](https://wisprflow.ai/privacy) | No command/voice-chat; screen context on Pro *(developer tools Mac-only)* [⁴](https://superwhisper.com/docs/get-started/windows) | Usually separate apps |
| **Languages supported** | **English built in (`75 ms` avg speed) · `99+` languages with optional Whisper download** | **`100+` languages** *(auto-detected in cloud)* [¹](https://wisprflow.ai) | **`100+` languages** *(Whisper/Cloud)* · `24` Parakeet · `14` Cohere [⁴](https://superwhisper.com/docs/models/voice) | `99+` via Whisper downloads |
| **Price & limits** | **★ `$0` · Free & open source (no account, unlimited)** | Free weekly cap (`~2,000` words/week) + account; Pro `$15/mo` (`$12/mo` yearly) [¹](https://wisprflow.ai/pricing) | Free local dictation; Pro `$8.49/mo`, `$84.99/yr`, or `$249.99` lifetime [⁴](https://superwhisper.com/docs/billing/plans) | Free, heavier setup |
| **Works offline & audio privacy** | **★ Yes — 100% offline on your PC** | Cloud upload required *(includes opt-out toggle for AI training)* [²](https://wisprflow.ai/privacy) | Local & cloud options *(Free local stays offline)* [⁴](https://superwhisper.com/docs/billing/plans) | Offline *(often needs Python or Node.js)* |
| **Meeting notes without bots** | **★ 100% local mic + call audio + unlimited history** | Records on device, transcribes in cloud *(30-day free history)* [¹](https://wisprflow.ai/pricing) [³](https://wisprflow.ai/notetaker) | Full Meetings view Mac-only; Windows uses Meeting mode *(Pro)* [⁴](https://superwhisper.com/docs/get-started/windows) | Usually a separate app |
| **Transcribe saved audio/video files** | **★ Built-in, free & offline** (`.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, `.aac`) | Live mic & meetings only *(no saved audio file import)* [³](https://wisprflow.ai/notetaker) | Built-in audio & video file transcription *(Pro)* [⁴](https://superwhisper.com/docs/billing/plans) | Separate tool |
| **Supported devices & setup** | **Windows 10 & 11 (`64-bit`) · nothing extra to install** | **★ Windows, Mac, iPhone & Android** [¹](https://wisprflow.ai/pricing) | Mac, Windows, iPhone & Android *(Windows GPU speed needs compatible graphics drivers)* [⁴](https://superwhisper.com/docs/get-started/windows) | Varies by project |
| **Open source & tested** | **★ Open source · automated test suite** | Closed source | Closed source | Varies |

### Which Voice Dictation App Should You Pick?

- **Choose Draftr if…** you use 64-bit Windows 10 or 11 and want free, unlimited, 100% offline voice typing with the fastest paste speed (`75 ms` avg), lightest footprint (`498 MB` RAM, `766 MB` folder, no GPU required), clipboard restoration (`15/15`), bot-free local meeting notes, and audio/video file transcription.
- **Choose Wispr Flow if…** you want cross-device sync across Windows, Mac, iPhone, and Android with automatic cloud AI rewriting (`0` fillers left and `3/3` mid-sentence self-corrections resolved in our test), clipboard restoration (`15/15`), and do not mind cloud uploads or the `~2,000`-word weekly free cap (`$15/mo` or `$12/mo` yearly for Pro).
- **Choose Superwhisper if…** you want the highest raw word accuracy (`98.7%` on Pro Cloud `S1-Voice`, `96.4%` on Free Local Whisper), stronger exact technical jargon (`9/18`), or Mac/iPhone/Android support — and do not mind higher local memory and disk use (`2,911 MB` RAM, `1,711 MB` install) or turning off its default clipboard overwrite.

**Honest trade-offs:** Packaged binary releases currently target **64-bit Windows 10 and Windows 11** (`main`); macOS support lives on the native Apple Silicon **`macos-native`** branch as a source build (some features — WASAPI call-audio loopback, SMTC media auto-pause, Win32 Lantern DWM transparency, Xbox controller hotkeys, and signed self-updates — remain Windows-only, and there is no iPhone or Android app). History and shortcuts stay locally on your own machine instead of syncing across devices. Optional AI features (**Ask Screen**, writing studio rewrites, and AI text polishing) use Draftr's built-in local `llama.cpp` GGUF models, local [Ollama](https://ollama.com/), or your own paid AI account key.

### How We Measured & Sources

- **Test PC & hardware:** `Windows 11 Home 10.0.26300, Intel Core i5-14400F CPU, 32 GB RAM, NVIDIA GeForce RTX 4060 8 GB`. **Draftr ran on CPU only (no GPU required)**, while **Superwhisper Free Local (`Whisper Large v3 Turbo`) ran on the RTX 4060 GPU**.
- **What we tested on Windows 11:** We played `5` identical synthesized speech clips (built-in Windows speech) `3` times each (`15` counted clips per setup + `1` warm-up; `717` total test words) into **Draftr `v1.4.3` (Free Local, AI cleanup off)**, **Superwhisper `1.7.7` Free Local (`Whisper Large v3 Turbo` on GPU, AI off)**, **Superwhisper `1.7.7` Pro Cloud (`S1-Voice`, AI off)**, and **Wispr Flow Free (cloud speech + cloud AI cleanup)**.
- **Fairness note:** Both Draftr and Superwhisper ran pure speech-to-text with AI cleanup turned off (`6` fillers left and `0/3` self-corrections fixed on both local setups; Superwhisper `S1-Voice` dropped fillers to `0` but left `0/3` self-corrections), while Wispr Flow used cloud AI rewriting (`0` fillers left, `3/3` mid-sentence fixes resolved, `12/18` normalized tech terms, and slight rephrasing on the 140-word prompt — `3.7%` difference vs. `0.0%` verbatim on Draftr and both Superwhisper setups). Superwhisper was tested under its default Windows setting (`"clipboardBehaviour": "default"`), which overwrote the clipboard on every paste.
- **Note on `Other Free Local Tools` & vendor benchmarks:** Other free/DIY local tools were not run in our Windows 11 harness; link [⁶](https://superwhisper.com/benchmarks) points to Superwhisper's own published multi-dataset benchmarks on separate hardware for additional context.

<details>
<summary><strong>Exact speed-test numbers &amp; technical details (all 4 verified runs)</strong></summary>

- **Paste Latency (`15` counted clips per setup, cold-start warmup excluded):**
  - **Draftr `v1.4.3` (Free Local, AI off):** avg `75 ms` (`74.48 ms`), median `36 ms` (`35.73 ms`), range `16–412 ms` — per-clip avg: Messy `25 ms`, Quick Reply `35 ms`, Tech Jargon `39 ms`, Everyday `39 ms`, Long Brain Dump `235 ms`.
  - **Superwhisper `1.7.7` Free Local (`Whisper Large v3 Turbo`, Vulkan GPU, AI off):** avg `422 ms` (`422.15 ms`), median `318 ms` (`318.45 ms`), range `233–905 ms` (**`5.7×` slower** avg vs. Draftr; cold warmup load `8,968 ms` excluded) — per-clip avg: Messy `270 ms`, Quick Reply `237 ms`, Tech Jargon `317 ms`, Everyday `391 ms`, Long Brain Dump `895 ms`.
  - **Superwhisper `1.7.7` Pro Cloud (`S1-Voice`, AI off):** avg `172 ms` (`172.10 ms`), median `120 ms` (`120.07 ms`), range `45–418 ms` (**`2.3×` slower** avg vs. Draftr) — per-clip avg: Messy `86 ms`, Quick Reply `56 ms`, Tech Jargon `125 ms`, Everyday `187 ms`, Long Brain Dump `406 ms`.
  - **Wispr Flow (Free Cloud AI):** avg `1,408 ms` (`1,408.27 ms`), median `1,398 ms` (`1,398.06 ms`), range `936–2,438 ms` (**`19×` slower** avg vs. Draftr) — per-clip avg: Messy `1,510 ms`, Quick Reply `961 ms`, Tech Jargon `1,446 ms`, Everyday `1,324 ms`, Long Brain Dump `1,800 ms`.
- **Word Error Rate (`include_in_wer`, `717` words) &amp; Jargon (`18` terms):**
  - **Superwhisper Pro Cloud (`S1-Voice`):** `1.3%` WER (**`98.7%` accurate**, `9/717` edits); jargon `9/18` exact / `12/18` normalized; `02_everyday_paragraph` `0.0%` WER; `05_long_brain_dump` `0.0%` WER; `03_messy_speech` (excluded from WER): `0` fillers, `0/3` self-corrections.
  - **Superwhisper Free Local (`Whisper Large v3 Turbo`):** `3.6%` WER (**`96.4%` accurate**, `26/717` edits); jargon `9/18` exact / `9/18` normalized; `02_everyday_paragraph` `5.8%` WER; `05_long_brain_dump` `0.0%` WER; `03_messy_speech`: `6` fillers, `0/3` self-corrections.
  - **Draftr Raw Local:** `3.8%` WER (**`96.2%` accurate**, `27/717` edits); jargon `0/18` exact / `6/18` normalized; `02_everyday_paragraph` `3.8%` WER; `05_long_brain_dump` `0.0%` WER; `03_messy_speech`: `6` fillers, `0/3` self-corrections.
  - **Wispr Flow Free Cloud:** `5.9%` WER (**`94.1%` accurate**, `42/717` edits); jargon `7/18` exact / `12/18` normalized; `02_everyday_paragraph` `4.5%` WER; `05_long_brain_dump` `3.7%` WER; `03_messy_speech`: `0` fillers, `3/3` self-corrections resolved.
- **Clipboard Canary (`15` counted runs per setup, `1.2 s` post-paste check):** Draftr `15/15 (100%)`, Wispr Flow `15/15 (100%)`, Superwhisper Free Local `0/15 (0%)`, Superwhisper Pro Cloud `0/15 (0%)` (default `"clipboardBehaviour": "default"` left dictated text on the clipboard).
- **Memory &amp; Disk Size (Windows binary `1 MiB = 1,024 KB`):**
  - Active post-Prompt-5 median Private Commit RAM: Draftr `497.7 MiB` (`498 MB`), Wispr Flow `921.2 MiB` (`921 MB`), Superwhisper Pro Cloud `1,232.7 MiB` (`1,233 MB`), Superwhisper Free Local `2,911.4 MiB` (`2,911 MB`).
  - On-disk footprint: Draftr `14.94 MiB` (`15 MB`) standalone `Draftr.exe`, `766.1 MiB` (`766 MB`) full offline `dist\Draftr\` folder; Wispr Flow `1,015.8 MiB` (`1,016 MB`) `%LOCALAPPDATA%\WisprFlow`; Superwhisper `161.7 MiB` (`162 MB`) app-only (`%LOCALAPPDATA%\superwhisper`) + `1,549.3 MiB` (`1,549 MB`) `ggml-large-v3-turbo.bin` = `1,711.0 MiB` (`1,711 MB`) local install (`1,912.5 MiB` / `1,912 MB` including `supervocab`).

</details>

**Cited Sources (verified December 1, 2026 — Windows 11 comparison):**
1. Wispr Flow Features & Pricing — <https://wisprflow.ai> and <https://wisprflow.ai/pricing>
2. Wispr Flow Privacy & Data Controls — <https://wisprflow.ai/privacy> and <https://docs.wisprflow.ai>
3. Wispr Flow Notetaker — <https://wisprflow.ai/notetaker>
4. Superwhisper Plans, Voice Models & Windows Docs — <https://superwhisper.com/docs/billing/plans>, <https://superwhisper.com/docs/models/voice>, and <https://superwhisper.com/docs/get-started/windows>
5. Reproducible Local Windows 11 Benchmark Harness — [`tools/benchmark/README.md`](tools/benchmark/README.md), [`tools/benchmark/bench.py`](tools/benchmark/bench.py), and [`tools/benchmark/prompts.json`](tools/benchmark/prompts.json)
6. Superwhisper Official Published Benchmarks *(reference context only — separate datasets/hardware)* — <https://superwhisper.com/benchmarks> and <https://superwhisper.com/docs/models/benchmarks>

### macOS Benchmarks (Apple Silicon M2, 8 GB Unified Memory)

Measured sequentially on **macOS 27.3 (`arm64`, Apple M2 8 GB)** using `/usr/bin/say` 16 kHz mono WAV prompts (short `4.30 s` + technical `13.75 s`, with and without custom vocab `"Draftr, macOS, Qwen3-ASR, Rust, ASR"`), running one model at a time so unified memory did not contend:

| macOS Speech Engine | Cold Load | RAM RSS (Load → After) | Short (`4.30 s`) No-Vocab / +Vocab | Long (`13.75 s`) No-Vocab / +Vocab | Notes |
|---|---:|---:|---:|---:|---|
| **Apple `SpeechAnalyzer`** (`en_US`) | `516 ms` | **10.5 → 12.3 MB** (helper) | **143 ms / 125 ms** | **367 ms / 354 ms** | **3–5× faster than Whisper Turbo** on macOS 26+ |
| **Whisper Large v3 Turbo (Q5_0)** (`-ac 512`, Metal) | `1,165 ms` | `732 → 739 MB` | `496 ms / 806 ms` | `1,015 ms / 995 ms` | `"Qwen3-ASR"` fixed w/ vocab; dropped `"and code"` on long+vocab |
| **Moonshine v2 Medium** (CPU ORT) | `971 ms` | `821 → 977 MB` | `508 ms / 561 ms` | `1,802 ms / 1,684 ms` | `"QUEN3ASR"` / stray `"Yeah"` artifacts |
| **Qwen3-ASR 0.6B** (Accelerate BLAS) | `2,547 ms` | `999 → 2,428 MB` | `3,384 ms` (cold) / `1,070 ms` (warm) | `2,102 ms / 2,169 ms` | **Exact 100% match** on `Draftr`, `macOS`, `Qwen3-ASR`, and full 13.75 s passage |

Sequential **Local AI Cleanup (`llama-server` Metal)** on the same 8 GB M2 (`--n-gpu-layers 99 --flash-attn on --cache-type-k q8_0 --cache-type-v q8_0 --ctx-size 8192 --parallel 1`, Draftr `Style::Clean` prompt + vocab `Draftr, macOS, Qwen3-ASR`):

| Apache-2.0 Model (`Q4_K_M`) | Disk | Metal Load | Warm Infer | RSS (Load → After) | Cleanup Result |
|---|---:|---:|---:|---:|---|
| **Qwen 3.5 2B** (`enable_thinking: false`) | `1,332 MB` | `2.56 s` | **1.40 s** | `1,251 → 1,308 MB` | **Best overall on 8 GB M2**: exact `"Draftr"`, `"macOS"`, `"Qwen3-ASR"`, removed `um`/`uh`/`the the` |
| **IBM Granite 4.0 H-Micro (3B)** | `1,853 MB` | `3.07 s` | `2.70 s` | `2,010 → 2,137 MB` | **Cleanest prose**: removed `like` + all fillers with clean punctuation |
| **Qwen 3 4B** (`enable_thinking: false`) | `2,382 MB` | `5.69 s` | `2.27 s` | `1,114 → 1,126 MB` | Removed fillers cleanly, missed capitalization & vocab |
| **IBM Granite 4.0 H-1B (~1.5B)** | `859 MB` | `1.20 s` | `1.74 s` | `1,019 → 1,111 MB` | Fast load, left conversational fillers (`"um"`, `"uh"`) unedited |
| **Qwen 2.5 1.5B** | `940 MB` | `1.56 s` | `1.11 s` | `1,193 → 1,202 MB` | Fast load, left conversational fillers unedited |

**Recommended M2 setups:** **`Apple SpeechAnalyzer` + `Qwen 3.5 2B`** for fastest everyday dictation + smart cleanup (`~1.3 GB` unified RAM), or **`Qwen3-ASR 0.6B` + `Granite 4.0 H-Micro` / `Qwen 3.5 2B`** when exact technical/jargon spelling matters most.

---

## Your Privacy at a Glance

| What you do | Where it stays | Sent online? |
|---|---|---|
| **Voice typing** | Runs offline on your Windows PC or Mac | **Never** |
| **Meeting notes & recordings** | Recorded and stored locally on your machine | **Never** |
| **Audio & video file transcription** | Transcribed offline on your computer | **Never** |
| **History, shortcuts, drafts & custom words** | Saved privately in `%APPDATA%\Draftr` (Windows) or `~/Library/Application Support/Draftr` (macOS) | **Never** |
| **Ask Screen capture** | Takes one snapshot of your active window only when you press Ask Screen | **Only if you choose a cloud AI provider** (built-in `llama.cpp` & Ollama stay offline) |
| **AI rewrites, writing studio & voices** | Account keys stay in environment/local config and are never written to log files | **Only when you turn on a cloud AI provider with your own key** |

---

## Frequently Asked Questions

### Is Draftr a free offline alternative to Wispr Flow or Superwhisper on Windows?

Yes, Draftr is a free, MIT open-source alternative for Windows 10 and Windows 11. Draftr gives you unlimited offline voice typing, optional filler cleanup, custom words, voice shortcuts, app-aware tone, bot-free meeting notes, and audio file transcription with no account or monthly fee.

### Does Draftr work without an internet connection?

Yes, Draftr works 100% offline right out of the box for voice typing, audio and video file transcription, meeting recording, built-in text cleanup, voice shortcuts, and clipboard protection. Pairing Draftr with free local [Ollama](https://ollama.com/) also keeps AI rewriting, voice editing, and meeting summaries offline.

### What are Draftr's system requirements — does it need a GPU?

No GPU is required; Draftr's built-in English speech engine runs on your CPU on any standard 64-bit Windows 10 or Windows 11 PC. In our Windows 11 test, Draftr used `498 MB` of RAM and `766 MB` of disk space for the full offline folder.

### How is Draftr different from Windows built-in Voice Typing (Win+H) or Dragon?

Draftr is free, MIT open source, and 100% offline, whereas Windows `Win+H` uses Microsoft's cloud speech service by default and Dragon is paid commercial software. Unlike `Win+H`, Draftr also includes bot-free meeting recording, saved audio file transcription, clipboard restoration, and Ask Screen.

### Which Windows apps does Draftr work in?

Draftr works anywhere you can type on 64-bit Windows 10 and Windows 11, including web browsers, Gmail, Outlook, Slack, Discord, Microsoft Word, Notion, VS Code, and terminals. Hold your shortcut key, speak, and Draftr pastes cleanly without erasing what is already on your clipboard.

### What audio and video files can Draftr transcribe?

Draftr transcribes saved `.wav`, `.mp3`, `.m4a`, `.mp4`, `.flac`, `.wma`, and `.aac` files completely offline on your Windows PC. Just drag and drop a recording onto the Dictate screen to turn it into text you can copy, polish in the writing studio, or save as a meeting note.

### Can Draftr take notes for Zoom, Teams, or Discord meetings without a bot?

Yes, Draftr records your microphone and your PC's call audio together locally in the **Meetings** tab without inviting any visible bot into your call. Draftr creates speaker-labeled transcripts (`System`, `Speaker 1–4`), crash-safe backups, and optional summaries and action items on your computer.

### Does Draftr erase what is already on my clipboard?

No, Draftr saves your existing clipboard item before pasting your spoken text and restores it right afterward (`15/15` verified in our Windows 11 test). If another program ever blocks automatic pasting, Draftr keeps your dictated text ready for one-click recovery.

### How does Ask Screen work, and does it watch my screen in the background?

No background watching ever happens in Draftr. Only when you press your **Ask screen** shortcut key or button does Draftr capture a single image of your active window in memory and answer your spoken question using local Ollama vision or your chosen AI (`Esc` stops speech playback anytime).

### Does Draftr work on Mac, iPhone, or Android?

- **Windows 10 / 11 (`64-bit`):** Full stable release on `main` (`15 MB` app executable, `498 MB` RAM in our Windows 11 test).
- **macOS (Apple Silicon):** Native Rust port on **`macos-native`** with `Apple SpeechAnalyzer` (macOS 26+), Metal `whisper.cpp`, `Qwen3-ASR 0.6B`, `Moonshine v2 Medium`, and built-in Metal GGUF cleanup (`~/Library/Application Support/Draftr`).
- **iPhone & Android:** Not supported.

### Is Draftr safe to install and update?

Yes, Draftr is completely open source under the MIT License and checked by an automated test suite. On Windows, built-in one-click updates in **Settings → System** are verified with `Ed25519` + `SHA-256` before installing while keeping your history, custom words, and drafts intact; on macOS, update directly by pulling and rebuilding **`macos-native`**.

---

## Keyboard Shortcuts

| Shortcut | Windows | macOS |
|---|---|---|
| Start / finish voice typing | `Right Ctrl` *(customizable + Xbox controller)* | Configured hotkey *(customizable keyboard binding)* |
| Cancel / close panel / stop TTS | `Esc` | `Esc` |
| Command Mode / Ask Screen | Custom hotkeys | Custom Command Mode key |
| Switch tabs (*Dictate, Prompt Lab, Meetings, History, Settings*) | `Ctrl+1` … `Ctrl+5` | `Ctrl+1` … `Ctrl+5` |
| Paste / Copy into target app | `Ctrl+V` / `Ctrl+C` | `Cmd+V` / `Cmd+C` |
| Quick Action Menu / Search | `Ctrl+K` / `Ctrl+F` | `Ctrl+K` / `Ctrl+F` |
| Paste active Prompt Lab draft | `Ctrl+Enter` | `Ctrl+Enter` |

---

## For Developers (Build from Source)

<details>
<summary><strong>Technical details &amp; Rust build instructions (Windows MSVC &amp; macOS Apple Silicon)</strong></summary>

Draftr is a pure-Rust desktop app and core engine (`draftr`, `draftr-cli`, `draftr-sign` crates, with zero WebView2, Electron, Node.js, or Python runtime dependencies).

### Windows (MSVC + Windows 10/11 SDK)

Uses the bundled native speech runtime (`transcribe.dll 0.4.2` + `parakeet-unified-en-0.6b-Q8_0.gguf`, or optional `whisper.cpp`), WASAPI loopback meeting capture, SMTC media auto-pause, delayed-render clipboard restoration, and `Ed25519` + `SHA-256` signed updates.

1. Install **[Rust stable (MSVC)](https://rustup.rs/)** and the **Windows 10/11 SDK** (`rc.exe`).
2. Clone, test, and build:

```powershell
git clone https://github.com/Sczitzo/draftr.git
cd draftr

# Run the full Rust test suite
cargo test --locked

# Build optimized release binary
cargo build --release --locked
```

3. Optional packaging & verification checks:

```powershell
# Assemble portable dist\Draftr\ bundle + signed update manifest
.\package.bat

# Verify mechanics parity and headless UI smoke check
python tools/check_mechanics.py
.\dist\Draftr\Draftr.exe --ui-check .\temp-ui-check
```

### macOS (Apple Silicon arm64 — `macos-native`)

Uses CoreGraphics / ApplicationServices FFI (`src/macos_input.rs`), Homebrew Metal `whisper-server` / `llama-server`, `/usr/bin/say` TTS (`src/tts.rs`), and optional native helpers for Apple `SpeechAnalyzer` (`tools/macos/draftr_apple_speech.swift`), `Qwen3-ASR 0.6B` (`tools/macos/qwen3-asr/build.sh`), and `Moonshine v2 Medium`.

```zsh
git clone -b macos-native https://github.com/Sczitzo/draftr.git
cd draftr

# Run the full Rust test suite
cargo test --locked

# Build optimized macOS binary
cargo build --release --locked --bin draftr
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
