# Feature Audit Report & Ledger Contract

## 1. Per-Feature Checkpoint Report Template

```markdown
## Feature #<N>: <Feature Name>

### 1. Product Critique & Benchmark
- **Journey Friction (`discover-journey-map`):** <Key moment of truth + where new users stall or feel overwhelmed; label missing user telemetry `Hypothetical`>
- **Wispr Flow / Superwhisper Comparison:** <Concise comparison; explicitly mark verified public facts vs. inferences>
- **PM Verdict (`define-prioritization-framework`):** **`Keep & Polish`** | **`Simplify / Demote`** | **`Merge`** | **`Cut`** *(Advisory)*
  - *Rationale:* <Impact vs. complexity/maintenance cost>

### 2. UX Heuristics Scorecard (`ux-heuristics-review` + `apple-design`)
- **Viewports Inspected:** Desktop (`<WxH>`) + Compact (`480×760`) — `<Inspected (temp cleaned) | Blocked: reason (visual scores Unverified)>`
- **Average Score (10 Heuristics):** `<X.X / 5.0 | Partial: X.X / 5.0 (N/10 verified) | Unverified>`
- **Compact 10-Heuristic Table:** <All 10 heuristics rated `1–5` or `Unverified` with specific controls/states>
- **Top 3 UX Fixes:** <Ordered `P0` / `P1` / `P2`>

### 3. Engineering & Security Review (`project-review` + `ponytail-review`)
- **Tests Run:** `<exact cargo command + pass/fail/ignored counts>`
- **Invariants & Security:** <Status against `AGENTS.md`, `.ai-context/LESSONS.md`, and `security-audit` if applicable>
- **Findings (`file:line`):**
  - **P0 (Blocking):** <None or item>
  - **P1 (High Risk):** <None or item>
  - **P2 (Polish / Bloat):** <None or item>
- **Cross-Model Escalation:** <Not required | Executed via `/paseo-advisor` (summary)>

---
**Checkpoint Decision:** Reply **Fix now**, **Log & next**, or **Dig deeper** before moving to Feature #<N+1>.
```

## 2. Persistent Ledger Schema (`.ai-context/audit/feature-audit-ledger.md`)

Initialize all 13 rows from `references/feature-queue.md` on first run:

```markdown
# Draftr Feature Audit Ledger

| # | Feature | Status | PM Verdict | UX Avg (1–5) | P0 | P1 | P2 | Tests / Evidence | Notes & Owner Decision |
|---|---|---|---|---|---|---|---|---|---|
| 1 | First-Run Onboarding, Spotlight Tour & Setup | Pending | — | — | — | — | — | — | — |
| 2 | Core Dictation, Hotkeys, Lantern, System Tray & Cross-App Paste/Recovery | Pending | — | — | — | — | — | — | — |
| ... | ... | Pending | — | — | — | — | — | — | — |
| 13 | Platform & Power Interfaces (Updater, draftr-cli, MCP, Deep Links, Vibe Coding) | Pending | — | — | — | — | — | — | — |
```
