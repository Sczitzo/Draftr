---
name: release-delivery
description: Use when packaging, publishing, verifying, or syncing a Draftr Windows release across GitHub, the gh-pages website, and owner-approved Reddit post updates.
---

# Draftr Release Delivery

Follow this 7-step workflow for every owner-approved Draftr release so GitHub, the website, and watched Reddit posts stay aligned with the shipped binaries. Never overwrite the owner's installed `G:\Apps\Draftr\Draftr.exe` or `%APPDATA%\Draftr`.

## 1. Test & Hardware Gates
- Run `cargo test --locked -- --test-threads=4`, `cargo clippy --locked --all-targets`, `cargo build --release --locked`, and `py tools/check_mechanics.py` (pass `--executable <path>` whenever a custom `CARGO_TARGET_DIR` is used; `package.bat` builds into `target\release`).
- Verify new UI controls across all 10 curated themes (and legacy saved palettes) and `480×760` Compact layout, plus isolated live-mic checks when speech or capture changes.

## 2. Version Bump
- Update `Cargo.toml`, `Cargo.lock`, `src/release_notes.rs` (prepend `RELEASES[0]` with custom visuals), `src/tour.rs`, and `src/app.rs`.

## 3. Package, Sign & Smoke-Check
- Run `package.bat` to stage `dist\Draftr\`, sign `dist\update-manifest.json`, and verify with `draftr-sign.exe verify`.
- Run `$p = Start-Process -Wait -PassThru -FilePath .\dist\Draftr\Draftr.exe -ArgumentList "--ui-check", "$env:TEMP\draftr-ui-check"`, assert `$p.ExitCode -eq 0`, and remove the temp folder.
- Build `dist\Draftr-vX.Y.Z-windows-x64.zip` (clamping pre-1980 timestamps if needed) and verify every entry and SHA-256 checksum.

## 4. Refresh Screenshots & Sync GitHub Docs
- Capture native `Classic blueprint` screenshots (isolating `.profile` sidecars in temp):
  ```powershell
  py tools/sync_release_surfaces.py capture-screens --exe dist\Draftr\Draftr.exe --readme-dir docs\images\readme
  ```
- Update `README.md` (download sizes/counts, feature tour, screenshot version label), `CHANGELOG.md`, `SECURITY.md`, and `llms.txt`. Preserve hand-recorded GIFs, crops, historical benchmark labels, and the voluntary-support taco link.
- Run `py tools/sync_release_surfaces.py verify --main-root . --mac-version 1.24.1 --dist dist` and expect `OK`.

## 5. Publish & Verify GitHub Release + About
- Confirm explicit owner approval before pushing or publishing. Verify `git config user.email` and `git log --format="%ae|%ce" origin/main..HEAD` all use `46541128+Sczitzo@users.noreply.github.com`. Commit, tag `vX.Y.Z`, and push `main` + tag.
- Publish `gh release create vX.Y.Z` with `Draftr-vX.Y.Z-windows-x64.zip`, `Draftr.exe`, `draftr-cli.exe`, and `update-manifest.json`.
- Verify the public ZIP **once** via `python -I -B "G:\Apps\Listen\.ai-context\downloads\fetch_zip.py" vX.Y.Z --by <tool> --output "<fresh.zip>"` (never bypass with a direct ZIP download or record a duplicate receipt), verify the public `update-manifest.json` Ed25519 signature, and update GitHub About (`gh repo edit --description`).

## 6. Sync & Verify `gh-pages` Website
- Attach an isolated worktree under `target\wt-gh-pages` tracking `origin/gh-pages`.
- Regenerate `Atelier obsidian` site screenshots + `dictation.webp`:
  ```powershell
  py tools/sync_release_surfaces.py capture-screens --exe dist\Draftr\Draftr.exe --pages-dir target\wt-gh-pages\images
  ```
- Update `index.html`, `guides/*.html`, copy `llms.txt`, and update `sitemap.xml` `<lastmod>`.
- Pass `py tools/sync_release_surfaces.py verify --main-root . --pages-root target\wt-gh-pages --mac-version 1.24.1 --dist dist`, commit and push `gh-pages`, verify HTTP `200` + `vX.Y.Z` on `https://sczitzo.github.io/Draftr/` and `https://sczitzo.github.io/Draftr/llms.txt` (case-sensitive `/Draftr/`), and remove `target\wt-gh-pages`.

## 7. Owner-Approved Reddit Post Updates
- Run `py tools/sync_release_surfaces.py reddit-brief --main-root . --dist dist`.
- Present exact **Before** and **After** drafts for each watched post in `.ai-context/REDDIT-FEEDBACK.md` (keeping benchmark version labels tied to the measured build; use a short owner update comment if Reddit locks body edits on link/image posts).
- **STOP and wait for explicit owner `"yes"`** before posting or editing Reddit. Never bypass Reddit anti-bot or CAPTCHA gates.
