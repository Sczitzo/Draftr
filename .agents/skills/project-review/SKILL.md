---
name: project-review
description: Review changes to the Rust Listen Windows app using the AGENTS.md checklist, cargo test/clippy checks, and Windows manual verification.
---

# Listen (`listen-rs`) Code Review

1. From the repository root, read `AGENTS.md`, `.ai-context/LESSONS.md`, and relevant entries in `.ai-context/DECISIONS.md`. Keep the review read-only.
2. Inspect staged, unstaged, and in-scope untracked changes (`git diff`, `git diff --cached`, `git ls-files --others --exclude-standard`). Run `cargo test --locked` (clearing `http_proxy`/`https_proxy` if needed for loopback SSE tests) and advisory `cargo clippy --locked --all-targets`. Run `python tools/check_mechanics.py` if mechanics or the release binary changed. Record exact commands, pass/fail counts, and any skipped checks.
3. Pair with `$ponytail-review` for standard diffs. For changes to `src/engine.rs`, `src/winput.rs`, `src/clipboard_paste.rs`, `src/cleanup.rs`, `src/lantern.rs`, `src/storage.rs`, `src/updater.rs`, or `package.bat`, recommend an independent cross-model pass via `/paseo-advisor` (or `/paseo-committee`) with the exact diff scope and checklist.

Report concisely in plain English using these four headings (include `file:line` references and concrete user impact; mark empty sections `None`):

- **P0 (Blocking)**
- **P1 (High Risk)**
- **Advisory Lint Notes**
- **Required Manual Checks**
