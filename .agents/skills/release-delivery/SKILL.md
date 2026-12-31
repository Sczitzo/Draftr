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
- Update `Cargo.toml`, `Cargo.lock`, `src/release_notes.rs` (prepend `RELEASES[0]` with custom visuals), `src/tour.rs`, `src/app.rs`, and the version's section in `CHANGELOG.md`. GitHub copies that section onto the draft release, and the package build stops without it.

## 3. Let GitHub Build, Then Sign
The files people download are always the ones GitHub built. `package.bat` on the PC is only for trying things out. Never put its files on a release, and never sign them with the release key.
- Open the version bump as a pull request. Changing `Cargo.toml` makes the **Windows package** workflow build and check the whole package. Try that run's `Draftr-windows-x64-unsigned` download before merging, including live-mic checks when speech or capture changed.
- After merging, get the owner's explicit yes, then tag that commit on `main` as `vX.Y.Z` and push only the tag. GitHub builds it again and makes a **draft** release with the full ZIP, the small ZIP without a speech model, `Draftr.exe`, `draftr-cli.exe` and the changelog. Only the owner can see a draft.
- On the PC, check out the tag and run `py tools/release_files.py sign vX.Y.Z`. It refuses files that GitHub's build didn't add, signs `update-manifest.json` with the key that stays on the PC, and adds only that file to the draft. The checked files are in `dist\release-vX.Y.Z`.
- Run `$p = Start-Process -Wait -PassThru -FilePath .\dist\release-vX.Y.Z\Draftr\Draftr.exe -ArgumentList "--ui-check", "$env:TEMP\draftr-ui-check"`, assert `$p.ExitCode -eq 0`, and remove the temp folder.
- When speech or capture changed, repeat the live-mic check with `dist\release-vX.Y.Z\Draftr\Draftr.exe`, because that is the build people get.
- If `sign` stopped after it added the manifest, run `py tools/release_files.py check vX.Y.Z` instead of signing again.
- If a fault turns up now, delete the draft and fix it in the next patch version. Never move a tag, and never swap a file on the draft.

## 4. Refresh Screenshots & Sync GitHub Docs
Work on a new branch from `main`, not on the checked-out tag. The tag itself keeps the previous version's sizes and checksum in its README. That's expected.
- Capture native `Classic blueprint` screenshots (isolating `.profile` sidecars in temp):
  ```powershell
  py tools/sync_release_surfaces.py capture-screens --exe dist\release-vX.Y.Z\Draftr\Draftr.exe --readme-dir docs\images\readme
  ```
- Update `README.md` (download sizes/counts, feature tour, screenshot version label), `SECURITY.md`, and `llms.txt`. Preserve hand-recorded GIFs, crops, historical benchmark labels, and the voluntary-support taco link.
- Run `py tools/sync_release_surfaces.py verify --main-root . --mac-version 1.31.2 --dist dist\release-vX.Y.Z` and expect `OK`.

## 5. Publish & Verify GitHub Release + About
- Finish the draft's title and text with `gh release edit vX.Y.Z --title ... --notes-file ...`. Keep the checksum table and the line that names GitHub's run.
- Confirm explicit owner approval before publishing. Verify `git config user.email` and `git log --format="%ae|%ce" origin/main..HEAD` all use `46541128+Sczitzo@users.noreply.github.com`. The README changes from step 4 come after the tag, because they need the size and checksum of GitHub's ZIP. Merge them, run `py tools/release_files.py check vX.Y.Z`, and only if it passes publish right away with `gh release edit vX.Y.Z --draft=false --latest --verify-tag`.
- Add the Mac download: start the **Mac package** workflow on `main` with the new tag. It builds that tag, signs it (see "Mac signature" below), checks that the app opens over v1.24.1 with its data, and only then adds `Draftr-vX.Y.Z-macos-arm64.dmg` to the published release. Without it, **Open Releases** in the Mac app leads to a page with only Windows files.
- Verify the public ZIP **once** via `python -I -B "G:\Apps\Listen\.ai-context\downloads\fetch_zip.py" vX.Y.Z --by <tool> --output "<fresh.zip>"` (never bypass with a direct ZIP download or record a duplicate receipt), verify the public `update-manifest.json` Ed25519 signature, and update GitHub About (`gh repo edit --description`).

