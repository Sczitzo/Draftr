# Draftr (`draftr`) Repository Guidelines

100% pure-Rust Windows dictation, command mode, Prompt Lab, and meeting notetaker (`src/main.rs`, `src/bin/draftr_sign.rs`). Read `.ai-context/LESSONS.md` and `.ai-context/DECISIONS.md` before substantive changes.

## Release Delivery

- Follow [`.agents/skills/release-delivery/SKILL.md`](.agents/skills/release-delivery/SKILL.md) and `python tools/sync_release_surfaces.py` for every approved Draftr release.
- Test the build, push the matching source and version tag to GitHub, publish the Windows downloads and signed update manifest, and verify the public downloads and Ed25519 signature before reporting delivery.
- Sync all public surfaces in the same release workflow: refresh native screenshots and specs/feature lists on GitHub (`README.md`, `CHANGELOG.md`, `SECURITY.md`, `llms.txt`, Release notes, GitHub About) and the `gh-pages` website (`index.html`, `guides/*.html`, `llms.txt`, `sitemap.xml`, `images/`), passing `python tools/sync_release_surfaces.py verify`.
- Prepare exact **Before** and **After** update drafts for the watched Reddit posts in `.ai-context/REDDIT-FEEDBACK.md` (using `python tools/sync_release_surfaces.py reddit-brief`) and wait for explicit owner `"yes"` before editing or posting on Reddit.
- Keep test builds in an isolated location. Leave the installed copy alone and let the owner choose when to install the published update through Draftr's in-app updater. If publication or verification is blocked, report the blocker and keep the update pending.

## Code Review Checklist

Apply this checklist in `$project-review`, `$ponytail-review`, and independent cross-model reviews.

- **Review Scope:** Check `git diff`, `git diff --cached`, and `git ls-files --others --exclude-standard` across `src/`, `tools/`, `Cargo.toml`, `build.rs`, `package.bat`, `mechanics.json`, `.github/`, `AGENTS.md`, and `.agents/`. Exclude `target/`, `dist/`, `docs/images/`, and `tools/__pycache__/` unless directly touched.
- **Verification Gate:**
  - Required: `cargo test --locked` (clear `http_proxy`/`https_proxy` if a sandbox proxy breaks `cleanup::local_tests::retry_backoff_and_cancellation_and_streaming` on `127.0.0.1`). Baseline: 1,155 passed, 0 failed, 10 ignored (`draftr`: 959; `draftr-cli`: 187; `draftr-sign`: 9). When changing Whisper speech code, also run `cargo test --locked --bin draftr whisper_server_live_smoke -- --ignored --nocapture` and confirm 0 lingering `whisper-server` processes.
  - Release/mechanics (when release binary or `mechanics.json` changes): `cargo build --release --locked` and `python tools/check_mechanics.py`.
  - Advisory (non-blocking): `cargo clippy --locked --all-targets` (65 pre-existing warnings) and `cargo fmt --check` (repo is not rustfmt-clean; avoid unrelated reformatting).
- **Top Regression Invariants (check against `.ai-context/LESSONS.md` & `DECISIONS.md`):**
  1. *Delivery & Clipboard:* Paste/type once into the original target window/control (never shell surfaces or stale focus); fail fast on elevated/UIPI targets (e.g., `Taskmgr.exe`); restore clipboard snapshots safely and reconcile stale/untouched `PENDING` recovery so one missed paste never locks out future dictations; preserve `target_is_ours` routing.
  2. *Speech, Prompt Lab & Cleanup:* Never lose drafts or notes; route rejected/canceled Step 2 rewrites to `view.retained` (not `state.archived`); keep cleanup safety guards + `strip_vocal_fillers` fallback; route startup warming, recording-start pre-warming, and inference through one `uses_builtin_local_ai(&s)` helper (never preload Ollama when `Auto` selects Built-in AI); compare `CategoryStyleConfig` against `default_for(cat)` on LLM fields only so live `precleaned` chunks stay active; restrict cloud retries to connect errors under one shared deadline so paid POSTs never duplicate; keep `WhisperServerEngine` on fixed startup `-ac 512` + `-ng` + `127.0.0.1` + `JobGuard` + `<= 8.5 s` chunks and **never** pass per-request `audio_ctx` (corrupts `whisper.cpp b5907`); default `speech_language` to `"en"` (never force `-l auto` on multilingual Whisper models).
  3. *Windows UI & Shortcuts:* Guard pre-render shortcuts (`Ctrl+Enter`) against focused multiline `TextEdit` boxes; draw checkmarks/chevrons with `egui::Painter` instead of missing-glyph Unicode (`✓`, `▾`); never place `Frame::default().show(...)` inside `Layout::right_to_left` (paint clipped badges with `egui::Painter` / `allocate_exact_size`) and set `.default_height`/`.max_height` on modal `egui::Window`s; keep primary CTAs pinned above the fold at `480×760`; preserve Lantern DWM transparency (`CreateRectRgn(0, 0, -1, -1)`) and no-focus-steal behavior.
  4. *Privacy, Storage & Packaging:* Keep API keys in env vars only and out of logs/diagnostics; keep `history.1.jsonl` + `history.jsonl`, `app-icons.json` (isolated in preview/tests and cleared with `clear_history()`), and legacy workspace files readable; package atomically (`move` before delete) with SHA-256 and Ed25519 verification. `package.bat` stages files in `dist\Draftr\`. Use the Release Delivery workflow for the installed app.
  5. *Three-Layer Reset & Handoff Hygiene:* Every destructive clear, reload, or cross-thread handoff must list and test all three layers together — primary + derived disk files, active background workers/event order, and cached UI state.
- **Manual Verification Checklist (beyond `cargo test`):** Real mic capture/release and Quiet mode, global hotkeys and Command Mode, cross-app focus and single/multiline paste in a live editor, Lantern click-through/dodge/transparency on Windows, tray quick actions + hide/Quit, and `package.bat` / updater swap when packaging changes.

## Porting & Dependency Guardrails

- **100% Pure-Rust UI & Runtime:** Keep `draftr` pure Rust with zero WebView2, Electron, Tauri, Node.js, or Python runtime dependencies (preserving the existing bundled native speech runtime and Windows APIs).
- **Zero-Delay Capture & Motion Hygiene:** Keep global hotkey triggers, capture/overlay open-close, and Command Mode transitions instant (zero entrance/exit animation delay). Keep any subtle visual feedback (`egui` hover/active states, Lantern pulse) non-blocking and under `150ms`, and never apply web/CSS/React UI skills or MCPs to this repo.
- **Permissive Licenses & Attribution:** Only add dependencies or adapt logic under permissive licenses (`MIT`, `Apache-2.0`, `BSD` only — never `GPL`/`AGPL`/`MPL-2.0`). Record exact upstream repo URL, commit/version, and license in `NOTICE.md`, and never reuse third-party branding.
- **Untracked Reference Repos:** Keep `/_refs/` listed in `.gitignore` and never commit cloned reference trees.
- **UI Smoke & Contrast Verification:** When UI changes, run `Start-Process -Wait -PassThru -FilePath .\target\release\draftr.exe -ArgumentList "--ui-check", "$env:TEMP\draftr-ui-check"` (remove the temp folder afterward) AND verify new controls across all 10 themes (and legacy saved palettes, extending `theme::tests::all_themes_meet_wcag_aa_contrast` for any new badge/status color), keyboard navigation, and the `480×760` Compact layout.
