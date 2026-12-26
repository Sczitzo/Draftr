# Contributing to Draftr

Thank you for your interest in contributing to Draftr! Draftr is a 100% pure-Rust desktop application for 64-bit Windows 10/11 and Apple Silicon macOS (14.2+).

## Prerequisites (Windows 10 / 11 x64)

1. **Rust MSVC toolchain** (`stable-x86_64-pc-windows-msvc` via [rustup](https://rustup.rs/)).
2. **Visual Studio Build Tools** with the **Desktop development with C++** workload and **Windows 10/11 SDK**.
3. **Python 3** is optional for development. It runs the [mechanics checks](tools/check_mechanics.py) and [benchmark tools](tools/benchmark/README.md). Draftr itself does not require Python.

## Prerequisites & Packaging (macOS 14.2+ Apple Silicon `arm64`)

1. **Rust toolchain** (`stable-aarch64-apple-darwin` via [rustup](https://rustup.rs/)).
2. **Xcode Command Line Tools** (`xcode-select --install`) and **CMake** (`brew install cmake`) for building the static Metal `draftr-whisper-worker`.
3. Clear any shell `http_proxy`/`https_proxy` variables before running loopback tests (`cargo test --locked`), and run `bash scripts/build-mac.sh` to package `dist/Draftr.app` and `dist/Draftr-macos-arm64.dmg`.

## Development Setup & Verification

Clone the repository and run the full offline unit-test suite and release build in PowerShell:

```powershell
git clone https://github.com/Sczitzo/draftr.git
cd draftr
cargo test --locked
cargo build --release --locked
```

> **Note:** If a local `http_proxy` or `https_proxy` environment variable interferes with loopback (`127.0.0.1`) HTTP tests, clear those proxy variables in your shell before running `cargo test --locked`.

### Additional Checks by Change Area

- **Benchmarks and download sizes.** Follow the [benchmark guide](tools/benchmark/README.md) and record the exact release and test settings. Report key-release timing separately from speech processing speed. Check the public ZIP and extracted files against the [versioned report](tools/benchmark/v1.20.1.md). Keep clipboard contents, local paths and raw session files private.

- **UI, theme, or layout changes:** Run the automated native UI check (covering `Sidebar` / `Writer's desk` / `Compact 480×760` layouts and `Dictation Only` mode) and remove the temporary folder afterward:

  ```powershell
  Start-Process -Wait -PassThru -FilePath .\target\release\draftr.exe -ArgumentList "--ui-check", "$env:TEMP\draftr-ui-check"
  Remove-Item -Recurse -Force "$env:TEMP\draftr-ui-check"
  ```

  If you add new theme tokens or status/badge colors, verify `theme::tests::all_themes_meet_wcag_aa_contrast` passes across all 10 curated themes (and legacy saved palettes).

- **Whisper speech changes:** Also run the live Whisper smoke test and confirm zero lingering `whisper-server` processes:

  ```powershell
  cargo test --locked --bin draftr whisper_server_live_smoke -- --ignored --nocapture
  ```

- **Release binary or mechanics changes:** Verify parity with [`mechanics.json`](mechanics.json):

  ```powershell
  python tools/check_mechanics.py --report "$env:TEMP\draftr-mechanics-report.json"
  ```

## Project Guardrails

- **100% Pure Rust UI & Runtime:** Keep `draftr` pure Rust with zero WebView2, Electron, Tauri, Node.js, or Python runtime dependencies.
- **Permissive Licenses Only:** New crates or adapted code must use permissive licenses (`MIT`, `Apache-2.0`, or `BSD` — never `GPL`, `AGPL`, or `MPL-2.0`) and be recorded in [`NOTICE.md`](NOTICE.md). GitHub checks this with `python tools/check_licenses.py`.
- **Privacy & Zero Telemetry:** Never store API keys on disk or log draft/user prose into `diagnostics-log.txt`.
- **Keep `src/` Formatting Clean:** Do not run `cargo fmt` across unrelated files; keep diffs focused on your change.

## Finding Starter Issues & Opening a Pull Request

1. Browse open issues labeled [`good first issue`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) or [`help wanted`](https://github.com/Sczitzo/draftr/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22).
2. For larger features or architectural changes, open a [Feature Request](https://github.com/Sczitzo/draftr/issues/new/choose) first to confirm scope.
3. Fork the repository, create a focused branch, add unit tests for new behavior, and verify `cargo test --locked` passes.
4. Open a pull request against `main` using the PR checklist.
