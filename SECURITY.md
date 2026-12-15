# Security Policy

## Supported Versions

The current Windows release is [v1.23.1](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1). `Draftr.exe` is not code-signed, so Windows SmartScreen will warn you on first launch — compare the ZIP with the [published checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1) before choosing **More info → Run anyway**.

| Version | Supported |
| --- | --- |
| `1.23.1` | Current Windows release |
| `< 1.23.1` | Please update via Draftr's in-app updater or the [latest release](https://github.com/Sczitzo/draftr/releases/latest) |

## Reporting a Vulnerability

**Please do not open a public GitHub issue for security vulnerabilities.**

Report vulnerabilities privately through GitHub Security Advisories:

- [Open a private security advisory](https://github.com/Sczitzo/draftr/security/advisories/new)

Include:
1. Affected Draftr version (`Settings → System`) and Windows version/build.
2. Steps to reproduce or a minimal proof of concept.
3. Expected vs. observed impact (for example: unintended network call, credential exposure, update verification bypass, or cross-process lock/IPC issue).

You will receive an acknowledgment as soon as the report is reviewed, along with coordinated remediation and credit (if desired) once a fix is released.

## Security & Privacy Architecture

- **Offline-first by default:** Speech recognition, file transcription, meeting recording, history, drafts, notes, dictionary rules, and snippets stay locally in `%APPDATA%\Draftr` with zero telemetry.
- **Outbound network boundaries:** By default on launch, Draftr performs a read-only update check against `https://api.github.com/repos/Sczitzo/draftr/releases/latest` (disable anytime via **Settings → System → Check for updates on launch**). No speech audio, history, notes, or screen captures leave your PC unless you explicitly trigger a model/runtime download, enable a cloud provider (which sends only the active dictation/selection, scrubbed Prompt Lab project context, active-window Ask Screen screenshot, or ElevenLabs TTS text), or explicitly submit a voluntary note via **Help & Tour → Leave a comment** (`draftr-feedback.sczitzo.workers.dev`, added on `main` for `v1.23.2`).
- **No automatic screen watching:** Ask Screen captures only on explicit user action (button or hotkey) and routes locally to Ollama vision unless you explicitly enable a cloud provider.
- **Environment-variable-only API keys:** Optional cloud keys (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `ELEVENLABS_API_KEY`) are read from environment variables, never persisted to settings files, and scrubbed from diagnostics logs and crash reports.
- **Prompt Lab project-folder scrubbing:** Nested `.gitignore` rules, secret-file exclusions, inline secret/path redaction, and XML boundary wrapping isolate repository context passed to models.
- **Verified self-updates:** In-app updates enforce HTTPS-only GitHub Releases URLs, reject downgrades and symlinks/reparse points, and verify both `SHA-256` checksums and `Ed25519` signatures before swapping `Draftr.exe`.
- **Isolated local workers & read-only-default MCP:** Native speech and `llama-server` engines run in child processes bound to Win32 Job Objects; `Draftr.exe mcp` defaults to read-only access until explicitly enabled by the user.
