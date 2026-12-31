# Security Policy

## Supported Versions

The current release is [v1.32.0](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0) for **Windows 10/11 (x64)** and [Mac v1.31.2](https://github.com/Sczitzo/Draftr/releases/tag/v1.31.2) for **Apple Silicon macOS (14.2+)**. Neither `Draftr.exe` nor `Draftr.app` uses a commercial EV or paid Apple Developer ID certificate, so Windows SmartScreen or macOS Gatekeeper will warn you on first launch — compare your download (`Draftr-v1.32.0-windows-x64.zip` or `Draftr-v1.31.2-macos-arm64.dmg`) against the [Windows checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.32.0) or [Mac checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.31.2) before allowing first launch.

| Version | Supported |
| --- | --- |
| `1.32.0` | Current release for Windows x64 |
| `1.31.2` | Current release for Apple Silicon macOS 14.2+ |
| Windows before `1.32.0` | Not supported. Update in Draftr. |
| Mac before `1.31.2` | Not supported. Download [Mac v1.31.2](https://github.com/Sczitzo/Draftr/releases/tag/v1.31.2) and replace the app. |

## Reporting a Vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

Report vulnerabilities privately through GitHub Security Advisories:

- [Open a private security advisory](https://github.com/Sczitzo/draftr/security/advisories/new)

Include:
1. Affected Draftr version (`App Preferences → System & Connections`) and OS version/build (Windows 10/11 or macOS 14.2+).
2. Steps to reproduce or a minimal proof of concept.
3. Expected vs. observed impact (for example: unintended network call, credential exposure, update verification bypass, or cross-process lock/IPC issue).

You will receive an acknowledgment as soon as the report is reviewed, along with coordinated remediation and credit (if desired) once a fix is released.

## Security & Privacy Architecture

- **Offline-first by default:** Speech recognition, file transcription, meeting recording, history, drafts, notes, dictionary rules, and snippets stay locally in `%APPDATA%\Draftr` (Windows) or `~/Library/Application Support/Draftr` (macOS) with zero telemetry.
- **Outbound network boundaries:** By default on launch, Draftr performs a read-only update check against `https://api.github.com/repos/Sczitzo/draftr/releases/latest` (disable anytime via **App Preferences → System & Connections → Check for updates on launch**). From 1.30.0, a new installation shows what Draftr sends first and waits for **Continue** before any check. See the [Privacy policy](PRIVACY.md). No speech audio, history, notes, or screen captures leave your computer unless you explicitly connect an AI assistant (which can read your history, meetings and notes, and may send them to its own provider), enable a cloud provider (which sends only the active dictation/selection, scrubbed Prompt Lab project context, active-window Ask Screen screenshot on Windows, or ElevenLabs TTS text), or explicitly submit a voluntary note via **Help & Tour → Leave a comment** or **Report a problem** (`draftr-feedback.sczitzo.workers.dev` — inspectable scrubbed Flight Recorder receipts containing only structural timings/window classes, with zero dictated words, audio, or clipboard text ever captured).
- **Quantum-safe cloud AI connections:** Text, screenshots and audio sent to Claude, OpenAI, Gemini or ElevenLabs, and comments sent to the developer, use a hybrid quantum-safe key exchange (`X25519MLKEM768`) whenever the service supports it. If a strict network blocks these connections, set the environment variable `DRAFTR_CLASSIC_ENCRYPTION` to `1` and restart Draftr. Update checks, downloads and update signatures use classic encryption (`X25519`, `Ed25519`).
- **No automatic screen watching:** Ask Screen (Windows) captures only on explicit user action (button or hotkey) and routes locally to Ollama vision unless you explicitly enable a cloud provider. With Gemini Live, the picture and your voice are sent only after you finish asking, and pressing `Esc` before then sends nothing. If another window would end up in the picture, Draftr refuses to take it.
- **Environment-variable-only API keys:** Optional cloud keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `ELEVENLABS_API_KEY`) are read from environment variables (Windows user env vars or macOS `launchctl` + `0600` private login-agent plist), never persisted to Draftr settings files, and scrubbed from diagnostics logs and crash reports.
- **Prompt Lab project-folder scrubbing:** Nested `.gitignore` rules, secret-file exclusions, inline secret/path redaction, and XML boundary wrapping isolate repository context passed to models.
- **Verified self-updates:** Windows in-app updates enforce HTTPS-only GitHub Releases URLs, reject downgrades and symlinks/reparse points, and verify both `SHA-256` checksums and `Ed25519` signatures before swapping `Draftr.exe` and `draftr-cli.exe`. On macOS, update checks are strictly read-only and open GitHub Releases to download the latest `.dmg`.
- **Isolated local workers & read-only-default MCP:** Native speech and `llama-server` engines run in child processes (bound to Win32 Job Objects on Windows and pipe-EOF / `kqueue` watchdogs on macOS); `Draftr.exe mcp` / `draftr mcp` defaults to read-only access until explicitly enabled by the user.
- **Public CI & build-from-source verification:** Every push and pull request on `main` is compiled and tested publicly in GitHub Actions ([`.github/workflows/ci.yml`](.github/workflows/ci.yml) on Windows MSVC and Apple Silicon macOS, alongside weekly CodeQL analysis). From 1.31.0, GitHub Actions also builds the Windows release downloads, and each release page links to that run. Release downloads publish exact `SHA-256` checksums (plus `Ed25519`-signed `update-manifest.json` on Windows). To run your own source-verified local build instead of prebuilt binaries (note: local builds are source-verified rather than bit-for-bit identical hashes), check out the matching tag (Windows `git checkout v1.32.0` or Mac `git checkout v1.31.2`), then on Windows run `cargo build --release --locked` and copy `target\release\draftr.exe` → `Draftr.exe` and `target\release\draftr-cli.exe` → `draftr-cli.exe` inside the extracted portable folder (or run `package.bat` to also rebuild `draftr-live-input-setup.exe` and `draftr_live_input_service.dll` with `DRAFTR_LIVE_INPUT_PAYLOAD_DIR`, retaining `models/` and `runtime/`), or on Apple Silicon macOS run `bash scripts/build-mac.sh` to build `dist/Draftr-macos-arm64.dmg`.
