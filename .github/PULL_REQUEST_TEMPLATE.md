## Summary

<!-- Describe what changed and why. Link any related issue below. -->

Related issue: #

## Verification

- [ ] `cargo test --locked` passes
- [ ] `cargo build --release --locked` succeeds (if release or packaging paths changed)
- [ ] UI check ran and passed (if UI, themes, or layouts changed): `Start-Process -Wait -PassThru -FilePath .\target\release\draftr.exe -ArgumentList "--ui-check", "$env:TEMP\draftr-ui-check"`
- [ ] Compact `480×760` layout and 18-theme WCAG AA contrast verified (if UI changed)
- [ ] `python tools/check_mechanics.py` passes (if speech/timing/mechanics changed)

## Guardrails Checklist

- [ ] Pure Rust only (no WebView2, Electron, Tauri, Node.js, or Python runtime dependencies added)
- [ ] Any new crate uses a permissive license (`MIT` / `Apache-2.0` / `BSD`) and is documented in `NOTICE.md`
- [ ] No secrets, API keys, user prose, or binary artifacts committed
