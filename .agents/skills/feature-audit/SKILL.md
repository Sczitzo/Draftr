---
name: feature-audit
description: Use when running or resuming Draftr's sequential feature-by-feature product, UI/UX, and engineering audit across screens, workflows, and platform interfaces.
---

# Draftr Feature-by-Feature Audit

Sequential checkpoint audit judging each Draftr feature against a public Windows product bar competing with Wispr Flow and Superwhisper: effortless first-60-second dictation up front, power tools tucked behind progressive disclosure.

## Skill Stack

| Lens | Skills Invoked | Purpose |
|---|---|---|
| Product | `discover-journey-map`, `define-prioritization-framework` | Journey friction, `Keep & Polish` / `Simplify / Demote` / `Merge` / `Cut` |
| UI / UX | `ux-heuristics-review`, `apple-design` | 10-heuristic `1–5` scorecard, Desktop vs. `480×760` Compact craft |
| Engineering | `project-review`, `ponytail-review`, `security-audit`, `/paseo-advisor` | `AGENTS.md` / `LESSONS.md` invariants, tests, bloat, security, cross-model check |

## Pre-Flight Check

1. Run `git status --short`. If uncommitted changes exist, ask whether to audit the working tree or committed `HEAD` (use a clean `git worktree` if auditing `HEAD`) before proceeding.
2. Read `.ai-context/LESSONS.md`, `.ai-context/DECISIONS.md`, `references/feature-queue.md`, and `.ai-context/audit/feature-audit-ledger.md` (initialize it if missing) to locate the next `Pending` feature.

## Checkpoint Sequence (Strictly One Feature Per Pause)

1. **Code & Tests:** Inspect mapped files in `references/feature-queue.md`, check `AGENTS.md` invariants, and run targeted `cargo test --locked` checks covering those modules.
2. **Live Visual Evidence (UI features):** Ensure `draftr.exe` matches the audited source, then capture Desktop (`--layout desk`) and Compact `480×760` (`--layout compact`) via `Start-Process -Wait -PassThru` (`--screenshot`, `--ui-check`, `--page <key>`, `--screenshot-lantern`). Inspect PNGs with `read_file` and clean temp files afterward.
3. **Run All 3 Lenses:**
   - **Product:** Map friction (`discover-journey-map`) and evaluate `Keep & Polish` / `Simplify / Demote` / `Merge` / `Cut` (`define-prioritization-framework`, excluding research-only Kano; label missing user telemetry `Hypothetical`). Compare concisely with Wispr Flow / Superwhisper (verify public claims via `search_web` when needed).
   - **UX:** Run `ux-heuristics-review` across both viewports plus an `apple-design` spot-check.
   - **Engineering:** Run `project-review` + `ponytail-review`. Run `security-audit` when touching keys, clipboard, IPC, network, or updates, and run `/paseo-advisor` on `[High-Risk]` features.
4. **Log & Stop:** Report per `references/report-template.md`, update `.ai-context/audit/feature-audit-ledger.md`, and **STOP** to ask: **Fix now**, **Log & next**, or **Dig deeper**. Never edit codebase/build files or advance to Feature `N+1` without approval.

## Red Flags — Stop and Correct

- Batching features or skipping screenshots/tests—even if asked to rush, refuse to log it as a `feature-audit` (offer an un-scored code read instead)
- Scoring UI from code alone or skipping `480×760` Compact inspection
- Softening `Simplify / Demote`, `Merge`, or `Cut` verdicts (log owner overrides in `Notes & Owner Decision`, never the verdict)
- Claiming competitor behavior or passing tests without live verification
