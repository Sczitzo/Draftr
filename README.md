# Draftr — Free Offline Voice Dictation, Bot-Free Meeting Notes & Local AI Memory for Windows and Mac

Draftr is a free, MIT open-source, 100% pure-Rust desktop app (no Electron, WebView, Python, or Node.js) for 64-bit Windows 10/11 and Apple Silicon macOS (14.2+). Hold a key for offline voice dictation (voice-to-text / speech-to-text) in any app, transcribe audio files locally, record bot-free meeting notes, and query your meetings, notes, and tasks straight from your AI agent via local MCP or CLI without copy-pasting. Windows `v1.32.0` bundles offline **Cohere Transcribe 2.0 Nano** (`503 MiB`, `Apache-2.0`, 14 languages), which scored **1.26% WER** in our short test with sharp punctuation at **21× real time** on CPU (**107× real time** on Vulkan GPU), and adds 1-click `Parakeet 0.6B` for words that appear while you speak.

[![CI](https://github.com/Sczitzo/draftr/actions/workflows/ci.yml/badge.svg)](https://github.com/Sczitzo/draftr/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/Sczitzo/draftr)](https://github.com/Sczitzo/draftr/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Windows](https://img.shields.io/badge/Windows-10%2F11%20x64-0078D6.svg)](#windows-download)
[![macOS](https://img.shields.io/badge/macOS-14.2%2B%20Apple%20Silicon-111111.svg)](#macos-download-apple-silicon)

**[Download for Windows](https://github.com/Sczitzo/Draftr/releases/download/v1.32.0/Draftr-v1.32.0-windows-x64.zip)** · **[Download for Mac](https://github.com/Sczitzo/Draftr/releases/download/v1.32.0/Draftr-v1.32.0-macos-arm64.dmg)** · [Release notes and SHA-256 checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0)

**Windows 10/11 x64:** 516 MB portable ZIP, with offline speech in 14 languages included. There is also a [small Windows download](https://github.com/Sczitzo/Draftr/releases/download/v1.32.0/Draftr-v1.32.0-windows-x64-small.zip) (36 MB) without a speech model. It offers to get one for your language when you first open it. **Mac:** 19.0 MB DMG for Apple Silicon on macOS 14.2+, with speech model setup after launch.

**New in Windows v1.32.0:** If your speech model doesn't start, Settings has a **Repair** button. It checks the model's file, and downloads it again only if it is damaged. If you choose **Not now** in the speech setup, it no longer opens again each time Draftr starts. **Check for missing words** no longer shows up just because a fan or other steady noise kept running. [All changes](CHANGELOG.md)

**New in Mac v1.32.0:** Draftr for Mac is now signed with its own key, so later updates keep your permissions. The key is new, so you have to allow Draftr once more after this update. Draftr also tells you when macOS is blocking your talk key, pasting or the microphone, with a button that opens the right page in System Settings.

**Added in Windows v1.31.2:** Tighten keeps "like" when it is a real word, so "I like it" no longer becomes "I it". AI cleanup no longer adds an emoji or a code block you didn't say. Writing-model test scores say when they are incomplete, not comparable or tied. In Command deck and The Line, words in Prompt Lab's Before and After view are no longer pulled apart. **Added in Windows v1.31.0 and v1.31.1:** AI cleanup keeps "er" in German and Dutch, where it is a word. A new first launch asks which language you speak, gets a speech model that knows it if you need one, and lets you try your voice. If the connection drops, model downloads carry on from what was saved. There is a small download without a speech model, and GitHub now builds the Windows files from the public source code. When the speech language is Japanese, Chinese or Korean, Draftr's own windows show your words instead of empty boxes.

**Added in Windows v1.29.1:** **Prompt Lab** no longer throws away a good rewrite because it moved or reworded one of your rules. The AI that scores the rewrite checks those rules instead, in the same step, so there is no extra AI call. Rewrites that plainly break a rule are still refused. **Refine** and **Rewrite from scratch** now look for real gaps, such as what to do when a step fails.

**Added in Windows v1.29.0:** Every page is now drawn for the two newer styles, **Command deck** and **The Line**, from **Home**, which shows your words in large text while you talk, to **Settings**. If you prefer the pages you had, open **Settings → Look → Style** and set **Pages** to **Classic**. These styles now make a sound only for your microphone, your text and errors, not for clicks or page changes. **Original** stays the default and works as before.

**Added in Windows v1.28.0:** Two new styles, **Command deck** and **The Line**, each with its own character, floating bar, day and night colors, and a Home that shows your week and quick switches. Meeting summaries and action items read the whole transcript, a recording continues when you change headphones or speakers, and you can dictate while a summary is being written. **Ask Screen** with Gemini Live sends the picture and your voice only after you finish asking. OpenAI users move to `gpt-6.1-terra`, because OpenAI switched off the older default.

**Added in Windows v1.27.3:** Upgraded the bundled Windows speech runtime to **`transcribe.cpp v0.6.0`** (with automatic post-update sync for existing installs, custom Dictionary priority vocabulary boosting, GPU→CPU failover, and 3 optional in-app speech model downloads: **Parakeet Ultra 0.6B**, **Cohere Transcribe 2.0 Nano**, and **Qwen3-ASR 1.7B**), plus a redesigned **list-first Dictionary & Snippets workbench** (with inline Preset pack Undo and local repeated-phrase snippet suggestions) and a focus-restoring **Quick Snippet Launcher** accessible from the Lantern Action Pill, system tray, and Command Palette.

**Added in Windows v1.27.2 / v1.27.1:** 8 blind-calibrated **Tactile 3D Studio themes** (4 Dark + 4 Light) with GPU-cached procedural textures, subtle studio backdrop art, and a dedicated **High contrast** accessibility switch in **App Preferences → Look & Mode** — building on **v1.27.1** single-key dictation gestures (**Right Ctrl** hold/double-tap/Esc) and the triple-press non-focus-stealing **Lantern Voice & Action Pill** (`Polish`, `Concise`, `Bullets`, non-destructive **Safe Reply Review**, `Ask`, and voice edits with Windows Terminal `Ctrl+C` protection).

**Added in Windows v1.27.0:** Start dictating sooner while Vulkan GPU speech warms up (the CPU standby closes automatically once GPU is ready), refine prompts in **Prompt Lab** with source-aware scoring that preserves exploratory intent and permissions, browse the offline **Dictionary & Snippets Presets** library, protect newer clipboard copies before pasting, and keep Meetings, Scratchpad, Tasks, privacy settings, and companion updates safe across interruptions. Missed-paste recovery and clipboard resolution remain directly in the Lantern.

You can also review an assistant’s proposed task changes across several meetings in one place. [See how meeting approvals work](#query-meetings--notes-from-your-ai-agent-cli--mcp).

[Windows setup](#windows-download) · [Mac setup](#macos-download-apple-silicon) · [Official website](https://sczitzo.github.io/Draftr/) · [FAQ](https://sczitzo.github.io/Draftr/faq.html) · [About](https://sczitzo.github.io/Draftr/about.html)

## Watch Draftr in action

Watch how Draftr turns a spoken correction into clean text and helps you find an action item from saved meeting notes. The meeting example is dramatized.

[![Watch the Draftr trailer on YouTube](docs/images/readme/v23-trailer.webp)](https://www.youtube.com/shorts/MZ8qQzKOZck)

<details>
<summary>See the silent feature tour</summary>

![Draftr 22-second silent demo showing Uncut 1.0x Live Mic, Clean Dictation with Self-Correction, bot-free Zoom meeting recording, Synced Tasks Panel, and local CLI query.](docs/images/readme/draftr-v1.24.1-demo.gif)

[Watch the higher-quality MP4](docs/images/readme/draftr-v1.24.1-demo-web.mp4)

</details>

## Table of Contents

- [Why Draftr Is Useful in Daily Work](#why-draftr-is-useful-in-daily-work)
- [Quickstart](#quickstart)
- [Benchmarks](#benchmarks)
- [Compare Offline Voice Dictation Alternatives (Wispr Flow, Superwhisper & Open-Source Peers)](#compare-alternatives)
- [Query Meetings & Notes from Your AI Agent (CLI & MCP)](#query-meetings--notes-from-your-ai-agent-cli--mcp)
- [Architecture & Repository Structure](#architecture--repository-structure)
- [Feature Tour](#feature-tour)
- [Limitations and Privacy](#limitations-and-privacy)
- [Build from Source & Contributing](#build-from-source--contributing)
- [Credit and Voluntary Support](#credit-and-voluntary-support)

---

## Why Draftr Is Useful in Daily Work

Most voice tools stop at turning speech into a raw text dump. Draftr keeps your spoken words, meeting transcripts, notes, and tasks locally on your Windows PC or Apple Silicon Mac so you spend less time typing, cleaning up, or copy-pasting between apps:

| Everyday job | How Draftr saves real friction |
| --- | --- |
| **Consult your AI about meetings & notes with zero copy-pasting** | Record a call and jot notes in **Live Notepad** or **Scratchpad**, then ask **Claude Desktop**, **Cursor**, **Antigravity**, **VS Code**, **Codex**, or **Claude Code** directly — *"What did we decide about onboarding pricing across calls, what did I write in my notes, and what tasks are still open?"* Works over local **MCP** (*Model Context Protocol*, `Draftr.exe mcp` / `draftr mcp`) or the bundled CLI (`draftr-cli.exe` / `draftr-cli`) even when the Draftr window is closed. |
| **Take meeting notes without inviting a bot** | Captures your microphone and system audio locally (Windows WASAPI or macOS 14.2+ CoreAudio Process Tap) so no *"Notetaker Bot"* joins Zoom, Teams, or Meet. Pairs your own **Live Notepad** notes with grouped speaker turns and synced **Tasks**. |
| **Speak messy first drafts, paste clean sentences in ~0.36–0.50 s** | Hold **Right Ctrl** (Windows) or **Right Option (`⌥`)** (macOS) in any app, pause or correct yourself mid-thought (*"text Jose at 3 PM — uh, actually, that's Sarah at 4 PM"*), and paste clean text in **363 ms** (plain CPU) to **502 ms** (Built-in local GPU AI on Windows) — measured with `Parakeet 0.6B`, now a 1-click download. The included **Cohere Transcribe 2.0 Nano** scored **1.26% WER** with automatic sentence punctuation. Both keep your previous clipboard intact. |
| **Edit text anywhere & ground coding prompts in real files** | Highlight text in any Windows or macOS app and speak an edit (**Command Mode**), ask about the active window (**Ask Screen**, Windows), or attach a local `.gitignore`-safe repo in **Prompt Lab** (with secret scrubbing) to score and refine prompts against real code. |

---

## Quickstart

### Prerequisites

- **Windows runtime.** If Draftr fails to start with error `0xc0000135` or Windows reports a missing `MSVCP140.dll`, `VCRUNTIME140.dll` or `VCRUNTIME140_1.dll`, install [Microsoft’s Visual C++ v14 Redistributable for x64](https://aka.ms/vc14/vc_redist.x64.exe) and reopen Draftr. For an offline PC, save the installer before disconnecting. Draftr does not install this prerequisite or include it in app updates. [Microsoft’s download guide](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170)

- **CPU & RAM (offline English & multilingual dictation):** 64-bit Windows 10 or 11 (x64) or **Apple Silicon macOS 14.2 Sonoma+** (`arm64` — M1/M2/M3/M4) and a microphone. On Windows, the bundled `Cohere Transcribe 2.0 Nano` (`503 MiB`, `Apache-2.0`, 14 languages, `~549 MiB` GPU VRAM or `0 MB` VRAM / `27 MiB` Private Commit / `541 MiB` RSS on CPU) and optional 1-click `Parakeet 0.6B` (English, `~718 MiB` GPU VRAM or `0 MB` VRAM / `350 MiB` Private Commit on CPU) try Vulkan GPU automatically and fall back to CPU if the GPU is unavailable or fails. Set `DRAFTR_SPEECH_GPU=0` before starting Draftr to force CPU-only recognition. On Apple Silicon Mac, Draftr runs native Metal-accelerated Whisper (or Apple SpeechAnalyzer on macOS 26+) and caps CPU fallback threads to Apple Performance cores for `8 GB+` unified-memory Macs. **8 GB+ system RAM** is recommended; latency on older 4-core Windows laptops has not been benchmarked. No dedicated GPU, account, API key, Python, or Node.js is required.
- **Disk space:** On Windows, allow **2 GB free** on the same drive to download (`516 MB`) and extract (`625 MB`) the ZIP. On macOS, `Draftr-v1.32.0-macos-arm64.dmg` is **19.0 MB** plus whichever offline speech model you choose in **App Preferences → Shortcuts & Engines** (for example, `Whisper Small.en` ~190 MB or `Large v3 Turbo` ~574 MB). Leave extra room for recordings and any optional local AI models you download.
- **Optional Built-in Local AI cleanup (GPU & automatic fallback):** Downloadable in one click inside **App Preferences → Shortcuts & Engines**, built-in `llama-server` runs on Vulkan GPUs (Windows) or Apple Metal GPUs (macOS) (`0 MB` startup VRAM; unloads back to `0 MB` after 3 minutes idle or when a fullscreen 3D game runs on Windows) with Apache-2.0 models including:
  - **Qwen 2.5 1.5B (`Q4_K_M`)** — `986 MB` disk, `~1.5 GB` VRAM *(fast default; fits 4 GB GPUs and 8 GB Apple Silicon Macs)*
  - **Qwen 3 4B (`Q4_K_M`)** — `2.5 GB` disk, `~3.3 GB` VRAM *(balanced; suited for 6–8 GB+ GPUs)*
  - **Qwen 2.5 7B (`Q4_K_M`)** — `4.7 GB` disk, `~5.4 GB` VRAM *(heavy; complex rewrites and long transcripts)*
  - Optional Ollama catalog models in the [model catalog](src/models.rs) add about `2.0–6.6 GB` each. If GPU acceleration cannot start, Draftr automatically falls back to CPU (`--n-gpu-layers 0`) and caps live dictation cleanup at **15 seconds**, falling back to instant deterministic filler and self-correction cleanup so dictation never stalls.
- **Building from source (contributors):** On Windows, Rust MSVC toolchain (`stable-x86_64-pc-windows-msvc`) and Windows 10/11 SDK. On macOS Apple Silicon, Rust `aarch64-apple-darwin`, Xcode Command Line Tools, and CMake.

> **Platform note:** Draftr is a native pure-Rust desktop application (`eframe` + Win32/WASAPI on Windows; `eframe` + AppKit/CoreAudio/Metal on Apple Silicon macOS), so it runs directly on Windows or macOS rather than inside Linux browser sandboxes such as GitHub Codespaces or Gitpod.

<details>
<summary>Verify your v1.32.0 download before opening it</summary>

Run the command for your platform in the folder where you saved the download. If verification fails, stop and leave the file unopened.

**Windows PowerShell**

```powershell
$zip = ".\Draftr-v1.32.0-windows-x64.zip"
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256 -ErrorAction Stop).Hash -ne "643A6811C89A145363502934E9D4FF0D0B875FF408CF17CA91542684A090192F") { throw "SHA-256 mismatch" }
```

**macOS Terminal**

```sh
echo "186dce339264205ffe30c352e0faf3e43bbddb8f4370d6f195394954ebdaacd1  Draftr-v1.32.0-macos-arm64.dmg" | shasum -a 256 -c -
```

</details>

### Windows download

Download the Windows ZIP from [v1.32.0](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0). Compare its SHA-256 against the checksum on that release page, extract the full ZIP to a new folder of your choice, then open `Draftr.exe` from that folder. Keep the model and runtime files alongside it. For the small download, extract all 24 files (97 MB). Its SHA-256 is `BB5CF0F93E7B4EA9E0D7CD88E901CECE9E78FF6AD79DF9185ED503370F05AC05`.

- **First launch & Windows SmartScreen:** The desktop executable is not Windows code-signed, so SmartScreen may warn about an unrecognized app. Verify the ZIP against the [published SHA-256](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0) first. Do not disable Windows protection or override a malware detection. Normal in-app updates (~39.7 MB) verify SHA-256 and Ed25519 signatures before replacing binaries. See the [Code signing policy](CODE_SIGNING.md).

| Inside the v1.32.0 Windows ZIP | Extracted size |
| --- | ---: |
| Speech model (14 languages) | 527.8 MB |
| Desktop app (`Draftr.exe`) | 35.7 MB |
| Command-line app (`draftr-cli.exe`) | 4.0 MB |
| Speech runtime, setup files and documentation | 57.4 MB |
| **Total for all 26 files** | **624.8 MB** |

The desktop app needs the model and runtime alongside it. Normal in-app updates download only the updated executables (~39.7 MB) and keep your local speech model (upgrading the local `transcribe.cpp` speech runtime automatically to `v0.6.0` on relaunch). [Exact sizes and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0)

#### Portable lifecycle, system tray & shortcuts

- **Portable app + `%APPDATA%\Draftr` user data:** `Draftr.exe`, `draftr-cli.exe`, and the `527.8 MB` speech model run portably from the extracted folder, while settings, history, dictionary, notes, and optional downloaded models live in `%APPDATA%\Draftr` (with optional `whisper-cpp` runtimes in `%APPDATA%\Draftr\runtimes` and `llama-cpp` runtimes in `%LOCALAPPDATA%\Draftr\runtimes`), so updates keep your workspace intact.
- **System tray & Windows startup:** Clicking the window close button (`×`) hides Draftr to the system tray (right-click the tray icon and choose **Quit** to exit completely). Enable **Start minimized to tray** in **App Preferences → Look & Mode**. Draftr never writes silent Windows registry auto-run entries; to launch at login, drop a shortcut to `Draftr.exe` into `shell:startup`.
- **`Right Ctrl` & VirtualBox/VMware shortcuts:** Default `Right Ctrl` uses a non-blocking observer that cancels recording immediately if you press another key chord (`Ctrl+C`, etc.). If `Right Ctrl` is your VirtualBox/VMware Host key or a terminal shortcut, rebind dictation in **App Preferences → Shortcuts & Engines** to a chord (`Ctrl + Left`), mouse button, or Xbox-compatible controller.

#### Remove Draftr from Windows

1. If you saved cloud AI keys in Draftr, clear them in its settings. Skip this if another app uses the same keys, because they are shared.
2. If you turned on `draftr://` links, choose **Unregister draftr:// protocol** in the Integrations settings. In the Command deck and The Line styles, turn off **Open draftr:// links** under Connections.
3. If you set up live dictation in text fields, open its setting and choose **Remove setup** (**Remove it** in the Command deck and The Line styles).
4. Right-click the Draftr tray icon and choose **Quit**. If you did step 3, restart Windows now.
5. Delete the folder you extracted, and any startup shortcut you made.
6. To erase your notes, history, settings and downloaded models too, delete `%APPDATA%\Draftr` and `%LOCALAPPDATA%\Draftr`. This cannot be undone.

### macOS download (Apple Silicon)

Download [`Draftr-v1.32.0-macos-arm64.dmg`](https://github.com/Sczitzo/Draftr/releases/download/v1.32.0/Draftr-v1.32.0-macos-arm64.dmg) (**19.0 MB** · macOS 14.2 Sonoma or newer on Apple Silicon M1/M2/M3/M4) from [Draftr v1.32.0](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0). Drag `Draftr.app` into **Applications**.

- **Inside `Draftr.app`:** Pure-Rust desktop app (`draftr`), Metal-accelerated `draftr-whisper-worker`, bundled `draftr-cli`, and Apple `SpeechAnalyzer` helper (`draftr-apple-speech` on macOS 26+). A single-instance `.instance.lock` prevents duplicate local AI loads on 8 GB unified-memory Macs.
- **First launch & macOS Gatekeeper:** The app is signed with Draftr's own key, not an Apple Developer ID, and Apple hasn't notarized it. macOS may block it on first open. Verify the DMG checksum first and review [Apple’s guidance on unidentified developers](https://support.apple.com/en-us/102445) before deciding whether to allow the app. A malware warning is not a routine first-launch prompt.
- **Upgrading from an older Mac version:** quit Draftr with `Cmd+Q`, then replace the app in **Applications**. Coming from v1.31.2 or older, you have to allow Draftr once more, because v1.32.0 is the first version signed with Draftr's own key. Under **System Settings → Privacy & Security**, remove Draftr with **−** and add it again with **+** on two pages: **Input Monitoring** and **Accessibility** (called **Device Control and Data Access** on macOS 27.0 to 27.2, and **System & App Protection Override** from 27.3). Do this even if the switch looks on. macOS may ask for the microphone again too. Later updates signed with the same key keep your permissions. Your notes, history and settings stay.
- **macOS permissions & first dictation:** Grant **Microphone** and the talk key permission, which is **Accessibility** (called **Device Control and Data Access** on macOS 27.0 to 27.2, and **System & App Protection Override** from 27.3). It covers the global **Right Option `⌥`** shortcut and `Cmd+V` pasting. From macOS 27.3, choose **+**, add Draftr, and pick **Override System Protections**. If your talk key stays off, open **Input Monitoring** too: remove Draftr with **−**, even if its switch is on, then add it again. macOS also prompts once for **System Audio Recording** when you start a Meeting, to capture call audio. Open **App Preferences → Shortcuts & Engines** to download an offline Whisper model (such as **Whisper Small.en** or **Large v3 Turbo**, accelerated on Apple Metal GPU) or select **Apple SpeechAnalyzer** on macOS 26+. Closing the window keeps Draftr in your Menu Bar (`Cmd+Q` quits completely); user data stays in `~/Library/Application Support/Draftr`.

<details>
<summary>Advanced: verify your download manually</summary>

Run the matching command in the folder containing your download. Compare the output with the SHA-256 for that exact filename on the [v1.32.0 release page](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0). If it does not match, stop. These commands only read the file; they do not install or launch anything.

**Windows (PowerShell)**

```powershell
Get-FileHash .\Draftr-v1.32.0-windows-x64.zip -Algorithm SHA256
```

**Mac (Terminal)**

```sh
shasum -a 256 Draftr-v1.32.0-macos-arm64.dmg
```

A matching checksum confirms file integrity, not publisher identity. For network and update behavior, see [Security](SECURITY.md).

</details>

### Choose a speech model (Windows)

Draftr works with the speech model it comes with. You can download others for free in **App Preferences → Shortcuts & Engines** (called **Speech and AI** in the Command deck and The Line styles). They run on your PC.

| If you want | Use | Download | License |
| --- | --- | ---: | --- |
| To see words while you speak, in English | Parakeet Unified 0.6B | 698 MB | NVIDIA Open Model License |
| One of 14 languages, or a smaller file | Cohere Transcribe 2.0 Nano | 503 MB | Apache 2.0 |
| Russian or another European language | Parakeet Ultra 0.6B | 706 MB | CC BY 4.0 |
| Hindi, or fewer mistakes in Chinese | Qwen3-ASR 1.7B, slower | 1,447 MB | Apache 2.0 |
| Turkish, or one of 99 languages | Whisper Large v3 Turbo, slower | 574 MB | MIT |

**Why is Parakeet a separate download?** Up to version 1.29.1, Parakeet came with the Windows download. Cohere does now. Parakeet is just as accurate in English, but NVIDIA's license isn't an open source license, and we want everything inside the Draftr download to be open source. You can still add Parakeet with one click, and updating inside Draftr keeps the model you have.

Draftr also compares these models for your language, using public test scores that come with the app.

### Try it

1. Open **Notepad** / **Notes** (or any text box), hold **Right Ctrl** (Windows) or **Right Option (`⌥`)** (macOS), and say: *"This is my first dictation."* Release the key to paste.
2. **Pre-populated out-of-the-box tools:**
   - **Bundled speech model:** Speech recognition in 14 languages, 12 of them in Draftr's language menu (`Cohere Transcribe 2.0 Nano`), works offline with automatic GPU selection and CPU fallback.
   - **Voice test monitor:** Click the microphone on **Home** to run a local voice test without leaving Draftr (choose **Finish** to save the test in History or **Discard** to cancel it). To dictate into another app, hold your global hotkey (`Right Ctrl`) while focused in that app.
   - **Sample drafts & CLI fixtures:** Click **Try sample** in **Writing → Rewrite text** or **Try a sample prompt** in **Writing → Prompt Lab** to test formatting and rewrites immediately, or run [`examples/`](examples/README.md) from a Git checkout against sample JSON/JSONL data.

---

## Benchmarks

### Windows 11 speech model benchmark: Parakeet 0.6B vs. Cohere Transcribe 2.0 Nano (v1.27.3, December 22, 2026)

Measured on **Windows 11** (`Intel Core i5-14400F` 6P+4E, `32 GB` RAM, `8 GB RTX 4060`) using Draftr `v1.27.3`'s isolated `--speech-worker` (`transcribe.cpp v0.6.0`) across the 6 synthetic 16 kHz WAV benchmark clips (**101.81 s** scored audio, **239** scored reference words; **5 warm runs** after 1 cold run per default configuration, **3 warm runs** for Dictionary vocabulary boosting; no LLM cleanup).

| Speech model & size | Device | Warm ready | 101.81 s batch | Speed | 5.2 s quick reply | Word error rate | Trailing periods | Private RAM | Working Set RSS | GPU VRAM delta |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **Cohere Transcribe 2.0 Nano (`Q8_0`, 503 MiB, 14 langs)** | **CPU (`8t`)** | **97.7 ms** | **4.84 s** | **21.05× RT** | **245.5 ms** | **1.26%** (`3/239`) | **4/4** | **27.0 MiB** | **540.6 MiB** | `0 MiB` |
| **Parakeet Unified 0.6B (`Q8_0`, 698 MiB, EN)** | **CPU (`8t`)** | 264.4 ms | 6.18 s | 16.47× RT | 304.2 ms | 3.77% (`9/239`) | 2/4 | 350.0 MiB | 1,057.5 MiB | `0 MiB` |
| **Cohere Transcribe 2.0 Nano (`Q8_0`, 503 MiB, 14 langs)** | **Vulkan GPU** | **697.4 ms** | 0.95 s | 107.30× RT | **62.5 ms** | **1.26%** (`3/239`) | **4/4** | **846.7 MiB** | **104.0 MiB** | **549 MiB** |
| **Parakeet Unified 0.6B (`Q8_0`, 698 MiB, EN)** | **Vulkan GPU** | 803.3 ms | **0.87 s** | **116.46× RT** | 67.4 ms | 3.77% (`9/239`) | 2/4 | 958.0 MiB | 123.5 MiB | 718 MiB |
| **Parakeet Unified 0.6B + Dictionary Vocab (`v0.6.0`)** | **Vulkan GPU** | 787.4 ms | 0.92 s | 111.10× RT | 65.2 ms | 2.09% (`5/239`) | 2/4 | 957.3 MiB | 125.0 MiB | 708 MiB |

**Which offline speech model should I pick on Windows?**
- **Keep the bundled Cohere Transcribe 2.0 Nano (`Q8_0`)** when you want zero extra downloads out of the box, for the lowest word error rate (**1.26% WER** zero-shot — nearly 3× fewer errors than unboosted Parakeet, getting `Cargo.toml`, `RTX 4060`, `SteelSeries GG`, and `4 pm` right automatically), **4/4** trailing sentence periods, **2.7× faster CPU load** (`97.7 ms`), **1.28× faster CPU throughput**, **23.5% less GPU VRAM** (`549 MiB` vs `718 MiB`), and **14 languages** (`Apache-2.0`). This is our own short test of 239 words. In [much larger public tests](https://github.com/handy-computer/transcribe.cpp/tree/main/catalog), the two make about the same number of mistakes. Note: Cohere Nano runs non-streaming (`speculative_tail: false`), committing `15–18 s` pause segments during long takes and decoding the active utterance on key release (`62.5 ms` GPU / `245.5 ms` CPU for a 5.2 s reply; `104.2 ms` GPU / `503.1 ms` CPU median across all 5 clips).
- **Add Parakeet Unified English 0.6B (1-click download in App Preferences → Shortcuts & Engines)** when you want live mid-sentence streaming words while holding the shortcut (`speculative_tail: true`, reducing post-release decode to `0 ms` when you pause `350 ms` before releasing), or `v0.6.0` Dictionary priority phrase boosting (`3.77% → 2.09% WER` on jargon).
- **Download Parakeet Ultra 0.6B, Qwen3-ASR 1.7B, or Whisper** when you need `25–99+` languages (Parakeet Ultra covers 25 European languages; Qwen3-ASR 1.7B covers 30+ and auto-unloads VRAM when idle; Whisper covers 99+).

*Method & memory notes:* On CPU, `transcribe.cpp v0.6.0` memory-maps `cohere-transcribe-2.0-nano-Q8_0.gguf` as file-backed shared pages (`27.0 MiB` Private Commit / `540.6 MiB` Working Set RSS vs `350.0 / 1,057.5 MiB` for Parakeet). On the very first launch after a GPU driver or runtime update, one-time Vulkan shader compilation adds multi-second overhead (while Draftr's CPU standby keeps dictation usable); once cached, warm GPU startup is `697.4 ms` (Cohere) / `803.3 ms` (Parakeet). These isolated worker tests measure speech recognition only on synthetic Windows TTS clips (see the human-mic and desktop stopwatch runs below for full paste latency). [Full v1.27.3 speech model report, 6-thread CPU data & checksums](tools/benchmark/v1.27.3-speech-models.md) · [Reproduce with `worker_bench.py`](tools/benchmark/README.md)

### Live microphone warm latency & local AI cleanup (v1.23.1, December 14, 2026)

Measured on Windows 11 (Intel Core i5-14400F, 32 GB RAM, 8 GB RTX 4060) across **10 unique live spoken sentences** (5 Plain Dictation, 5 messy sentences with vocal fillers and spoken self-corrections, after 1 warm-up take per mode) with live preview on and zero screen recorders running during the timed session. Latency measures physical shortcut key release to pasted text confirmed in the target editor.

| Live dictation mode (warm) | Mean | Median | Range | Delivered |
| --- | ---: | ---: | ---: | ---: |
| **Plain Dictation** (`Parakeet 0.6B` on CPU, `Ctrl + Left`) | **362 ms** | **363 ms** | 277–411 ms | 5/5 |
| **Clean Dictation + Self-Correction** (`Parakeet 0.6B` CPU + Built-in `Qwen3-4B Q4_K_M` Vulkan GPU, `Tighten`, `Ctrl + Down`) | **503 ms** | **502 ms** | 358–674 ms | 5/5 |

**Cold start vs. warm latency:**
- **Speech (`Parakeet 0.6B` on CPU, bundled up to v1.29.1):** Warms automatically when Draftr launches in **~1.1 s cold** (`1,070 ms` on first process spawn; `0.27–0.29 s` when Windows file cache is warm), so your first dictation is ready by the time you switch apps.
- **Built-in AI (`Qwen3-4B` on Vulkan GPU):** Stays at `0 MB` idle startup VRAM until first AI use. A cold first-use load takes about `4.3 s` to map weights into VRAM (or falls back to deterministic filler removal if you release early), after which warm takes run at the sub-second speeds above and unload back to `0 MB` after 3 minutes idle or during fullscreen 3D games.

**422 ms Plain Dictation (`Parakeet 0.6B` offline CPU, uncut 1.0× live microphone capture):**

![Draftr uncut 1.0x live microphone capture showing Ctrl + Left release pasting offline CPU speech into a target editor in 422 ms.](docs/images/readme/proof-plain-speed.gif)

**545 ms Clean Dictation & Self-Correction (Built-in `Qwen3-4B` local AI, uncut 1.0× live microphone capture):**

![Draftr uncut 1.0x live microphone capture showing Built-in Qwen3-4B local AI stripping fillers and resolving a spoken self-correction in 545 ms.](docs/images/readme/proof-clean-self-correction.gif)

### Synthetic virtual-microphone benchmark (v1.20.1, December 11, 2026)

*Why `34 ms` here differs from `363 ms` above:* Draftr transcribes while you speak. This automated stopwatch held **Right Ctrl** for `350 ms` *after* audio playback ended before releasing, whereas the `v1.23.1` live-microphone test (`363 ms` median) measures natural human key release right after finishing a sentence.

**Draftr v1.20.1 on Windows 11, December 11, 2026.** We played five synthetic English clips three times through a virtual microphone on an Intel Core i5-14400F with 32 GB RAM. Draftr used Parakeet, the bundled model at the time, on the CPU with live preview on and AI cleanup off.

| What we measured | Result |
| --- | ---: |
| Right Ctrl release to final text | **34 ms median** (15–356 ms) |
| Text reached the test box | 15/15 |
| Clipboard text restored | 15/15 |
| Word error rate | **2.9%** (21 edits in 717 scored words) |
| Private memory at idle / after the long clip | 458.1 / 483.4 MiB |

Draftr starts processing while you speak. The timing above starts when you release the key, 350 ms after playback ended. For the 52-second passage, the three delays were 356, 229 and 34 ms.

The four scored clips contain 239 reference words per round. The self-correction clip counts toward timing and delivery only. All 21 edits came from the technical prompt, including “cube control” for `kubectl`. Results from one synthetic voice can't predict accuracy for different speakers or noisy rooms.

In a separate offline test, the speech engine processed **101.81 seconds of prepared audio in 6.30 seconds** at the median across five runs (16.2× real time).

[Full results, setup failure and test method](tools/benchmark/v1.20.1.md) · [Per-trial data](tools/benchmark/desktop-trials.csv) · [Repeat the benchmarks](tools/benchmark/README.md)

### Apple M2 MacBook Pro (8 GB unified RAM) CPU-only benchmark (December 15, 2026)

Measured on an **8 GB Apple M2 MacBook Pro** (4 Performance + 4 Efficiency cores) across **5 synthetic clips totaling 90.47 s** (`3` rounds for speech; `1` timed pass after warmup for local AI) with GPU offload intentionally disabled (`-ng` / `--n-gpu-layers 0`) to establish a worst-case CPU-only laptop baseline. Normal macOS `Draftr.app` builds also enable **Apple Metal GPU** acceleration for `draftr-whisper-worker` and Built-in `llama-server`.

![Benchmark comparison chart of Windows 11 PC vs 8 GB Apple M2 MacBook Pro: Cohere Transcribe 2.0 Nano reaches 21.1x real time at 1.26 percent WER on Windows CPU and Parakeet 0.6B reaches 16.5x real time, alongside Apple SpeechAnalyzer at 50.3x real time and Whisper Small.en at 12.9x real time on M2 CPU, plus AI cleanup wait times and RAM footprints.](docs/images/readme/pc-vs-mac-benchmarks.svg)

| Model & mode (Apple M2 8 GB, 4 P-core threads) | Speed | Accuracy / Quality | Peak RSS |
| --- | ---: | --- | ---: |
| **Whisper Small.en (`Q5_1`, CPU-only 4t)** | **7.02 s** (**12.88× real time**) | **2.51% WER** (6/239 edits) | 416.5 MiB |
| **Whisper Large v3 Turbo (`Q5_0`, CPU-only 4t)** | **23.92 s** (**3.78× real time**) | **2.93% WER** (7/239 edits) | 807.9 MiB |
| **Apple SpeechAnalyzer (OS reference)** | **1.80 s** (**50.29× real time**) | 8.79% WER (21/239 edits) | 13.8 MiB helper |
| **Qwen 2.5 1.5B (`Q4_K_M`, CPU-only 4t `Style::Clean`)** | **37.7 tok/s** (771 ms quick clip) | Fillers removed · 6/6 jargon · clean | 2,157.8 MiB |
| **Qwen 3.5 2B (`Q4_K_M`, CPU-only 4t `Style::Clean`)** | **31.5 tok/s** (963 ms quick clip) | Fillers removed · 6/6 jargon · clean | 2,340.4 MiB |

- **P-core thread cap:** 4 Performance-core threads outperformed 8 threads (4P+4E) by **1.25–1.73×** on CPU-only Whisper and **1.86–2.34×** on CPU-only `llama-server`, so Draftr automatically caps CPU threads to Apple Silicon P-cores on macOS.
- [Full Apple M2 benchmark report & reproduction script](tools/benchmark/r03-macos-m2.md)

---

<a id="compare-alternatives"></a>
## Compare Offline Voice Dictation Alternatives (Wispr Flow, Superwhisper & Open-Source Peers)

### 1. Directly tested Windows desktop benchmark: Draftr vs. Wispr Flow & Superwhisper (November 30–December 1, 2026)

These were separate runs on the same PC using the same five synthetic clips (three rounds each, with the same `350 ms` post-audio key hold used in the `v1.20.1` synthetic run above, where Draftr measured `34 ms` median; see the [v1.23.1 live-microphone results](#benchmarks) for natural human release latency). Wispr Flow and Superwhisper have not been retested since December 1, 2026.

| App and mode at the time | Median delay | Word error rate | Clipboard restored | Post-run memory |
| --- | ---: | ---: | ---: | ---: |
| Draftr v1.4.3, local CPU | 36 ms | 3.8% | 15/15 | 497.7 MiB |
| Wispr Flow, free cloud with AI editing | 1,398 ms | 5.9% | 15/15 | 921.2 MiB |
| Superwhisper v1.7.7, local Turbo | 318 ms | 3.6% | 0/15 | 2,911.4 MiB |
| Superwhisper v1.7.7, S1-Voice cloud | 120 ms | 1.3% | 0/15 | 1,232.7 MiB |

All four modes delivered text in 15/15 trials. AI editing can change wording, cloud timing includes network delays, and Superwhisper used a toggle shortcut. Clipboard results reflect the settings tested. [Trial data](tools/benchmark/desktop-trials.csv) · [Scoring and limitations](tools/benchmark/v1.20.1.md#scoring-and-limitations)

Draftr offers free, open-source Windows dictation, local file transcription and meeting notes. [Wispr Flow](https://wisprflow.ai/pricing) offers desktop and mobile dictation with a weekly allowance on its free plan. [Superwhisper](https://superwhisper.com/) supports offline transcription and multiple platforms. [Windows Voice Access](https://support.microsoft.com/en-us/accessibility/windows/voice-access/set-up-voice-access) provides offline dictation and PC control after setup on Windows 11. We didn't benchmark Voice Access.

### 2. Open-source peer capability comparison (published repository specs, December 2026)

| Capability | **Draftr (`v1.32.0`)** | **[Handy](https://github.com/cjpais/Handy)** | **[OpenWhispr](https://github.com/OpenWhispr/openwhispr)** | **[PipeVoice](https://github.com/SignalEngine/PipeVoice)** |
| --- | --- | --- | --- | --- |
| **Platforms** | Windows 10/11 x64, macOS 14.2+ (Apple Silicon) | Windows, macOS, Linux | Windows, macOS, Linux | Windows 10/11 |
| **Desktop runtime** | 100% Pure Rust (`eframe` + Win32 / AppKit-Metal; `35.7 MB` Windows exe, `19.0 MB` macOS DMG) | Tauri v2 + Rust + React | Electron + React/TypeScript | Native Windows tray utility |
| **Offline speech engines** | Bundled Cohere Transcribe 2.0 Nano (`transcribe.cpp v0.6.0`, `625 MB` extracted, `1.26%` WER, 14 langs) + 1-click Parakeet 0.6B (`2.09–3.77%` WER), Parakeet Ultra, Qwen3-ASR 1.7B, Whisper (`99+` langs) & Apple SpeechAnalyzer (macOS 26+) | Local Parakeet & Whisper (downloaded on setup) | Local Whisper & Parakeet + Cloud BYOK | Local Whisper (`~150 MB`) + Deepgram / OpenAI BYOK |
| **Local AI cleanup & rewrites** | Built-in `llama.cpp` (Vulkan/Metal + CPU fallback) + Ollama + Cloud BYOK + Command Mode & Prompt Lab | Focused on raw speech-to-text | Local & Cloud BYOK cleanup, assistant & translation | Ollama or Gemini / OpenAI cleanup |
| **Bot-free meeting notes** | Local mic + system audio (WASAPI / CoreAudio Process Tap), Live Notepad, speaker grouping & Tasks | No | Call detection, dual audio & local/cloud diarization | Dual mic + system audio recorder & AI notes |
| **CLI & MCP automation** | Bundled `draftr-cli` + local `draftr mcp` (read-only default) | Community CLI offshoots | Public API & MCP server | Focused on tray push-to-talk |
| **License** | MIT | MIT | MIT | MIT |

*Source: Each project's public GitHub repository documentation as of December 2026. Handy, OpenWhispr, and PipeVoice have not been run through Draftr's local 15-trial stopwatch benchmark; latency and word error rate depend on the model and hardware selected.*

---

<a id="minimal-working-example-cli--mcp"></a>
## Query Meetings & Notes from Your AI Agent (CLI & MCP)

Every release bundles a silent local **MCP** (*Model Context Protocol*, the local plugin bridge built into Claude Desktop, Cursor, Antigravity, and VS Code) server (`Draftr.exe mcp` on Windows; `/Applications/Draftr.app/Contents/MacOS/draftr mcp` on macOS) and headless **CLI** (`draftr-cli.exe` / `/Applications/Draftr.app/Contents/Helpers/draftr-cli`) that read your local workspace (`%APPDATA%\Draftr` on Windows; `~/Library/Application Support/Draftr` on macOS) directly — **even when the Draftr window is closed**.

### The zero-copy-paste workflow in 3 steps

1. **Capture locally:** Record a call in **Meetings** (taking your own notes in **Live Notepad** while the transcript streams in), dictate drafts, or jot ideas in **Scratchpad**.
2. **Connect your AI once:** Open **App Preferences → System & Connections** and click **Copy Claude Desktop**, **Copy Cursor**, **Copy Antigravity**, or **Copy VS Code** (or run `draftr-cli.exe` from Codex, Claude Code, or PowerShell).
3. **Ask your agent directly (no `Ctrl+C` / `Ctrl+V`):**

| What you ask your AI agent | Local MCP tool (`Draftr.exe mcp`) | Equivalent CLI (`draftr-cli.exe`) |
| --- | --- | --- |
| *"What did we decide about pricing across last week's calls?"* | `ask_meetings` (returns grounded `[MM:SS]` passages via offline BM25 search) | `meetings ask "pricing"` |
| *"Read my Live Notepad notes, action items, and full transcript from meeting #101."* | `get_meeting` (returns `summary`, `my_notes`, `action_items`, and `[MM:SS]` speaker transcript) | `--json meetings get 101 --include-transcript` |
| *"Find every meeting mentioning onboarding."* | `list_meetings` (searches titles, summaries, transcripts, `my_notes`, and action items) | `meetings list --query onboarding` |
| *"What are my open meeting tasks, and request approval to check off the draft item?"* | `list_tasks` / `manage_task` | `tasks list --status open` / `tasks set_done <meeting-key> (approve in Draftr)` |
| *"Pull my Scratchpad notes or recent voice dictations about the release."* | `scratchpad` / `search_dictations` / `get_last_dictation` | `notes list` / `dictations search` / `dictations last` |
| *"Show my weekly dictation stats or sync team dictionary terms."* | `get_insights` / `manage_personalization` | `insights` / `dict list` / `snippets list` / `transforms list` |

On Windows, enable **Allow MCP/CLI writes** in **App Preferences → System & Connections** to receive meeting task requests. A CLI flag alone cannot enable meeting task changes. Choose **Review request** in Draftr. Confirm the exact meeting and task, then choose **Apply: mark Done** or **Apply: mark Open**. **Cancel** (or **Esc**) dismisses the dialog without deciding; **Reject** declines the request. Neither changes the saved task.

For grouped changes, an MCP client can send `manage_task` with `action: "batch"` and 2–20 distinct status changes. Use the meeting task keys from `list_tasks`. Each change needs a `task_key` and an action of `set_done` or `set_open`. Review every meeting and proposed edit, scrolling to the end if needed. **Apply all** saves the group together. **Reject all** declines it. If a meeting changes or the request expires after 15 minutes, request a fresh review. The CLI supports individual task requests.

**Practical boundaries:**
- **Saved meetings & GPU-safe excerpts:** A call becomes queryable as soon as you finish and save the meeting (`meetings.json`). `draftr-cli.exe` always runs in instant offline keyword/Tier-0 mode, and while Draftr is open or minimized to the tray reserving Built-in GPU VRAM, `Draftr.exe mcp` never spawns a second Built-in GPU model — using local Ollama if running, or instant `0 MB` offline `[MM:SS]` keyword excerpts and Tier-0 formatting.
- **Safe read-only default:** MCP and CLI start read-only so agents can search and read right away without modifying your data. Turn on **Allow MCP/CLI writes** in **App Preferences → System & Connections** (or pass `--allow-writes` to `draftr-cli.exe`) to let an agent edit supported non-meeting tasks or save new Scratchpad notes. There are no tools for remote microphone access, screen capture, or deleting everything.

### Minimal working CLI example (offline sample data)

This short PowerShell snippet runs offline from a repository checkout (which includes `examples\daily-standup-digest\sample-data`) using a built `draftr-cli.exe` — or point `$cli` to `draftr-cli.exe` from your extracted portable ZIP — without touching your personal profile:

```powershell
$cli = if (Test-Path ".\target\release\draftr-cli.exe") { ".\target\release\draftr-cli.exe" } else { ".\dist\Draftr\draftr-cli.exe" }
if (-not (Test-Path $cli)) { throw "Build first with 'cargo build --release --locked' or set `$cli to your extracted Draftr\draftr-cli.exe path." }
$sample = ".\examples\daily-standup-digest\sample-data"

# 1. Query saved meetings, dictations, and open tasks as structured JSON
$meetings   = & $cli --data-dir $sample --json meetings list | ConvertFrom-Json
$dictations = & $cli --data-dir $sample --json dictations search --limit 5 | ConvertFrom-Json
$tasks      = & $cli --data-dir $sample --json tasks list --status open | ConvertFrom-Json
"Found $($meetings.returned) meeting, $($dictations.returned) dictations, and $($tasks.open_count) open tasks."

# 2. Generate ready-to-paste MCP config for Claude Desktop, Cursor, Antigravity, or VS Code
& $cli mcp-config claude
```

Explore 3 full runnable examples (standup digest, MCP client setup, and team glossary sync) in [`examples/`](examples/README.md).

---

## Architecture & Repository Structure

Draftr isolates native C/C++ speech libraries (`transcribe.dll` / `whisper-server.exe` on Windows; static Metal `draftr-whisper-worker` and optional `draftr-apple-speech` on macOS) and local LLM runtimes (`llama-server`) in child processes (bound to Win32 Job Objects on Windows and pipe-EOF / `kqueue` watchdogs on macOS) so UI rendering never shares memory heaps with inference threads:

```mermaid
flowchart LR
    U["Global Hotkey & Audio Capture (winput.rs, macos/, cpal)"] --> SW["Isolated Speech Worker (Cohere / Parakeet / Whisper Metal-CPU / Apple Speech)"]
    SW --> AI["Optional Cleanup & Rewrites (llama-server / Ollama / Cloud)"]
    AI --> PASTE["Target Paste & Recovery (clipboard_paste.rs, macos/paste.rs)"]
    SW --> STORE["Local Storage (%APPDATA%\\Draftr or ~/Library/Application Support/Draftr)"]
    AI --> STORE
    STORE --> UI["Pure-Rust Native UI & Lantern (eframe, app.rs, NSPanel)"]
    STORE --> AUTO["Headless Automation (draftr-cli & draftr mcp)"]
```

For deep runtime invariants and timing contracts, see [`MECHANICS.md`](MECHANICS.md) and [`mechanics.json`](mechanics.json).

```text
draftr/
├── src/                # Pure-Rust app, Windows & macOS hooks, speech/LLM workers, UI, and unit tests
│   ├── bin/            # draftr_cli.rs (headless CLI) and draftr_sign.rs (Ed25519 release signer)
│   ├── macos/          # Native AppKit NSPanel Lantern, CGEventTap hotkeys, NSPasteboard & CoreAudio
│   └── ui/             # Native egui screens, Prompt Lab, Settings, and 8 WCAG AA-verified themes
├── scripts/            # macOS arm64 packaging & local signing scripts (build-mac.sh, sign-mac.sh, make-mac-signing-key.sh, setup-mac-cert.sh)
├── examples/           # 3 self-contained PowerShell CLI & MCP automation examples
├── tools/              # Mechanics parity checker, macOS native helpers (tools/macos/), & benchmarks
├── docs/images/readme/ # v1.32.0 screenshots and earlier animated GIFs
├── assets/             # App icons and bundled Sora-SemiBold brand font
└── .github/            # Windows + macOS CI workflow, PR template, and bug/feature issue forms
```

---

## Feature Tour

[Voice typing & Lantern](#voice-typing--lantern) · [File transcription](#file-transcription) · [Meeting notes](#meeting-notes) · [Prompt Lab](#prompt-lab) · [Rewrite text](#rewrite-text) · [Command Mode](#command-mode) · [Ask Screen](#ask-screen) · [Personalization & Workspace](#personalization-and-workspace) · [CLI & MCP Integrations](#cli--mcp-integrations) · [Themes & Layouts](#themes-and-layouts)

The feature tour includes screenshots from Draftr `v1.32.0` in the **Midnight beacon** theme with sample data. The earlier animated overview GIF, `v1.18.0` MP3 transcription captures, and Apollo 11 Meetings replay retain their original recorded themes.

### Voice typing & Lantern

**Why it helps:** Speak messy first drafts into any Windows app faster than typing, without losing your clipboard or fighting a cursor-chasing popup.

Hold **Right Ctrl** to speak. With Parakeet and live dictation set up, supported text fields show words as you speak. Other compatible fields receive the text when you release the key. Switch hotkeys (including mouse buttons or Xbox-compatible controllers), toggle **Quiet Mode** for soft speech, or enable media auto-pause while talking. Turn on clipboard restoration to keep your previous clipboard text after a paste.

Tap your shortcut to start hands-free recording and tap again to finish. You can also choose **Finish** or **Discard** on Home or the Lantern. Press **Esc** to discard while recording. With AI cleanup on, custom dictionary rules pre-clean sentence-by-sentence while you speak, live edits animate in place beside the **Amber Spark** jewel on the Lantern and Home with zero paste delay, and natural spoken self-corrections such as *"I need to text Jose at 3 PM — uh, actually, that's Sarah at 4 PM"* resolve automatically while preserving negations, questions, and numeric IDs.

To revise an older dictation without overwriting your current work, choose **To Writing** (*Edit a copy in Rewrite*) from **Home → Recent** or **History** — Undo stays separate per draft and you can return to your previous draft in one click.

If Draftr says **Copied**, paste with **Ctrl+V**. If delivery is uncertain, check the original app first. To recover text, open **Home → Kept → Review all**. Copying leaves the item there. Save temporary text before quitting.

The compact **Lantern** stays where you put it during recording. Drag the six dots to move it, or enable **Classic dodge** from the gear.

![Draftr Home screen recording live provisional dictation in Midnight beacon with the Listening status card and Recording transcript provisional preview.](docs/images/readme/dictation.webp)

<p align="center">
  <img src="docs/images/readme/lantern.png" alt="Draftr v1.32.0 recording Lantern in Midnight beacon showing Listening, Release to finish, Finish and Discard buttons, six-dot drag handle, and settings gear." width="280" />
</p>

### File transcription

**Why it helps:** Turn voice memos, interviews, or lecture recordings into searchable local notes without uploading private audio to cloud transcription services.

On **Home**, select **Audio file**, then **Open audio file…** or drop a recording onto the panel. Draftr supports WAV, MP3, M4A, FLAC, AAC, and MP4 audio tracks on both Windows (Media Foundation, plus WMA) and macOS (native `AVAssetReader`, plus MOV). Transcripts stay local. If an import stops early, Draftr clearly marks the partial result **Incomplete** across Scratchpad, Meetings, History, and copies so it is never mistaken for a finished transcript. You can copy the transcript, send it to **Prompt Lab**, or save it to **Meetings** or **Scratchpad**.

#### Offline MP3 to Scratchpad in v1.18.0

Draftr transcribed this 13-second sample project update with internet access blocked.

**1. Open the MP3 and wait for Done.**

> We approved the new onboarding checklist. Maya will send a draft by Thursday at noon. Jordan will review it on Friday. The budget stays at $1,200.

![Draftr shows Done and the finished project-check-in.mp3 transcript, with Save to Scratchpad below.](docs/images/readme/draftr-project-check-in-transcript-v1.18.0.webp)

**2. Select Save to Scratchpad.** Draftr opens an editable note with the full transcript and the MP3 file name as its title.

![Scratchpad shows project-check-in.mp3 as a saved note with the full transcript in its editor.](docs/images/readme/draftr-project-check-in-scratchpad-v1.18.0.webp)

[Read the full offline MP3 transcription guide](https://sczitzo.github.io/Draftr/guides/transcribe-mp3-offline.html).

### Meeting notes

**Why it helps:** Keep a searchable, timestamped memory of every call without an awkward bot joining the meeting — and once saved, query your transcript, **Live Notepad** notes, and action items straight from your AI agent via MCP or CLI.

Open **Meetings** and select **Start meeting** to capture your mic and computer audio on your PC without inviting a bot into the call. Jot down what matters in the **Live Notepad** while the transcript comes in. Afterward, open **My Notes** to revisit what you saved or **Transcript** to review what was said, with grouped speaker selection and undoable speaker renames. You can also organize meetings in folders, use templates and Meeting Skills, and keep track of action items. Summaries and skills read the whole transcript of a long call, and recording continues if you change headphones or speakers partway through.

![Draftr’s My Notes tab shows an Apollo 11 replay with saved example notes and a separate Transcript tab.](docs/images/readme/draftr-meetings-saved-notes.png)

[Watch the 8-second silent GIF on the Draftr website](https://sczitzo.github.io/Draftr/#meetings). It shows the Live Notepad and saved notes.

**About the replay.** The original 48-second video opens about 25 seconds into a meeting with the Live Notepad and transcript pane on screen. It shows saved example notes around 0:28 and separate transcript entries for Gary Jordan and Jennifer Ross-Nazzal around 0:42. Draftr initially grouped both voices under **Speaker 1**. The turns were corrected and the names were added after checking NASA’s transcript. A short pause was added between the speakers. [NASA’s Houston We Have a Podcast episode “Lesser-Known Stories of Apollo 11”](https://www.nasa.gov/podcasts/houston-we-have-a-podcast/lesser-known-stories-of-apollo-11/).

### Prompt Lab

**Why it helps:** Turn a rough spoken idea into a high-clarity engineering prompt grounded in your real project files instead of manually pasting folder trees and coding conventions.

Open **Writing → Prompt Lab** to draft, dictate, score, and refine prompts in place. Attach a local repository via **Add project folder** (respecting nested `.gitignore` rules and scrubbing secrets) so **Refine**, **Rewrite from scratch**, and **Check** ground prompts in real project files, commands, and stack conventions. Each rewrite is scored before you see it. If it moved or reworded one of your rules, the scoring AI checks that rule, and a rewrite that plainly breaks one is refused and your draft stays as it was.

![Prompt Lab showing a scored 8/10 draft with rubric breakdown popover, Add project folder bar, Saved locally status, Annotations panel, and Copy and Refine buttons.](docs/images/readme/prompt-lab.webp)

### Rewrite text

**Why it helps:** Tighten, reformat, or change the tone of just one highlighted paragraph with your local model while keeping separate Undo history per draft.

Open **Writing → Rewrite text**, paste text or click **Try sample**, highlight any passage, and right-click (or press **Edit selection**) to run built-in or custom rewrite recipes inline with your local model.

![Rewrite text tab under Writing showing Edit selection, Manage recipes, and the Try sample banner above the draft editor.](docs/images/readme/transforms.webp)

### Command Mode

**Why it helps:** Rewrite highlighted emails, chat replies, or docs in place across any Windows or macOS app by speaking a 3-word edit instead of switching to a chat window.

Set a **Command Mode hotkey** in **App Preferences → Shortcuts & Engines**. Highlight text anywhere in Windows or macOS, hold that shortcut, and speak an instruction such as *"make this shorter"* to transform the selection in place using your chosen AI model.

![Settings General screen showing Dictate & Paste hotkey, Command Mode hotkey, Microphone, After dictation, and Behavior switches.](docs/images/readme/command-mode.webp)

### Ask Screen

**Why it helps:** Ask a quick spoken question about an error dialog, chart, or webpage on your screen without taking screenshots or leaving background screen recording running.

Click **Ask screen** on **Home** or press its dedicated hotkey to ask a spoken or typed question about the active window. Use local Ollama vision to keep screen captures on your PC, or optionally connect Gemini Live, Claude, or OpenAI. With Gemini Live, nothing is sent until you finish asking, and **Esc** before then sends nothing. An answer that was cut off says so.

![Cropped Draftr Home card in Midnight beacon highlighting the Right Ctrl keycap, Quiet Mode, Calibrate mic, Ask screen button and Active window status, Voice test, and Audio file.](docs/images/readme/ask-screen.webp)

### Personalization and workspace

#### Dictionary & voice snippets

Open **Dictionary** (or press `Ctrl+K`) to manage words, inline Preset packs with 1-click Undo, and reusable voice snippets in one fast list-first workbench — including local repeated-phrase snippet suggestions and a focus-restoring **Quick Snippet Launcher** accessible from the Lantern Action Pill, system tray, or Command Palette.

![Dictionary and snippets list-first workbench in Midnight beacon showing inline preset pack controls, search, sort pills, and Snippets tab.](docs/images/readme/dictionary.webp)

#### Writing preferences (Voice & AI)

Open **App Preferences → Shortcuts & Engines** (or **Home → Options → Style → Open Style Studio…** for quick inline tone and formatting tweaks) to pick a tone per writing context (`Personal`, `Work`, `Email`, `Code`, `Other`), inspect instant local formatting highlights, expand **Explore five AI rewrites**, customize **Fine-tune** toggles and **Writing samples**, or set per-app rules.

![Settings Voice and AI Writing preferences view in Midnight beacon showing context tabs, live Neutral tone preview, Explore five AI rewrites, tone selector, Fine-tune, Writing samples, and App exceptions.](docs/images/readme/writing-preferences.webp)

#### Insights & History

Open **Insights** to view a 2-tier KPI cockpit across `7d`, `30d`, or `All` (`Total Words`, `Dictation Speed`, `Clean Rate`, `Time Saved` plus an expandable **All 8 charts** view), click any chart bar, heatmap day, or fix badge to drill straight into **History**, review one-at-a-time **Vocabulary** suggestions (`Add` / `Ignore` / `Undo`), or inspect your **Voice Profile** and export an `800×450` PNG summary card.

![Insights screen displaying the 2-tier Overview cockpit, 7d/30d/All range switcher, clickable histograms, 16-week activity heatmap, and one-at-a-time Vocabulary Triage card.](docs/images/readme/insights.webp)

#### Scratchpad & Tasks

**Why it helps:** Keep rough voice thoughts, meeting action items, and checklists in one local workspace that both you and your connected AI agent can read without copy-pasting.

Capture quick voice or text notes in **Scratchpad** with folders, pinning, and version history. Checklists from Scratchpad and action items from Meetings flow automatically into unified **Tasks** with source deep-links.

![Scratchpad screen in Midnight beacon showing note search, All, Pinned, and folder filters, sample notes, and the checklist editor with Dictate here, Run Transform, To Prompt Lab, and Export .md actions.](docs/images/readme/scratchpad.webp)

![Tasks screen showing quick task entry, priority pills, source filters, and meeting action items with Open source buttons.](docs/images/readme/tasks.webp)

### CLI & MCP Integrations

**Why it helps:** Turn your local Draftr meetings, Live Notepad notes, Scratchpad, dictations, and Tasks into live context your AI assistant can query directly — even when Draftr is closed, with zero copy-pasting.

Open **App Preferences → System & Connections** to copy one-click MCP configurations for **Claude Desktop**, **Cursor**, **Antigravity**, or **VS Code** (`Draftr.exe mcp`, read-only by default until you turn on **Allow MCP/CLI writes**), test the MCP handshake, and inspect `draftr-cli.exe` commands. On your PC, Draftr automatically fills in the exact folder where you extracted the portable ZIP (the screenshot below shows a redacted placeholder path).

![Settings Integrations screen in Midnight beacon showing 1-click Copy Config JSON buttons for Claude Desktop, Cursor, Antigravity, and VS Code, Read-only default badge, Test MCP Handshake, Allow MCP/CLI writes toggle, and Local CLI section.](docs/images/readme/integrations.webp)

### Themes and layouts

Pick a **style** first: **Original** (the default), **Command deck** or **The Line**. The two newer styles have their own pages, character, floating bar, sounds for the microphone and the paste, and day and night colors. Under **Pages**, choose **New** for the pages drawn for the style or **Classic** for the ones from `v1.28.0`. Every feature works in all three, and you can switch back at any time.

![Draftr Home in the Command deck style at night, with a round character with two lit eyes, a week chart, and switches for Quiet Mode, the floating bar and AI cleanup.](docs/images/readme/style-command-deck.webp)

![Draftr Home in The Line style by day, with a character drawn as one line, a week chart, and the same switches.](docs/images/readme/style-the-line.webp)

![Draftr Meetings in the Command deck style at night: a list of calls beside the open call, with its summary, two tasks, and buttons to ask about the call or read the transcript.](docs/images/readme/style-meetings.webp)

In **Original**, choose from **8 WCAG AA-verified themes** (4 Dark + 4 Light Tactile 3D Studio themes: `Midnight beacon`, `Titanium black`, `Arctic fjord`, `Walnut & brass`, `Gilded ledger`, `Rose quartz`, `Cotton press`, and `Kiln clay`, plus a dedicated **High contrast mode** toggle under **Display & Privacy**; saved classic palettes remain supported) across 3 layouts (**Writer's desk**, **Sidebar**, and **Compact** `480×760`), or switch to **Dictation Only** mode in **App Preferences → Look & Mode**.

![Animated showcase wiping smoothly across Midnight beacon, Titanium black, Arctic fjord, Walnut & brass, Gilded ledger, Rose quartz, Cotton press, and Kiln clay studio themes.](docs/images/readme/themes-showcase.gif)

![App Preferences, Look & Mode tab, showing the Style picker with Original, Command deck and The Line above the color scheme picker.](docs/images/readme/appearance.webp)

---

## Limitations and Privacy

[Privacy policy](PRIVACY.md) · [Code signing policy](CODE_SIGNING.md) · [Security policy](SECURITY.md)

- **Platforms & languages:** Prebuilt downloads cover **64-bit Windows 10/11 (x64)** (with bundled **Cohere Transcribe 2.0 Nano** on `transcribe.cpp v0.6.0` plus optional in-app downloads for **Parakeet Unified 0.6B**, **Parakeet Ultra 0.6B**, **Qwen3-ASR 1.7B**, and multilingual Whisper models) and **Apple Silicon macOS 14.2+ (`arm64`)** (`Draftr-v1.32.0-macos-arm64.dmg`, using downloadable Metal-accelerated Whisper models or Apple `SpeechAnalyzer` on macOS 26+). Download an optional multilingual model in **App Preferences → Shortcuts & Engines** for up to `99+` languages.
- **macOS parity status:** Core dictation, native `NSPanel` Lantern, Menu Bar/Smart Dock, Command Mode, bot-free Meetings (mic + macOS 14.2+ CoreAudio Process Tap system audio), 7-format `AVAssetReader` file import, Built-in Metal `llama-server` / Ollama / Cloud BYOK, Writing/Prompt Lab/Tasks/Scratchpad/Insights, and local CLI/MCP all run natively on Apple Silicon macOS. **Currently Windows-only (coming to macOS next):** **Ask Screen** screenshot capture, **Media Auto-Pause** during dictation, **`draftr://` deep links**, `.wma` file decoding, and in-place binary self-updating (macOS performs a read-only GitHub Release check and opens the Releases page to download the latest `.dmg`).
- **Speech accuracy:** Always double-check names, numbers, technical jargon, and punctuation around mid-sentence pauses.
- **UIPI & permissions:** Windows blocks automated pasting into apps running as Administrator unless Draftr matches elevation; macOS requires **Microphone** and the talk key permission (**Accessibility**, called **System & App Protection Override** from macOS 27.3), plus **System Audio Recording** for Meetings. Blocked text stays safe in **Recovery**.
- **Local AI setup:** Optional AI Cleanup, Rewrite text, Command Mode, Prompt Lab, and meeting summaries require either the built-in `llama-server` model download, local Ollama, or your own API key. Review AI rewrites before sending.
- **Meeting audio:** System audio mixes remote participants on one track (Windows WASAPI loopback or macOS 14.2+ CoreAudio Process Tap); verify speaker labels before sharing notes and inform participants when recording.
- **Zero-telemetry guarantee:** Speech, transcription, recordings, history, drafts, and notes stay locally in `%APPDATA%\Draftr` (Windows) or `~/Library/Application Support/Draftr` (macOS). Outbound requests run only when you explicitly configure a cloud provider with environment-variable API keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `ELEVENLABS_API_KEY`), download an optional model, check GitHub Releases for updates (verifying `SHA-256` + `Ed25519` signatures before replacing Windows binaries; read-only tag check on macOS), or explicitly submit a voluntary note via **Help & Tour → Leave a comment** or **Report a problem** (Tray, History, Help & Tour, or `Ctrl+K` — inspectable scrubbed Flight Recorder receipts with zero dictated words, audio, or clipboard text ever recorded). After an update, Draftr may also download a matching speech engine from GitHub by itself.

---

## Build from Source & Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for Windows and macOS development prerequisites, pure-Rust and permissive-license guardrails, and UI/mechanics verification commands.

**Windows (PowerShell):**

```powershell
git clone https://github.com/Sczitzo/draftr.git
cd draftr
cargo test --locked
cargo build --release --locked
```

**macOS Apple Silicon (14.2+, zsh):**

```zsh
git clone https://github.com/Sczitzo/draftr.git
cd draftr
cargo test --locked
bash scripts/build-mac.sh   # Builds dist/Draftr.app + dist/Draftr-macos-arm64.dmg
```

- **Report bugs or request features:** [Choose an issue template](https://github.com/Sczitzo/draftr/issues/new/choose)
- **Starter issues:** Browse [`good first issue`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) or [`help wanted`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)
- **Project docs:** [`CHANGELOG.md`](CHANGELOG.md) · [`SECURITY.md`](SECURITY.md) · [`CONTRIBUTING.md`](CONTRIBUTING.md) · [`MECHANICS.md`](MECHANICS.md) · [`NOTICE.md`](NOTICE.md) · [`LICENSE`](LICENSE) · [`llms.txt`](llms.txt)

## Credit and Voluntary Support

You're welcome to use Draftr for free. If you sell it as-is or under your own name, please credit me as Sczitzo and link back to this project.

This request applies to past, current, and future versions of Draftr. If you make money from those sales, I'd appreciate it if you shared some of what you earn. I put a lot of work into building Draftr, and I respect the work you put into selling it. Any payment is voluntary.

[![Buy Me a Taco (PayPal donation)](assets/donate-taco.svg)](https://www.paypal.com/donate/?hosted_button_id=7UZT2UBJ6E9XG)

Draftr is available under the [MIT license](LICENSE).