## 6. Sync & Verify `gh-pages` Website
- Attach an isolated worktree under `target\wt-gh-pages` tracking `origin/gh-pages`.
- Regenerate `Atelier obsidian` site screenshots + `dictation.webp`:
  ```powershell
  py tools/sync_release_surfaces.py capture-screens --exe dist\release-vX.Y.Z\Draftr\Draftr.exe --pages-dir target\wt-gh-pages\images
  ```
- Update `index.html`, `guides/*.html`, copy `llms.txt`, and update `sitemap.xml` `<lastmod>`.
- Pass `py tools/sync_release_surfaces.py verify --main-root . --pages-root target\wt-gh-pages --mac-version 1.31.2 --dist dist\release-vX.Y.Z`, commit and push `gh-pages`, verify HTTP `200` + `vX.Y.Z` on `https://sczitzo.github.io/Draftr/` and `https://sczitzo.github.io/Draftr/llms.txt` (case-sensitive `/Draftr/`), and remove `target\wt-gh-pages`.

## 7. Owner-Approved Reddit Post Updates
- Run `py tools/sync_release_surfaces.py reddit-brief --main-root . --dist dist\release-vX.Y.Z`.
- Present exact **Before** and **After** drafts for each watched post in `.ai-context/REDDIT-FEEDBACK.md` (keeping benchmark version labels tied to the measured build; use a short owner update comment if Reddit locks body edits on link/image posts).
- **STOP and wait for explicit owner `"yes"`** before posting or editing Reddit. Never bypass Reddit anti-bot or CAPTCHA gates.

## Mac signature
macOS ties the talk key and paste permissions to who signed the app. Without a key, every version is a new app to macOS and people have to allow it again on two settings pages.
- **Where the key is:** only in the `mac-signing` environment on GitHub (`MAC_SIGN_CERTIFICATE`, `MAC_SIGN_PASSWORD`), and in the owner's password manager. The owner makes it with `scripts/make-mac-signing-key.sh`. Never ask for either value, and never put them in chat, logs or files.
- **Who gets it:** the environment allows only the branch `main` (**Selected branches and tags**) and has the owner as **required reviewer** (with **Prevent self-review** off), so nothing pushed to `main` can use the key before the owner approves that run. The workflow checks the branch, and that the values aren't in the ordinary Actions secrets, where every branch could read them. It can't see to it that the reviewer stays set.
- **Which key it is:** `tools/macos/signer.sha1` holds the certificate's public number. A release stops without that file, without the key, or with another key. The first test version prints the number.
- **Test version:** start **Mac package** on `main` with an empty tag. The signed file stays in that run for 14 days and isn't published. Each one has its own build number, so installing two in a row shows whether permissions survive an update.
- **First signed release:** replace the words about ad-hoc signing in `README.md`, `llms.txt` and the website, and say in the release text that people have to allow Draftr once more on both pages.
- **If the key is lost or stolen:** make a new one, replace both secrets and `signer.sha1`, and tell people to allow Draftr again. A free key can't be cancelled.
- **Decision (2026-12-31, owner):** start with a free key of our own and move to an Apple Developer ID (99 US dollars a year) later. Rejected: staying without a key, and a rule with only the app's or the certificate's name, which anybody could copy.
- **Moving to Apple:** the rule changes, so people have to allow Draftr again. To spare them that, first ship versions with the free key whose rule accepts either this certificate or Apple's anchor with the Team ID, and test on a Mac that a permission given under that rule survives the switch. That only helps people who allowed Draftr under that wider rule, so ship it early if the Team ID is known. The new rule has to name the Team ID, not one certificate, or each renewal breaks permissions. Notarization also needs the hardened runtime, with the microphone and automation entitlements. That also stops other programs on the Mac from loading code into Draftr and borrowing its permissions.
