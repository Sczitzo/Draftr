# Draftr

Draftr is a free, open-source app for 64-bit Windows 10 and 11. Hold a key to type with your voice, transcribe audio files, or take meeting notes without inviting a bot. Speech recognition runs on your PC.

[![CI](https://github.com/Sczitzo/draftr/actions/workflows/ci.yml/badge.svg)](https://github.com/Sczitzo/draftr/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/Sczitzo/draftr)](https://github.com/Sczitzo/draftr/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: Windows 10/11 x64](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](#prerequisites)
[![Platform: macOS Apple Silicon](https://img.shields.io/badge/macOS-Apple%20Silicon%20(macos--port)-111827.svg)](#macos--apple-silicon-macos-port-bundle-or-build)

[Windows download status](https://sczitzo.github.io/Draftr/#windows-download-status) · [Official website](https://sczitzo.github.io/Draftr/) · [FAQ](https://sczitzo.github.io/Draftr/faq.html) · [About](https://sczitzo.github.io/Draftr/about.html) · [Meeting notes](#meeting-notes) · [Quickstart](#quickstart) · [Benchmarks](#benchmarks) · [Compare Alternatives](#compare-alternatives) · [Minimal CLI Example](#minimal-working-example-cli--mcp) · [Architecture](#architecture--repository-structure) · [Feature Tour](#feature-tour) · [Contributing](#build-from-source--contributing)

**Current release** [v1.23.1](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1) · **729 MB** download · **819 MB** extracted, including offline English speech recognition *(Apple Silicon macOS port on `macos-port`)*

![Draftr animated tour showing live offline voice dictation with the floating Lantern pill, Prompt Lab with project-folder context, bot-free meeting notes, Voice and AI writing preferences, and the 2-tier Insights cockpit.](docs/images/readme/hero-demo.gif)

## Table of Contents

- [Quickstart](#quickstart)
- [Benchmarks](#benchmarks)
- [Compare Alternatives](#compare-alternatives)
- [Minimal Working Example (CLI & MCP)](#minimal-working-example-cli--mcp)
- [Architecture & Repository Structure](#architecture--repository-structure)
- [Feature Tour](#feature-tour)
- [Limitations and Privacy](#limitations-and-privacy)
- [Build from Source & Contributing](#build-from-source--contributing)
- [Credit and Voluntary Support](#credit-and-voluntary-support)

---

## Quickstart

### Prerequisites

- **CPU & RAM (offline English dictation):** 64-bit Windows 10 or 11 (x64) and a microphone. Bundled English speech (`Parakeet 0.6B`) runs offline on CPU across up to 8 threads, using **~458–486 MiB** private memory for the app and isolated speech worker (`0 MB` GPU memory). **8 GB+ system RAM** is recommended for comfortable Windows and browser multitasking; latency on older 4-core laptops has not been benchmarked. No dedicated GPU, account, API key, Python, or Node.js is required.
- **Disk space:** Allow **2 GB free** on the same drive to download (`729 MB`) and extract (`819 MB`) the ZIP. Leave extra room for recordings and any optional models you download.
- **Optional Built-in Local AI cleanup (GPU & automatic fallback):** Downloadable in one click inside **Settings → Voice & AI**, built-in `llama-server.exe` runs on Vulkan GPUs (`0 MB` startup VRAM; unloads back to `0 MB` after 3 minutes idle or when a fullscreen 3D game runs) with Apache-2.0 models (`Qwen 2.5 1.5B`, `Qwen 3 4B`, `Qwen 2.5 7B`, plus `Qwen 3.5 2B` and `IBM Granite 4.0 H-Micro` on `macos-port`):
  - **Qwen 2.5 1.5B (`Q4_K_M`)** — `986 MB` disk, `~1.5 GB` VRAM *(fast default; fits 4 GB GPUs)*
  - **Qwen 3 4B (`Q4_K_M`)** — `2.5 GB` disk, `~3.3 GB` VRAM *(balanced; suited for 6–8 GB+ GPUs)*
  - **Qwen 2.5 7B (`Q4_K_M`)** — `4.7 GB` disk, `~5.4 GB` VRAM *(heavy; complex rewrites and long transcripts)*
  - Optional Ollama catalog models in the [model catalog](src/models.rs) add about `2.0–6.6 GB` each. If Vulkan cannot start (such as on unsupported integrated graphics), Draftr automatically falls back to CPU (`--n-gpu-layers 0`) and caps live dictation cleanup at **15 seconds**, falling back to instant deterministic filler and self-correction cleanup so dictation never stalls.
- **Building from source (contributors):** Rust MSVC toolchain (`stable-x86_64-pc-windows-msvc`) and Windows 10/11 SDK on Windows; Xcode CLT, Rust, and CMake on Apple Silicon macOS (`macos-port`).

> **Platform note:** Draftr is a native desktop application (`eframe` + `cpal` + Win32/WASAPI on Windows; `objc2`/CoreGraphics/Metal on Apple Silicon `macos-port`), so it runs directly on Windows or macOS rather than inside Linux browser sandboxes such as GitHub Codespaces or Gitpod.

### Windows download

Download the Windows ZIP from [v1.23.1](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1). Compare its SHA-256 against the checksum on that release page, extract the full ZIP, and open `Draftr.exe`.

- **First launch & Windows SmartScreen:** `Draftr.exe` is open-source and does not carry a paid Microsoft EV Authenticode certificate, so Windows SmartScreen may show *"Windows protected your PC"* on a fresh browser download. Verify the `SHA-256` checksum on the [v1.23.1 release page](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1) first, then choose **More info → Run anyway**. Subsequent normal in-app updates (~30 MB) automatically verify `SHA-256` and `Ed25519` cryptographic signatures before replacing binaries.

| Inside the v1.23.1 Windows ZIP | Extracted size |
| --- | ---: |
| English speech model | 731.4 MB |
| Desktop app (`Draftr.exe`) | 27.2 MB |
| Command-line app (`draftr-cli.exe`) | 3.7 MB |
| Speech runtime, setup files and documentation | 56.8 MB |
| **Total for all 25 files** | **819.1 MB** |

The desktop app needs the model and runtime alongside it. Normal in-app updates download only the updated executables (~30 MB) and reuse your local English speech model. [Exact sizes and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1)

> [!NOTE]
> **Earlier Windows verification for v1.18.0 only (December 10, 2026).** Microsoft removed the Defender detection for the submitted v1.18.0 executable. A separate offline scan of the published ZIP and all 23 extracted files found no threats. Draftr was not run for this check.
> See the [Windows download status](https://sczitzo.github.io/Draftr/#windows-download-status). The [v1.15.0 warning](https://github.com/Sczitzo/Draftr/releases/tag/v1.15.0) is unchanged.

#### Portable lifecycle, system tray & shortcuts

- **Portable app + `%APPDATA%\Draftr` user data:** `Draftr.exe`, `draftr-cli.exe`, and the `731.4 MB` English speech model run portably from the extracted folder, while settings, history, dictionary, notes, and optional downloaded models live in `%APPDATA%\Draftr` (and runtimes in `%LOCALAPPDATA%\Draftr\runtimes`), so updates keep your workspace intact.
- **System tray & Windows startup:** Clicking the window close button (`×`) hides Draftr to the system tray (right-click the tray icon and choose **Quit** to exit completely). Enable **Start minimized to tray** in **Settings → General**. Draftr never writes silent Windows registry auto-run entries; to launch at login, drop a shortcut to `Draftr.exe` into `shell:startup`.
- **`Right Ctrl` & VirtualBox/VMware shortcuts:** Default `Right Ctrl` uses a non-blocking observer that cancels recording immediately if you press another key chord (`Ctrl+C`, etc.). If `Right Ctrl` is your VirtualBox/VMware Host key or a terminal shortcut, rebind dictation in **Settings → General** to a chord (`Ctrl + Left`), mouse button, or Xbox-compatible controller.

### Try it

1. Open **Notepad** (or any text box), hold **Right Ctrl**, and say: *"This is my first dictation."* Release **Right Ctrl** to paste.
2. **Pre-populated out-of-the-box tools:**
   - **Bundled speech model:** English speech recognition (`Parakeet 0.6B`) works offline immediately on CPU.
   - **Voice test monitor:** Click the microphone on **Home** to run a local voice test without leaving Draftr (choose **Finish** to save the test in History or **Discard** to cancel it). To dictate into another app, hold your global hotkey (`Right Ctrl`) while focused in that app.
   - **Sample drafts & CLI fixtures:** Click **Try sample** in **Writing → Rewrite text** or **Try a sample prompt** in **Writing → Prompt Lab** to test formatting and rewrites immediately, or run [`examples/`](examples/README.md) against bundled sample JSON/JSONL data.

### macOS — Apple Silicon (`macos-port` Bundle or Build)

- **Packaged `.app` + `.dmg` (recommended):** Build `dist/Draftr.app` and `dist/Draftr-macos-arm64.dmg` (bundling Metal `draftr-whisper-worker`, `draftr-cli`, and `draftr-apple-speech` on macOS 26+ SDKs):

```zsh
# Optional one-time personal signing cert so macOS Accessibility permissions persist across updates:
bash scripts/setup-mac-cert.sh

# Build Draftr.app + Draftr-macos-arm64.dmg (requires Xcode CLT, Rust, CMake):
git clone -b macos-port https://github.com/Sczitzo/draftr.git
cd draftr
bash scripts/build-mac.sh
```

- **Local dev run without CMake:** Run `brew install whisper-cpp llama.cpp` and `cargo build --release --locked --bin draftr`, optionally build the macOS 26+ Apple `SpeechAnalyzer` helper (`tools/macos/draftr_apple_speech.swift`) or `Qwen3-ASR 0.6B` (`tools/macos/qwen3-asr/build.sh` + `Qwen/Qwen3-ASR-0.6B` weights), and grant **Microphone** & **Accessibility** in **System Settings → Privacy & Security**. Hold **`Right Option (⌥)`** anywhere to dictate.

### Windows, macOS & Linux at a Glance

| Capability | Windows 10 / 11 (`main` — Stable Release) | macOS Apple Silicon (`macos-port` — Unified Native Port) | Linux *(Planned Next)* |
|---|---|---|---|
| **Distribution & Install** | Portable `Draftr-v1.23.1-windows-x64.zip` (`Draftr.exe`, zero setup) | `Draftr.app` + `Draftr-macos-arm64.dmg` (`scripts/build-mac.sh` + local cert signing `scripts/setup-mac-cert.sh` + CI artifact) | Shared pure-Rust UI & engine core (`xdg` storage already wired) + upcoming `.AppImage` / `.deb` |
| **Offline Speech Engines** | **Built-in Parakeet Unified 0.6B** (`transcribe.dll` CPU) + optional `whisper.cpp` (Vulkan / CPU) | **Apple `SpeechAnalyzer`** (macOS 26+ Neural Engine), **Whisper Large v3 Turbo** (`draftr-whisper-worker` / `whisper-server` Metal), **Qwen3-ASR 0.6B** (Accelerate BLAS) | `whisper.cpp` + `Qwen3-ASR 0.6B` (MIT C + Apache-2.0) |
| **Built-in Local AI (`llama.cpp` + Ollama)** | Shared Apache-2.0 catalog (**Qwen 3.5 2B**, **Granite 4.0 H-Micro 3B**, Qwen 2.5 1.5B / 7B, Qwen 3 4B) via `llama-server.exe` (Vulkan / CPU fallback) | Same Apache-2.0 catalog via `llama-server` on **Apple Metal** (`--n-gpu-layers 99 --flash-attn on --cache-type-k q8_0 --cache-type-v q8_0`) | Same Apache-2.0 catalog via `llama-server` (Vulkan / CPU) |
| **Hotkeys, Focus & Paste** | Win32 hooks (`Right Ctrl` default + Xbox controller), `Ctrl+V` / `Ctrl+C`, delayed-render clipboard, UIPI checks | `CGEventTap` (`Right Option ⌥` default + `Right ⌘` / `Fn`), `Cmd+V` / `Cmd+C`, iCloud-safe transient pasteboard (`250 ms` settle), `(pid, cg_window)` matching, `flock` lock | Planned X11 + Wayland GlobalShortcuts portal & paste layer |
| **Data & Models Folder** | `%APPDATA%\Draftr\` and `%LOCALAPPDATA%\Draftr\` | `~/Library/Application Support/Draftr/` | `~/.local/share/Draftr/` (`XDG_DATA_HOME`) |
| **Platform-Specific Scope** | Full feature set: WASAPI loopback meeting call capture, SMTC media auto-pause, Win32 Lantern DWM transparency, signed Ed25519 self-updater | Native STT, local LLM cleanup, Command Mode, Prompt Lab, TTS (`say`), transparent non-activating Lantern, iCloud-safe clipboard restore, read-only update check; **Windows-only today:** WASAPI loopback, SMTC auto-pause, Xbox controller, auto self-updater | Engine, storage, cleanup, and Prompt Lab compile today; input/paste hooks next |

---

## Benchmarks

### Live microphone warm latency & local AI cleanup (v1.23.1, December 14, 2026)

Measured on Windows 11 (Intel Core i5-14400F, 32 GB RAM, 8 GB RTX 4060) across **10 unique live spoken sentences** (5 Plain Dictation, 5 messy sentences with vocal fillers and spoken self-corrections, after 1 warm-up take per mode) with live preview on and zero screen recorders running during the timed session. Latency measures physical shortcut key release to pasted text confirmed in the target editor.

| Live dictation mode (warm) | Mean | Median | Range | Delivered |
| --- | ---: | ---: | ---: | ---: |
| **Plain Dictation** (`Parakeet 0.6B` on CPU, `Ctrl + Left`) | **362 ms** | **363 ms** | 277–411 ms | 5/5 |
| **Clean Dictation + Self-Correction** (`Parakeet 0.6B` CPU + Built-in `Qwen3-4B Q4_K_M` Vulkan GPU, `Tighten`, `Ctrl + Down`) | **503 ms** | **502 ms** | 358–674 ms | 5/5 |

**Cold start vs. warm latency:**
- **Bundled speech (`Parakeet 0.6B` on CPU):** Warms automatically when Draftr launches in **~1.1 s cold** (`1,070 ms` on first process spawn; `0.27–0.29 s` when Windows file cache is warm), so your first dictation is ready by the time you switch apps.
- **Built-in AI (`Qwen3-4B` on Vulkan GPU):** Stays at `0 MB` idle startup VRAM until first AI use. A cold first-use load takes about `4.3 s` to map weights into VRAM (or falls back to deterministic filler removal if you release early), after which warm takes run at the sub-second speeds above and unload back to `0 MB` after 3 minutes idle or during fullscreen 3D games.

![Draftr v1.23.1 uncut 1.0x plain dictation demo showing Ctrl + Left release pasting offline CPU speech into a target editor in 380 ms.](docs/images/readme/proof-plain-speed.gif)

![Draftr v1.23.1 uncut 1.0x Clean Dictation demo showing Built-in Qwen3-4B local AI resolving a spoken self-correction and pasting in 418 ms.](docs/images/readme/proof-clean-self-correction.gif)

### Synthetic virtual-microphone benchmark (v1.20.1, December 11, 2026)

*Why `34 ms` here differs from `363 ms` above:* Draftr transcribes while you speak. This automated stopwatch held **Right Ctrl** for `350 ms` *after* audio playback ended before releasing, whereas the `v1.23.1` live-microphone test (`363 ms` median) measures natural human key release right after finishing a sentence.

**Draftr v1.20.1 on Windows 11, December 11, 2026.** We played five synthetic English clips three times through a virtual microphone on an Intel Core i5-14400F with 32 GB RAM. Draftr used the bundled CPU speech model with live preview on and AI cleanup off.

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

### macOS Benchmarks (Apple Silicon M2, 8 GB Unified Memory)

Measured sequentially on **macOS 27.3 (`arm64`, Apple M2 8 GB)** using `/usr/bin/say` 16 kHz mono WAV prompts (short `4.30 s` + technical `13.75 s`, with and without custom vocab `"Draftr, macOS, Qwen3-ASR, Rust, ASR"`), running one model at a time so unified memory did not contend:

| macOS Speech Engine | Cold Load | RAM RSS (Load → After) | Short (`4.30 s`) No-Vocab / +Vocab | Long (`13.75 s`) No-Vocab / +Vocab | Notes |
|---|---:|---:|---:|---:|---|
| **Apple `SpeechAnalyzer`** (`en_US`) | `516 ms` | **10.5 → 12.3 MB** (helper) | **143 ms / 125 ms** | **367 ms / 354 ms** | **3–5× faster than Whisper Turbo** on macOS 26+ |
| **Whisper Large v3 Turbo (Q5_0)** (`-ac 512`, Metal) | `1,165 ms` | `732 → 739 MB` | `496 ms / 806 ms` | `1,015 ms / 995 ms` | `"Qwen3-ASR"` fixed w/ vocab; dropped `"and code"` on long+vocab |
| **Qwen3-ASR 0.6B** (Accelerate BLAS) | `2,547 ms` | `999 → 2,428 MB` | `3,384 ms` (cold) / `1,070 ms` (warm) | `2,102 ms / 2,169 ms` | **Exact 100% match** on `Draftr`, `macOS`, `Qwen3-ASR`, and full 13.75 s passage |

Sequential **Local AI Cleanup (`llama-server` Metal)** on the same 8 GB M2 (`--n-gpu-layers 99 --flash-attn on --cache-type-k q8_0 --cache-type-v q8_0 --ctx-size 8192 --parallel 1`, Draftr `Style::Clean` prompt + vocab `Draftr, macOS, Qwen3-ASR`):

| Apache-2.0 Model (`Q4_K_M`) | Disk | Metal Load | Warm Infer | RSS (Load → After) | Cleanup Result |
|---|---:|---:|---:|---:|---|
| **Qwen 3.5 2B** (`enable_thinking: false`) | `1,332 MB` | `2.56 s` | **1.40 s** | `1,251 → 1,308 MB` | **Best overall on 8 GB M2**: exact `"Draftr"`, `"macOS"`, `"Qwen3-ASR"`, removed `um`/`uh`/`the the` |
| **IBM Granite 4.0 H-Micro (3B)** | `1,853 MB` | `3.07 s` | `2.70 s` | `2,010 → 2,137 MB` | **Cleanest prose**: removed `like` + all fillers with clean punctuation |
| **Qwen 3 4B** (`enable_thinking: false`) | `2,382 MB` | `5.69 s` | `2.27 s` | `1,114 → 1,126 MB` | Removed fillers cleanly, missed capitalization & vocab |
| **Qwen 2.5 1.5B** | `940 MB` | `1.56 s` | `1.11 s` | `1,193 → 1,202 MB` | Fast load, left conversational fillers unedited |

**Recommended M2 setups:** **`Apple SpeechAnalyzer` + `Qwen 3.5 2B`** for fastest everyday dictation + smart cleanup (`~1.3 GB` unified RAM), or **`Qwen3-ASR 0.6B` + `Granite 4.0 H-Micro` / `Qwen 3.5 2B`** when exact technical/jargon spelling matters most.

---

## Compare Alternatives

### 1. Directly tested desktop benchmark (November 30–December 1, 2026)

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

| Capability | **Draftr (`v1.23.1`)** | **[Handy](https://github.com/cjpais/Handy)** | **[OpenWhispr](https://github.com/OpenWhispr/openwhispr)** | **[PipeVoice](https://github.com/SignalEngine/PipeVoice)** |
| --- | --- | --- | --- | --- |
| **Platforms** | Windows 10/11 x64 (`main`) · Apple Silicon macOS (`macos-port`) | Windows, macOS, Linux | Windows, macOS, Linux | Windows 10/11 |
| **Desktop runtime** | 100% Pure Rust (`eframe`/Win32, `27.2 MB` exe) | Tauri v2 + Rust + React | Electron + React/TypeScript | Native Windows tray utility |
| **Offline speech engines** | Bundled Parakeet 0.6B CPU (`819 MB` extracted) + optional Whisper (`99+` langs); macOS adds Apple `SpeechAnalyzer` & `Qwen3-ASR` | Local Parakeet & Whisper (downloaded on setup) | Local Whisper & Parakeet + Cloud BYOK | Local Whisper (`~150 MB`) + Deepgram / OpenAI BYOK |
| **Local AI cleanup & rewrites** | Built-in `llama.cpp` (`Qwen` 1.5B/4B/7B, `Qwen 3.5 2B`, `Granite 4.0 H-Micro`) + Ollama + Cloud BYOK + Command Mode & Prompt Lab | Focused on raw speech-to-text | Local & Cloud BYOK cleanup, assistant & translation | Ollama or Gemini / OpenAI cleanup |
| **Bot-free meeting notes** | Local mic + system audio, Live Notepad, speaker grouping & Tasks | No | Call detection, dual audio & local/cloud diarization | Dual mic + system audio recorder & AI notes |
| **CLI & MCP automation** | Bundled `draftr-cli.exe` + local `Draftr.exe mcp` (read-only default) | Community CLI offshoots | Public API & MCP server | Focused on tray push-to-talk |
| **License** | MIT | MIT | MIT | MIT |

*Source: Each project's public GitHub repository documentation as of December 2026. Handy, OpenWhispr, and PipeVoice have not been run through Draftr's local 15-trial stopwatch benchmark; latency and word error rate depend on the model and hardware selected.*

---

## Minimal Working Example (CLI & MCP)

Every portable release ships `draftr-cli.exe` alongside `Draftr.exe` for headless automation. This short PowerShell snippet runs offline from a source checkout (or replace `$cli` with `.\Draftr\draftr-cli.exe` from the portable ZIP) against the repository's sample data without touching your personal profile:

```powershell
$cli = if (Test-Path ".\target\release\draftr-cli.exe") { ".\target\release\draftr-cli.exe" } else { ".\dist\Draftr\draftr-cli.exe" }
$sample = ".\examples\daily-standup-digest\sample-data"

# 1. Search dictations and open tasks as structured JSON
$dictations = & $cli --data-dir $sample --json dictations search --limit 5 | ConvertFrom-Json
$tasks      = & $cli --data-dir $sample --json tasks list --status open | ConvertFrom-Json
"Found $($dictations.returned) dictations and $($tasks.open_count) open tasks."

# 2. Generate ready-to-paste MCP config for Claude Desktop, Cursor, Antigravity, or VS Code
& $cli mcp-config claude
```

Explore 3 full runnable examples (standup digest, MCP client setup, and team glossary sync) in [`examples/`](examples/README.md).

---

## Architecture & Repository Structure

Draftr isolates native C/C++ speech libraries (`transcribe.dll` / `whisper-server.exe`) and local LLM runtimes (`llama-server.exe`) in child processes bound to Win32 Job Objects so OpenGL UI rendering never shares memory heaps with inference threads:

```mermaid
flowchart LR
    U["Global Hotkey & Audio Capture (winput.rs, cpal)"] --> SW["Isolated Speech Worker (--speech-worker: Parakeet / whisper-server)"]
    SW --> AI["Optional Cleanup & Rewrites (llama-server / Ollama / Cloud)"]
    AI --> PASTE["Target Paste & Recovery (clipboard_paste.rs)"]
    SW --> STORE["Local Storage (%APPDATA%\\Draftr JSON/JSONL)"]
    AI --> STORE
    STORE --> UI["Pure-Rust Native UI & Lantern (eframe, app.rs)"]
    STORE --> AUTO["Headless Automation (draftr-cli.exe & Draftr.exe mcp)"]
```

For deep runtime invariants and timing contracts, see [`MECHANICS.md`](MECHANICS.md) and [`mechanics.json`](mechanics.json).

```text
draftr/
├── src/                # Pure-Rust app, Windows hooks, speech/LLM workers, UI, and unit tests
│   ├── bin/            # draftr_cli.rs (headless CLI) and draftr_sign.rs (Ed25519 release signer)
│   └── ui/             # Native egui screens, Prompt Lab, Settings, and 10 WCAG AA-verified themes
├── examples/           # 3 self-contained PowerShell CLI & MCP automation examples
├── tools/              # Mechanics parity checker (check_mechanics.py) & Windows benchmark harness
├── docs/images/readme/ # Refreshed v1.23.1 screenshots and animated GIFs
├── assets/             # App icons and bundled Sora-SemiBold brand font
└── .github/            # CI workflow, PR template, and structured bug/feature issue forms
```

---

## Feature Tour

[Voice typing & Lantern](#voice-typing--lantern) · [File transcription](#file-transcription) · [Meeting notes](#meeting-notes) · [Prompt Lab](#prompt-lab) · [Rewrite text](#rewrite-text) · [Command Mode](#command-mode) · [Ask Screen](#ask-screen) · [Personalization & Workspace](#personalization-and-workspace) · [CLI & MCP Integrations](#cli--mcp-integrations) · [Themes & Layouts](#themes-and-layouts)

The feature tour includes screenshots from Draftr `v1.23.1` in the **Classic blueprint** theme (and **Atelier obsidian** for Settings → Appearance) with sample data. The Meetings screenshot comes from a separate podcast replay.

### Voice typing & Lantern

Hold **Right Ctrl** to speak. Supported text fields can show words as you speak. Other compatible fields receive the text when you release the key. Switch hotkeys (including mouse buttons or Xbox-compatible controllers), toggle **Quiet Mode** for soft speech, or enable media auto-pause while talking. Turn on clipboard restoration to keep your previous clipboard text after a paste.

Tap your shortcut to start hands-free recording and tap again to finish. You can also choose **Finish** or **Discard** on Home or the Lantern. Press **Esc** to discard while recording. With AI cleanup on, custom dictionary rules pre-clean sentence-by-sentence while you speak, live edits animate in place beside the **Amber Spark** jewel on the Lantern and Home with zero paste delay, and natural spoken self-corrections such as *"I need to text Jose at 3 PM — uh, actually, that's Sarah at 4 PM"* resolve automatically while preserving negations, questions, and numeric IDs.

To revise an older dictation without overwriting your current work, choose **Edit a copy** from **Home → Recent** or **History** — Undo stays separate per draft and you can return to your previous draft in one click.

If Draftr says **Copied**, paste with **Ctrl+V**. If delivery is uncertain, check the original app first. To recover text, open **Home → Kept → Review all**. Copying leaves the item there. Save temporary text before quitting.

The compact red **Lantern** stays where you put it during recording. Drag the six dots to move it, or enable **Classic dodge** from the gear.

![Draftr Home screen recording live provisional dictation in Classic blueprint with the Listening status card and Voice test monitor.](docs/images/readme/dictation.png)

<p align="center">
  <img src="docs/images/readme/lantern.png" alt="Draftr v1.23.1 recording Lantern showing Listening, Release to finish, Finish and Discard buttons, six-dot drag handle, and settings gear." width="252" />
</p>

### File transcription

On **Home**, select **Audio file**, then **Open audio file…** or drop a recording onto the panel. Draftr supports WAV, MP3, M4A, FLAC, WMA, AAC, and MP4 audio tracks decoded by Windows Media Foundation. Transcripts stay local. If an import stops early, Draftr clearly marks the partial result **Incomplete** across Scratchpad, Meetings, History, and copies so it is never mistaken for a finished transcript. You can copy the transcript, send it to **Prompt Lab**, or save it to **Meetings** or **Scratchpad**.

#### Offline MP3 to Scratchpad in v1.18.0

Draftr transcribed this 13-second sample project update with internet access blocked.

**1. Open the MP3 and wait for Done.**

> We approved the new onboarding checklist. Maya will send a draft by Thursday at noon. Jordan will review it on Friday. The budget stays at $1,200.

![Draftr shows Done and the finished project-check-in.mp3 transcript, with Save to Scratchpad below.](docs/images/readme/draftr-project-check-in-transcript-v1.18.0.webp)

**2. Select Save to Scratchpad.** Draftr opens an editable note with the full transcript and the MP3 file name as its title.

![Scratchpad shows project-check-in.mp3 as a saved note with the full transcript in its editor.](docs/images/readme/draftr-project-check-in-scratchpad-v1.18.0.webp)

[Read the full offline MP3 transcription guide](https://sczitzo.github.io/Draftr/guides/transcribe-mp3-offline.html).

### Meeting notes

Open **Meetings** and select **Start meeting** to capture your mic and computer audio on your PC without inviting a bot into the call. Jot down what matters in the **Live Notepad** while the transcript comes in. Afterward, open **My Notes** to revisit what you saved or **Transcript** to review what was said, with grouped speaker selection and undoable speaker renames. You can also organize meetings in folders, use templates and Meeting Skills, and keep track of action items.

![Draftr’s My Notes tab shows an Apollo 11 replay with saved example notes and a separate Transcript tab.](docs/images/readme/draftr-meetings-saved-notes.png)

[Watch the 8-second silent GIF on the Draftr website](https://sczitzo.github.io/Draftr/#meetings). It shows the Live Notepad and saved notes.

**About the replay.** The original 48-second video opens about 25 seconds into a meeting with the Live Notepad and transcript pane on screen. It shows saved example notes around 0:28 and separate transcript entries for Gary Jordan and Jennifer Ross-Nazzal around 0:42. Draftr initially grouped both voices under **Speaker 1**. The turns were corrected and the names were added after checking NASA’s transcript. A short pause was added between the speakers. [NASA’s Houston We Have a Podcast episode “Lesser-Known Stories of Apollo 11”](https://www.nasa.gov/podcasts/houston-we-have-a-podcast/lesser-known-stories-of-apollo-11/).

### Prompt Lab

Open **Writing → Prompt Lab** to draft, dictate, score, and refine prompts in place. Attach a local repository via **Add project folder** (respecting nested `.gitignore` rules and scrubbing secrets) so **Engineer**, **Refine**, and **Check** ground prompts in real project files, commands, and stack conventions.

![Prompt Lab showing a scored 8/10 draft with rubric breakdown popover, Add project folder bar, Saved locally status, Annotations panel, and Copy and Refine buttons.](docs/images/readme/prompt-lab.png)

### Rewrite text

Open **Writing → Rewrite text**, paste text or click **Try sample**, highlight any passage, and right-click (or press **Edit selection**) to run built-in or custom rewrite recipes inline with your local model.

![Rewrite text tab under Writing showing Edit selection, Manage recipes, and the Try sample banner above the draft editor.](docs/images/readme/transforms.png)

### Command Mode

Set a **Command Mode hotkey** in **Settings → General**. Highlight text anywhere in Windows or macOS, hold that shortcut, and speak an instruction such as *"make this shorter"* to transform the selection in place using your chosen AI model.

![Settings General screen showing Dictation hotkey, Command Mode hotkey, Microphone, After dictation, and Behavior switches.](docs/images/readme/command-mode.png)

### Ask Screen

Click **Ask screen** on **Home** or press its dedicated hotkey to ask a spoken or typed question about the active window. Use local Ollama vision to keep screen captures on your PC, or optionally connect Gemini Live, Claude, or OpenAI.

![Ready when you are card on Home highlighting the Right Ctrl dictation keycap and the Ask screen button.](docs/images/readme/ask-screen.png)

### Personalization and workspace

#### Dictionary & voice snippets

Open **Settings → Voice & AI → Dictionary & voice snippets** (or press `Ctrl+K`) to teach Draftr proper names, jargon, or exact replacements (`wrong → right`), or save spoken triggers such as *"my sign-off"* to expand multi-line plain, Markdown, or rich HTML templates while dictating.

![Dictionary and snippets screen showing custom word replacement fields, search, sort pills, and Snippets tab.](docs/images/readme/dictionary.png)

#### Writing preferences (Voice & AI)

Open **Settings → Voice & AI** to pick a tone per writing context (`Personal`, `Work`, `Email`, `Code`, `Other`), inspect instant local formatting highlights, expand **Compare all 5 with AI**, customize **Fine-tune** toggles and **Writing samples**, or set per-app rules.

![Settings Voice and AI screen showing context tabs, live Neutral tone preview, Fine-tune disclosure, Writing samples, and Dictionary link.](docs/images/readme/writing-preferences.png)

#### Insights & History

Open **Insights** to view a 2-tier KPI cockpit across `7d`, `30d`, or `All` (`Total Words`, `Dictation Speed`, `Clean Rate`, `Time Saved` plus an expandable **All 8 charts** view), click any chart bar, heatmap day, or fix badge to drill straight into **History**, review one-at-a-time **Vocabulary** suggestions (`Add` / `Ignore` / `Undo`), or inspect your **Voice Profile** and export an `800×450` PNG summary card.

![Insights screen displaying the 2-tier Overview cockpit, 7d/30d/All range switcher, clickable histograms, 16-week activity heatmap, and one-at-a-time Vocabulary Triage card.](docs/images/readme/insights.png)

#### Scratchpad & Tasks

Capture quick voice or text notes in **Scratchpad** with folders, pinning, and version history. Checklists from Scratchpad and action items from Meetings flow automatically into unified **Tasks** with source deep-links.

![Scratchpad screen with note search, All and Pinned filters, folder creation, and Create First Note card.](docs/images/readme/scratchpad.png)

![Tasks screen showing quick task entry, priority pills, source filters, and meeting action items with Open source buttons.](docs/images/readme/tasks.png)

### CLI & MCP Integrations

Open **Settings → Integrations** to copy one-click MCP configurations for **Claude Desktop**, **Cursor**, **Antigravity**, or **VS Code** (`Draftr.exe mcp`, read-only by default), test the MCP handshake, and inspect `draftr-cli.exe` commands.

![Settings Integrations screen showing read-only default MCP server config buttons, Test MCP Handshake, and Local CLI examples.](docs/images/readme/integrations.png)

### Themes and layouts

Choose from **10 WCAG AA-verified themes** in **Settings → Appearance** (`Atelier obsidian`, `Midnight beacon`, `Kanagawa wave`, `Rosé pine`, `Mocha velvet`, the psychedelic `Prism trip` paired with the new **Kaleidoscope Liquid Light** Lantern, `Flexoki paper`, `Woodcut parchment`, `Rosé dawn`, and `High contrast`; saved classic palettes remain supported) across 3 layouts (**Writer's desk**, **Sidebar**, and **Compact** `480×760`), or switch to **Dictation Only** mode in **Settings → General**.

![Animated showcase wiping smoothly across Atelier obsidian, Midnight beacon, Kanagawa wave, Rosé pine, Prism trip, Flexoki paper, Woodcut parchment, and High contrast signature themes.](docs/images/readme/themes-showcase.gif)

![Settings Appearance screen displaying all 10 curated signature color scheme jewels and the Writer's desk, Sidebar, and Compact layout selectors.](docs/images/readme/appearance.png)

---

## Limitations and Privacy

- **Windows & languages:** The prebuilt bundle targets 64-bit Windows 10 and 11 (x64) and ships an English speech model (`Parakeet 0.6B`). Download a multilingual Whisper model in **Settings → Voice & AI** for `99+` languages (slower on CPU than the built-in English engine). Apple Silicon macOS builds live on the `macos-port` branch (`scripts/build-mac.sh`).
- **Speech accuracy:** Always double-check names, numbers, technical jargon, and punctuation around mid-sentence pauses.
- **UIPI & elevated windows:** Windows blocks automated pasting into apps running as Administrator unless Draftr matches elevation; blocked text stays safe in **Recovery**.
- **Local AI setup:** Optional AI Cleanup, Rewrite text, Command Mode, Prompt Lab, and meeting summaries require either the built-in `llama-server` model download, local Ollama, or your own API key. Review AI rewrites before sending.
- **Meeting audio:** System audio mixes remote participants on one track (Windows WASAPI loopback today; mic recording on both Windows and macOS); verify speaker labels before sharing notes and inform participants when recording.
- **Zero-telemetry guarantee:** Speech, transcription, recordings, history, drafts, and notes stay in `%APPDATA%\Draftr` (Windows) or `~/Library/Application Support/Draftr` (macOS). Cloud requests run only when you explicitly configure a cloud provider and supply environment-variable API keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `ELEVENLABS_API_KEY`). Automatic update checks contact GitHub Releases and verify `SHA-256` + `Ed25519` signatures before replacing binaries (read-only release check on macOS).

---

## Build from Source & Contributing

See [`CONTRIBUTING.md`](CONTRIBUTING.md) for the full Windows development setup, pure-Rust and permissive-license guardrails, and UI/mechanics verification commands.

```powershell
git clone https://github.com/Sczitzo/draftr.git
cd draftr
cargo test --locked
cargo build --release --locked
```

### macOS (Apple Silicon arm64 — `macos-port`)

Uses `objc2`/`CoreGraphics`/`ApplicationServices` FFI (`src/macos/`), Metal `draftr-whisper-worker` + `llama-server` (`--cache-type-k q8_0 --cache-type-v q8_0`), `/usr/bin/say` TTS (`src/tts.rs`), and optional helpers for Apple `SpeechAnalyzer` (`tools/macos/draftr_apple_speech.swift`) and `Qwen3-ASR 0.6B` (`tools/macos/qwen3-asr/build.sh`).

```zsh
git clone -b macos-port https://github.com/Sczitzo/draftr.git
cd draftr

# Run the full Rust test suite
cargo test --locked

# Build optimized macOS binaries (or run `bash scripts/build-mac.sh` to create Draftr.app + .dmg)
cargo build --release --locked --bin draftr --bin draftr-cli
```

- **Report bugs or request features:** [Choose an issue template](https://github.com/Sczitzo/draftr/issues/new/choose)
- **Starter issues:** Browse [`good first issue`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) or [`help wanted`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)
- **Project docs:** [`CHANGELOG.md`](CHANGELOG.md) · [`SECURITY.md`](SECURITY.md) · [`CONTRIBUTING.md`](CONTRIBUTING.md) · [`MECHANICS.md`](MECHANICS.md) · [`NOTICE.md`](NOTICE.md) · [`LICENSE`](LICENSE) · [`llms.txt`](llms.txt)

## Credit and Voluntary Support

You're welcome to use Draftr for free. If you sell it as-is or under your own name, please credit me as Sczitzo and link back to this project.

This request applies to past, current, and future versions of Draftr. If you make money from those sales, I'd appreciate it if you shared some of what you earn. I put a lot of work into building Draftr, and I respect the work you put into selling it. Any payment is voluntary.

[![Buy Me a Taco (PayPal donation)](assets/donate-taco.svg)](https://www.paypal.com/donate/?hosted_button_id=7UZT2UBJ6E9XG)

Draftr is available under the [MIT license](LICENSE).
