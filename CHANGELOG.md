# Changelog

All notable changes to Draftr are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.32.0] - 2026-12-31

### Mac

- Updates keep your permissions. Draftr for Mac is now signed with its own key, so macOS can tell that an update is still Draftr. The key is new, so **you have to allow Draftr once more after this update**. In System Settings, open Privacy & Security, and on two pages remove Draftr with the minus button and add it again with the plus button. The pages are **Input Monitoring** and **Accessibility**. macOS 27.0 to 27.2 calls the second one **Device Control and Data Access**, and 27.3 or later calls it **System & App Protection Override**. macOS may ask for the microphone again too. Later updates signed with the same key keep working without that.
- Draftr says when macOS is blocking your talk key, pasting or the microphone. The message is on Home, with a button that opens the right page in System Settings and the steps for your version of macOS. It goes away once you allow it. Before, the talk key just did nothing.
- Draftr asks macOS for the permissions it can, one at a time, and only after you have read its privacy screen. **Ask again** repeats the question for the talk key. macOS asks for the microphone only once, so after a no Draftr shows you where to turn it on.
- **Not now** shrinks the message to one line and stays that way after a restart, so Draftr doesn't ask at every start.
- When only your talk key is blocked, Draftr sends you to **Input Monitoring**, the second page macOS has for it. An update can leave an old entry there that looks on and still blocks Draftr, so the steps say to remove it and add Draftr again.
- Draftr notices a changed permission while it is open. macOS gives an open app its old answers, so Draftr now looks them up in a new process each time.
- Settings lists the microphone and the talk key permission and whether each is on. It also opens the page for call audio, which macOS doesn't let Draftr check.
- The main window opens while macOS asks about the microphone. It could stay hidden until you answered.

### Everywhere

- In a small window, the first launch no longer cuts off the words on its "try it" page.

### Windows

- If you choose **Not now** in the speech setup, it no longer opens again each time Draftr starts. Your talk key and the **Set up speech** button still open it.
- Settings has a **Repair** button when the speech model you use doesn't start. It checks the model's file, and downloads it again only if it is damaged.
- **Check for missing words** no longer shows just because a fan or other steady noise kept running after you stopped talking.

## [1.31.2] - 2026-12-28

### Mac

- Draftr for Mac is current again. This download was added on December 31, built from the same source as Windows 1.31.2. The last Mac version was 1.24.1. Still Windows only: Ask Screen, the Cohere and Parakeet speech models, pausing media while you dictate, and updating inside the app.
- To upgrade, download it from the [release page](https://github.com/Sczitzo/Draftr/releases/tag/v1.31.2) and replace the app. macOS may ask for the microphone and Accessibility permissions again.

### Windows

- Tighten keeps "like" when it is a real word. It could turn "I like it" into "I it". Some extra "like"s with no comma around them now stay in too.
- "Keep my words" (called "Keep words" in the Original style) can take out one filler and leave another. Before, one kept filler could throw away the whole tidied version.
- AI cleanup no longer adds an emoji or a code block that you didn't say. If the AI adds one, Draftr uses its basic cleanup, which keeps your words.
- Writing-model test scores say when they are incomplete, when they can't be compared with the others, and when models tie for the top score.
- The writing test is fairer to lists and fillers, and it now has 14 samples. Older scores say "Not comparable" until you test the model again.
- In Command deck and The Line, words in the Before and After view are no longer pulled apart to fill the line.

## [1.31.1] - 2026-12-27

### Windows

- AI cleanup keeps "er" when it is a word. It could be deleted as a hesitation, but it means "he" in German and "there" in Dutch. Set your speech language to German or Dutch to be sure. With Auto-detect, the words around it decide.
- With high contrast on, the speech setup shows each new page at once. A page could stay blank for many seconds.

## [1.31.0] - 2026-12-27

### Windows

- There is now a small Windows download without a speech model. Draftr offers to get one for your language when you first open it. The full download still has speech inside.
- GitHub now builds the Windows downloads from the public source code, and each release page links to the run that made them.
- Downloads of speech and built-in AI models carry on where they stopped after a dropped connection. If you quit Draftr, start the download again and it uses what was saved. They used to start over. Pressing **Cancel** still removes the unfinished file.
- Draftr tries again by itself when a download's connection drops, and checks for enough disk space before it starts.
- When a download fails, the message says what went wrong and, if the connection dropped, how much is saved.
- New first launch. After the privacy summary, Draftr asks which language you speak, gets a speech model that knows it if it needs one, and lets you try your voice before you start. It keeps going if you close the window. If you quit, the setup opens again next time and the download can carry on. On a PC without a graphics card, or with Windows animations off, the picture stays still.
- If Draftr finds no speech model, as after deleting the folder it was in, it offers to download one instead of only saying that speech is unavailable.
- When the speech language is set to Japanese, Chinese or Korean, Draftr's own windows show your words with your computer's font for it. They used to show empty boxes.
- If no speech model works yet, Draftr uses the one you download as soon as it arrives. If one already works, you still choose when to switch.

## [1.30.0] - 2026-12-27

### Windows

- New Windows downloads come with Cohere Transcribe 2.0 Nano for speech, which made fewer mistakes than Parakeet in our test and knows 14 languages. Draftr's language menu lists 12 of them. It doesn't show words while you speak. Updating inside Draftr keeps the model you have. If you unpack the new download somewhere else and delete the old folder, you get Cohere. Parakeet is now an optional download in the speech settings.
- The list of speech models now opens with a recommendation for the language you speak, next to the model you use. It says when to keep yours, which one shows words while you speak, and when another makes fewer mistakes or is quicker. The scores are from public tests of recorded reading and come with Draftr, so nothing is sent, and nothing downloads or switches by itself. Windows only for now.
- Long dictations with Cohere are heard in longer pieces, so short words are less often misheard or dropped. If a part comes back blank, Draftr listens to it again.
- If Draftr still can't make out about a second or more of a dictation, it shows **Check for missing words** after your text arrives.
- German and Portuguese dictations keep the word "um", as in "um drei Uhr" or "um carro". Draftr used to delete it as a filler word. English dictations still lose it.
- Times after a day or an event get a colon, so "Thursday at three forty-five" becomes "Thursday at 3:45". Draftr never adds AM or PM that you didn't say.
- On Windows, each speech model shows its public test score. Every one shows its license.
- **Top benchmarked** is now **Fastest in your tests** for speech models, and needs two tested models. The four test sentences can show speed, but nearly every model gets them right.
- New installations first show what Draftr sends, and when. Nothing is sent until you choose **Continue**, and you can turn off the launch update check there.
- On Windows, the live dictation setup now says that it adds an input method and asks for administrator approval.
- All four Draftr files for Windows show the product name and version in their properties.
- Comments and problem reports that you send are deleted after 12 months.
- Added a [privacy policy](PRIVACY.md), a [code signing policy](CODE_SIGNING.md) and steps for removing Draftr from Windows.

## [1.29.1] - 2026-12-24

### Windows

**Prompt Lab**

- Prompt Lab no longer throws away a good rewrite because it moved or reworded one of your rules. If a rule is no longer there word for word, Draftr asks the AI that scores the rewrite to check it. This is part of the normal scoring step, so it adds no extra AI call.
- Rewrites that plainly break a rule are still refused, such as "do not delete my files" turned into "delete my files", a changed limit, or a made-up file location. Your text stays as it was.
- **Refine** (called **Improve** on the new Command deck and The Line pages) and **Rewrite from scratch** now look for real gaps: what to check first, what to do when a step fails, when to stop and ask, and what to report back. They are told to keep your bans, limits and approval steps in your own words.
- A longer version of a prompt that was already ready to use is now kept when it scores higher.
- Long prompts scored by an AI on your PC fit more often instead of ending with "Input is too long".

## [1.29.0] - 2026-12-23

### Windows

**Command deck and The Line**

- Every page is now drawn for these two styles: Home, Rewrite, Prompt Lab, Meetings, Notes, Tasks, History, Words, Snippets, Style, Insights, Settings and Help. **Original** looks and works as before.
- If you already use one of these styles, you see the new pages after updating. To go back to the pages you had, open **Settings → Look → Style** and set **Pages** to **Classic**.
- While you talk, **Home** shows your words in large text. They stay for a few seconds afterwards with a **Copy** button, and longer if the paste did not work.
- **Meetings** and **Notes** keep a slim list beside the one you have open. Canceling a live recording asks first.
- **History** can show one app, or only the entries Draftr fixed. **Help** answers common questions.
- These styles now make a sound only for your microphone, your text and errors. Clicks, page changes and picking a style are silent.

## [1.28.0] - 2026-12-23

### Windows

**Styles**

- Add two new styles, **Command deck** and **The Line**, in **App Preferences → Look & Mode → Style**. **Original** stays the default and looks the same as before. Each new style has its own character, floating bar, recorded sounds, and day and night colors, and every feature works in all three.
- In the two new styles, **Home** shows your week, your last words, open tasks and quick switches. A speaker button in the menu turns all sounds on or off.

**Ask Screen**

- Ask Screen with Gemini Live sends the picture and your voice only after you finish asking. Pressing **Esc** before then sends nothing. Longer questions can take longer to answer, because everything is sent at the end, so they also get more time before Draftr gives up.
- If you change the AI service, its model, or cloud permission while asking, nothing is sent and Draftr says why.
- Once Gemini Live has your whole question, a failure shows an error instead of asking again, so one question is not charged twice.
- Draftr refuses an Ask Screen picture that would include another window, such as a notification, and asks you to move it.
- Answers that stop early are marked incomplete on the card, the Lantern, Copy, and Prompt Lab. Dismissed or canceled answers no longer come back.
- Opening Settings while Ask Screen is listening or thinking no longer loses the answer.
- **Hide reply after** is now **Close floating bar after**. The timer closes only the floating bar, and the answer stays in Draftr until you dismiss it. The AI service now appears above it.

**Meetings**

- Summaries, action items, follow-up emails and the other meeting skills read the whole transcript. Before, the skills saw only about the first 8 minutes of a call. A long meeting is read in parts, with progress shown.
- A recording continues when you change headphones, speakers or microphone during a call, and Draftr tells you when something can no longer be recorded.
- Dictation, Command Mode and Ask Screen work while the summary of a finished meeting is being written.
- Google Meet tabs titled "Meet - …" are recognized as calls.
- Audio imports keep the part that could be read from damaged or unfinished recordings, marked as partial.

**Dictation and text**

- Spoken numbers, prices, ranges and times are no longer added together or changed by mistake, and sentences such as "I'll delete that" no longer erase what you said.
- Saved names keep their spelling when they own something ("Draftr's"), and **Formal** style keeps questions in order.
- Shortcuts sent by key remappers and macro tools record again.

**AI services**

- OpenAI switched off `gpt-5` and `gpt-5-mini` on 2026-12-11. Draftr now uses `gpt-6.1-terra` and replaces those two in saved settings. You can also pick GPT-6 Luna or GPT-6.2 Sol.
- Canceling a local AI request stops it right away, and messages about a slow or missing AI name the real cause.
- Claude scoring works with the newer Claude models, and a new API key is used right away instead of after a restart.
- Connections to Claude, OpenAI, Gemini, ElevenLabs and feedback now prefer a key exchange designed to resist future quantum computers (`X25519MLKEM768`) and use the classic one with services that don't support it. If your network blocks these connections, set `DRAFTR_CLASSIC_ENCRYPTION=1`. Updates and model downloads are unchanged.

**Saved work and the app window**

- A damaged or briefly locked dictionary, style, favorites or recipe file no longer leads to your saved entries being replaced by an empty list. Draftr sets a damaged file aside and tells you.
- Prompt Lab keeps drafts that could not be saved, and Undo keeps working in the Dictionary after a save fails.
- Read-aloud plays to the end without clicks between parts.
- Closing Draftr to the tray while it is maximized keeps it hidden.
- Folder names with accents no longer crash path checks, and more GitLab keys are hidden in problem reports.

## [1.27.3] - 2026-12-22

### Windows

- Upgrade the bundled Windows speech runtime to **`transcribe.cpp v0.6.0`** (`contract.json` SHA/ABI verification with safe `v0.4.2` fallback), adding custom Dictionary priority vocabulary boosting (up to 64 terms on `v0.6.0`), language filtering, runaway-repetition tail trimming, and targeted GPU-to-CPU failover.
- Add safe post-update runtime auto-sync (`--after-update`) plus a 1-click **Update Speech Engine** banner in **App Preferences → Voice & AI**, automatically upgrading existing installs from `v0.4.2` to `v0.6.0` (verified by pinned SHA-256 and `contract.json`, activating immediately when idle or deferred cleanly until idle/restart).
- Add three optional on-demand local `transcribe.cpp` speech model downloads in **App Preferences → Voice & AI → Change** (all SHA-256 pinned): **Parakeet Ultra 0.6B (Q8_0)** (25 European languages, `CC-BY-4.0`), **Cohere Transcribe 2.0 Nano (Q8_0)** (14 languages, `Apache-2.0`), and **Qwen3-ASR 1.7B (Q5_K_M)** (30+ languages, `Apache-2.0`, auto-unloads from GPU when idle).
- Redesign **Dictionary & Snippets** into a fast list-first workbench with collapsed add drawers, inline Preset pack **Add N words** / top-pinned **Undo** banner, inline `"From presets"` badges, and private local repeated-phrase snippet suggestions (SHA-256 fingerprinted dismissals cleared with `Clear history`).
- Add a focus-restoring **Quick Snippet Launcher** accessible from the Lantern Action Pill, system tray, and Command Palette (restoring Win32 target focus before hiding the popup and delivering snippets cleanly into the active app).

## [1.27.2] - 2026-12-21

### Windows

- Replace the curated 10-theme shelf with **8 blind-calibrated Tactile 3D Studio themes** (4 Dark: `Midnight beacon`, `Titanium black`, `Arctic fjord`, `Walnut & brass`; 4 Light: `Gilded ledger`, `Rose quartz`, `Cotton press`, `Kiln clay`) featuring GPU-cached `256×256` material textures (`CopperplateStipple`, `BrushedMetal`, `WoodLeather`, `VellumFiber`), distinct full-canvas studio backdrop motifs, `84%` smoked-glass Dark cards with Machined 3D bevels, `92%` frosted-vellum Light cards with crisp soft-lift shadows, Hero Console & Lantern craft accents with uncluttered secondary cards, and verified WCAG AA & Lantern AAA contrast.
- Move **`High contrast`** into its own dedicated 1-click Accessibility switch under **App Preferences → Look & Mode** (`Settings.high_contrast` / `effective_theme()`) while preserving full backward compatibility for all previously saved themes and serde aliases.

## [1.27.1] - 2026-12-21

### Windows

- Make single-key dictation gestures default out of the box on one customizable key (`Right Ctrl` by default): hold to talk, double-tap for hands-free, tap once to clean up or twice for raw text, press `Esc` to discard, and triple-press while idle to open quick actions.
- Retire the redundant Clean & Paste shortcut row (safely preserving and ignoring any legacy `clean_hotkey` in `settings.json`), replace the dense Smart Taps text with a visual gesture cheat-sheet and 1-row live Pill state preview, fix the truncated `"After dictation"` dropdown, and tuck optional direct shortcuts behind a disclosure toggle.
- Replace the triple-press system tray popup with a native pure-Rust `384×114` non-focus-stealing (`WS_EX_NOACTIVATE`) **Lantern Voice & Action Pill** featuring 3D mechanical keycaps, a 5-bar vocal formant voice orb, Page 0/1 quick-action chips (`Polish`, `Concise`, `Bullets`, `Reply...`, `Ask`, `More >` / `Snippets`, `Scratch`, `To Lab`, `Quiet`, `Meetings`), non-destructive **Safe Reply Review** (preview, copy, or insert into your current compose field without overwriting incoming messages), taskbar-tab suppression (`ITaskbarList::DeleteTab`), and an `8 px` work-area margin clamp.
- Guard Command Mode and Action Pill synthetic `Ctrl+C` selection copy against Windows Terminal (`CASCADIA_HOSTING_WINDOW_CLASS`) and console windows so running commands never receive accidental `SIGINT`, prevent synthetic `Ctrl+C` from aborting Hold-to-speak voice edits, and pair `CoInitializeEx` with RAII `CoUninitialize`.

## [1.27.0] - 2026-12-21

### Windows

- Start bundled English dictation on the CPU while Vulkan GPU speech prepares the same local model, then automatically close the CPU standby once the GPU worker is ready (falling back to CPU automatically if GPU acceleration fails, or set `DRAFTR_SPEECH_GPU=0` for CPU-only mode).
- Reuse completed recognition and cleanup during long dictations, preserve questions and statement endings across Smart Taps pauses, keep spoken revisions available with a double tap, and preserve explicit time corrections in cleaned text.
- Recheck clipboard ownership and sequence before sending Ctrl+V to avoid pasting over a newer copy.
- Preserve Meetings archives and typed Live Notepad notes across damaged history, write failures, or empty transcripts.
- Protect Scratchpad edits on failed disk writes, guard Quit with unsaved changes, and preserve both versions when a note changes on disk externally.
- Enforce revision-backed task keys across Scratchpad, CLI, and MCP so stale positional task keys are rejected instead of toggling the wrong item.
- Harden History atomic clear and rotation, verify cloud opt-out and MCP revocation saves on disk errors, verify both `Draftr.exe` and `draftr-cli.exe` across Windows update swaps and rollback, and filter macOS release checks on trusted `.dmg` assets.
- Default Prompt Lab to Refine mode with source-aware Step 2 scoring ceilings (`<original_draft>` + `<candidate_draft>`) so rewrites preserve exploratory framing, permissions, and factual references while keeping unaccepted annotations separate.
- Add an offline searchable Dictionary & Snippets Presets library (19 starter snippets and 8 dictionary packs with persistent `"From presets"` badges, per-tab Undo, standalone-only PII safety defaults, conflict checks, and homograph protection).

## [1.26.1] - 2026-12-19

- Simplified the failed-paste Lantern: one dictation at a time, direct Copy text and Dismiss, and Clear all notices without deleting kept text or History.
- Restore the saved previous clipboard or keep the current clipboard directly in the Lantern, with recovery errors shown in place.

## [1.26.0] - 2026-12-19

### Windows

- Turn on **Smart taps** for the primary dictation shortcut. Double-tap to start, then tap once for cleaned text or twice for plain text. Plain keeps spoken revisions and skips automatic corrections, dictionary substitutions, snippets and transforms. Explicit spoken commands such as “scratch that” still work. Hold and release also delivers cleaned text. This shortcut inserts text on finish. Triple-tap while idle to open the quick menu.
- With **Allow MCP write tools** enabled, assistants can propose 2–20 distinct meeting task changes together. Review each meeting and edit in Draftr, then choose **Apply all** or **Reject all**. Requests expire after 15 minutes. Read-only remains the default.

## [1.25.0] - 2026-12-19

[Windows downloads and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.25.0) · 729 MB ZIP · 820 MB extracted (25 files). [Apple Silicon Mac downloads](https://github.com/Sczitzo/Draftr/releases/tag/v1.24.1) remain at v1.24.1.

- Windows users can review a meeting task change requested through MCP or the CLI. The assistant must request an explicit Done or Open state. Only Apply in Draftr can change the task.
- Cancel and Escape leave the request pending. Reject dismisses it. A changed meeting requires a fresh review.
- Deleting a meeting cancels its request. Undo restores the meeting without restoring the request. Requests expire after 15 minutes and Draftr removes expired records when it checks them.
- The Windows quickstart links to [Microsoft’s x64 runtime installer](https://aka.ms/vc14/vc_redist.x64.exe) for PCs that need it.
- Moved settings, recovery and background jobs into the native Rust runtime.

## [1.24.1] - 2026-12-16

[Windows & macOS downloads and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.24.1) · **Windows x64:** 729 MB ZIP · 819 MB extracted (25 files; ~30 MB model-reusing in-app updates) · **macOS Apple Silicon (14.2+):** 14.7 MB DMG (`Draftr-v1.24.1-macos-arm64.dmg`)

### Added

- **1-click Problem Reporter (Tray, History, Crash Banner, Help & Tour & `Ctrl+K`):** Right-click the tray icon (**Report problem with last paste…**), click the speech-bubble `!` report button on any **History** row, use the 1-click crash recovery banner, or open **Report a problem** from **Help & Tour** / `Ctrl+K`. Pick a symptom tag, inspect the exact scrubbed JSON receipt, and send or copy it in one click with zero login required.
- **Privacy-first on-device Studio Flight Recorder (`flight-recorder.jsonl`):** Records a bounded local ring buffer (max 25 receipts / 24 KB) of structural metadata only — timestamps, target window/focus classes, paste route, key count, clipboard read/null-reader/pre-render signals, char bucket, and engine timings — with **zero dictated text, zero audio, and zero clipboard contents ever captured**. Cleared immediately by both **Clear logs** and **Clear history**.
- **Structured feedback schema & local AI triage CLI (`tools/triage_reports.py`):** Extended the zero-login feedback Worker/D1 schema (`tools/feedback-worker/migrations/0002_problem_reports.sql`) with backward-compatible structured issue tags, fingerprints, and scrubbed diagnostic receipts, plus a local deduplicating triage CLI and `.agents/skills/report-triage/SKILL.md`.

### Changed

- Hardened **Report a problem** modal layout (`Compact 480×760` wrapping context badge, stale-tag reset on reopen, stacked-modal dismissal, and multiline focus guard) and verified cross-platform macOS Apple Silicon `cfg` parity across `src/tray.rs` and `src/winput.rs`.

## [1.24.0] - 2026-12-16

[Windows & macOS downloads and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.24.0) · **Windows x64:** 729 MB ZIP · 819 MB extracted (25 files; ~30 MB model-reusing in-app updates) · **macOS Apple Silicon (14.2+):** 14.6 MB DMG (`Draftr-v1.24.0-macos-arm64.dmg`)

### Added

- **Zero-scroll per-window Options (`Ctrl+,`):** Every feature window (`Home`, `Rewrite`, `Prompt Lab`, `Meetings`, `Scratchpad`, `Tasks`, `Dictionary`, and `Insights`) now owns a compact, zero-scroll Options inspector popover sized for both wide desktop and `480×760` Compact viewports (`Home` splits into `Capture`, `Style`, and `Lantern`; `Prompt Lab` splits into `AI & Cloud` and `Coding`).
- **Quick `Mic` & `AI` switchers + per-window AI pins + richer Lantern gear:** Switch shared microphones or Built-in local AI models directly inside `Home`, `Rewrite`, and `Meetings`, optionally pin a dedicated local Built-in AI model for `Rewrite` or `Meetings` (`0 MB` idle GPU VRAM), and toggle `Classic dodge`, `Quiet mode`, `Sounds`, or cycle `Voice animation` directly from the floating Lantern's gear.
- **Slim 3-tab App Preferences & cross-window jumper:** Streamlined **Settings** into 3 calm tabs (`Look & Mode`, `Shortcuts & Engines`, `System & Connections`) featuring a unified 4-hotkey conflict map + Microphone picker and a cross-window **Find any setting across Draftr...** search jumper (plus `Ctrl+K` quick-jumps to any window's Options).
- **Zero-login private comment box in Help & Tour:** Send voluntary notes or bug reports directly from **Help & Tour → Leave a comment** with voice dictation support and automatic secret-token scrubbing.

### Changed

- Hardened local meeting action-item extraction and deduplication across `Qwen 2.5 1.5B` and `Qwen 3 4B` so spoken commitments extract reliably without echoing prompt templates or hallucinating past-status items.
- Clicking **Auto-learn: ON/OFF** on **Dictionary** now toggles auto-learning directly in place instead of detouring to Settings, and clicking the **Command Mode** chip on **Rewrite** opens **Rewrite options** in place.

## [1.23.1] - 2026-12-14

[Windows & macOS downloads and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.1) · **Windows x64:** 729 MB ZIP · 819 MB extracted (25 files; ~30 MB model-reusing in-app updates) · **macOS Apple Silicon (14.2+):** 14.7 MB DMG (`Draftr-v1.23.1-macos-arm64.dmg`)

### Added

- Prompt-lookup speculative decoding (`--spec-type ngram-simple --spec-ngram-simple-size-n 4 --spec-ngram-simple-size-m 12`) for Built-in `Qwen3-4B` alongside cancelable once-per-spawn GPU KV system-prompt pre-warming (`0 MB` idle startup VRAM), cutting warm Clean Dictation latency to **503 ms mean / 502 ms median** (**362 ms mean / 363 ms median** Plain CPU) across 10 unique live spoken sentences.
- Expanded deterministic spoken self-correction handling for period-split STT hesitations (*"actually. That's ..."*), compound `* make that` pivots (*"sorry, make that ..."*), `<Day> <PartOfDay>` spans (*"Tuesday morning ... Wednesday afternoon instead"*), unpunctuated Parakeet hesitations (`Uh`/`Um`), and adjective-preserving modified-quantity updates (*"twelve wireless headsets ... 16 headsets"* → *"16 wireless headsets"*).
- Uncut `1.0×` silent proof GIFs (`422 ms` Plain CPU and `545 ms` Clean Local AI self-correction) and live-microphone warm latency tables in the README and website.

### Changed

- Redesigned the psychedelic **`Prism trip`** theme into a subtler **Mycelium, Fractals & Consciousness Sketchbook** canvas with margin/card sketch notes and expanded `--ui-check` coverage to 44 checks across all 10 signature themes.
- Switched background dictation pre-clean requests to streaming (`stream: true`) so superseded in-flight requests abort their TCP stream immediately on shortcut release.

### Fixed

- Persist `pre_prism_lantern_style` across restarts so switching away from **`Prism trip`** reliably restores your previous Lantern visualizer style.
- Fixed the `480×760` Compact Home live-polishing header overlap so status controls stay crisp and readable at narrow widths.

### Added — macOS Apple Silicon (`arm64`, macOS 14.2+, 2026-12-15)

- Published `Draftr-v1.23.1-macos-arm64.dmg` (**14.7 MB**, Apple Silicon M1/M2/M3/M4) alongside the signed Windows `v1.23.1` assets: pure-Rust desktop app (`Draftr.app`), Metal-accelerated `draftr-whisper-worker`, bundled `draftr-cli` and `draftr mcp`, and optional Apple `SpeechAnalyzer` helper (`draftr-apple-speech` on macOS 26+).
- Native macOS UX & capture: non-activating borderless `NSPanel` Lantern overlay (floats over fullscreen Spaces, hidden from screen share), Menu Bar / Smart Dock mode (`Cmd+Q` to quit), `CGEventTap` global hotkeys (**Right Option `⌥`** default) + `NSPasteboard` transient/Universal-Clipboard-safe restore, native Cocoa open/save/folder dialogs, and 7-format `AVAssetReader` streaming audio/video file import (`.wav`, `.mp3`, `.m4a`, `.mp4`, `.mov`, `.flac`, `.aac`).
- Bot-free macOS meeting audio & 8 GB unified-memory safety: native macOS 14.2+ CoreAudio Process Tap system-audio loopback (`AudioHardwareCreateProcessTap`), pause-aware `-ac 512` Whisper chunking, Apple Silicon P-core CPU thread caps (`tools/benchmark/r03-macos-m2.md`), and cross-process `.instance.lock` single-instance detection to prevent duplicate local LLM loads.

## [1.23.0] - 2026-12-13

[Windows download and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.23.0) · 729 MB ZIP · 819 MB extracted

### Added

- Curated **10 WCAG AA-verified signature themes** in **Settings → Appearance** and `Ctrl+K` (`Atelier obsidian`, `Midnight beacon`, `Kanagawa wave`, `Rosé pine`, `Mocha velvet`, `Prism trip`, `Flexoki paper`, `Woodcut parchment`, `Rosé dawn`, and `High contrast`) with GPU-cached generative canvas textures and full backward compatibility for existing saved palettes.
- Psychedelic **`Prism trip`** theme with a cached 1967 liquid-light GPU oil projection, iridescent card rims, and automatic reversible pairing with the new **`Kaleidoscope Liquid Light`** Lantern visualizer (`8` Lantern styles total).
- Live surgical **Matrix-cipher polishing** animation and vector **Amber Spark** status icon on both the Floating Lantern and Home transcript card while local AI finishes—keeping untouched words steady and pasting immediately with zero artificial delay.

### Changed

- Dictionary word-swap rules now pre-clean sentence-by-sentence while you speak (with cross-chunk boundary parity fallback) and stream the final cleanup tail live, eliminating long end-of-dictation waits when custom Dictionary rules are enabled.

### Fixed

- Resolve natural spoken self-corrections even when preceded by a hesitation filler such as *"Uh, actually, that's Sarah at 4 PM"* or followed by a trailing purpose clause such as *"so everyone has the notes"*, while leaving custom dictionary terms, plain dictation, and uncertain clauses (`or`, `maybe`, `but`, `unless`) untouched.

## [1.22.1] - 2026-12-13

[Windows download and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.22.1) · 729 MB ZIP · 819 MB extracted

### Fixed

- Stop Draftr from crashing when clicking **To Writing** (or **Edit a copy** from Recent or History) and during view switches or modal transitions while Windows accessibility tools or UI Automation are active (closes [#2](https://github.com/Sczitzo/Draftr/issues/2)).
- Defer unrendered keyboard focus requests cleanly across root and floating viewports so the Rewrite text editor receives focus safely on repeat opens without panicking AccessKit.

## [1.22.0] - 2026-12-13

[Windows download and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.22.0) · 729 MB ZIP · 818 MB extracted

### Added

- Edit a copy of any older dictation from History or Recent in Writing, and return to your previous draft with Undo kept separate.
- Mark interrupted audio-file imports as Incomplete across Meetings, Scratchpad, History, copies, exports, and cited answers, with grouped speaker pickers and verified speaker rename undo.

### Changed

- Resolve natural conversational spoken corrections (such as “Actually, that’s Sarah at 4 PM” or “Actually, that’s Sarah and that’s Thursday at 5”) during AI-cleaned dictation while preserving negations, questions, and numeric IDs.
- Clarify first-minute practice vs. dictation elsewhere on Home, explain what stays local vs. what needs setup in Settings, and note in App updates that normal in-app updates reuse your local English speech model.
- Hide the non-functional Install button for the bundled Parakeet model when missing and direct users to the full Windows ZIP instead.

### Fixed

- Speed up verified local cleanup on the tested Qwen2.5 1.5B setup, protect corrected recipients and repeated spoken digits, and keep Quiet Mode active through final delivery.
- Enforce WCAG AA contrast across all 24 themes and improve keyboard navigation and Windows UI Automation labels.

## [1.21.0] - 2026-12-12

[Windows download and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.21.0) · 732 MB ZIP · 818 MB extracted

### Changed

- Choose Finish or Discard on Home and the Lantern. Home explains how voice tests are saved. Esc discards a recording.
- Review Kept items on Home, copy without removing them and confirm which items to remove. Save temporary text before quitting.
- History and diagnostics distinguish confirmed delivery, copying and unconfirmed pastes. Check the original app before retrying an uncertain paste.

### Fixed

- Switching Scratchpad notes keeps dictation in the starting note. If that note is gone, the words are recoverable.
- Failed clears preserve temporary text. The tray opens recovery when the latest dictation could not be saved.
- Improved punctuation around pauses and gave the sidebar Quit button a screen-reader label.

## [1.20.2] - 2026-12-11

[Windows download and checksums](https://github.com/Sczitzo/Draftr/releases/tag/v1.20.2) · 815 MB ZIP · 818 MB extracted

### Fixed

- What’s New buttons and walkthroughs now highlight the same controls. Earlier guides explain retired Lantern behavior and adapt to empty workspaces.
- Added screenshots of the shortcuts, Windows setup, update controls and local connection test. Replay guides in **Settings → System → Update library**.

## [1.20.1] - 2026-12-11

[Windows download](https://github.com/Sczitzo/Draftr/releases/tag/v1.20.1) · 814 MB ZIP · 817 MB extracted · [Dictation benchmarks and file checksums](tools/benchmark/v1.20.1.md)

### Changed

- The red recording Lantern stays put by default. Drag the six dots to move it. Enable **Classic dodge** in the gear or Settings → General to bring back the 1.18 movement. Draftr remembers your choice.
- The Lantern no longer displays a second copy of your dictation. Live typing and cleanup in supported text fields are unchanged.

## [1.20.0] - 2026-12-11

### Added

- Replay earlier What's New highlights and available guided tours from Settings → System → Update library. The new walkthrough shows the real Lantern and its controls.
- Open Screen Assistant settings from the gear on a reply. The Lantern stays visible during speech, then hides after two seconds by default. Choose one to five seconds under Hide reply after.

### Changed

- Approach the red recording Lantern slowly and it moves away. Come in at a normal pace to catch it, drag it or open its gear. This replaces Edge Bounce.
- Screen Assistant can give more detail when needed. Capture errors now distinguish setup problems from a missing target window or a Windows capture failure.

## [1.19.1] - 2026-12-11

### Fixed

- Regular dictation now shows the red, two-row Lantern with quick access to settings. Move the pointer quickly to catch and drag the card. Approach slowly and it bounces away.
- The optional live transcript stays in a fixed panel so new words leave the controls in place.

## [1.19.0] - 2026-12-11

### Added

- Optional live dictation in supported Windows text fields. Both dictation shortcuts show words as you speak, and the cleanup shortcut applies its final edits in the field you started in.
- Setup and removal under Settings → System. The signed app update carries the optional Windows setup and text input files.

## [1.18.0] - 2026-12-09

### Added
- **6 Textured Studio themes & 24-theme Shader Jewel deck:** Added three dark (`Atelier obsidian`, `Atelier cobalt`, `Atelier spruce`) and three light (`Archival vellum`, `Linen press`, `Limestone studio`) textured themes with tactile micro-grain, drafting crosshairs, and `Atelier obsidian` as the new default across all 24 WCAG AA-verified themes.
- **Dual-signed companion `draftr-cli.exe` updates:** In-app updates now verify, download, swap, and roll back `draftr-cli.exe` alongside `Draftr.exe` (keeping backward compatibility with v1.16/v1.17 updaters while blocking stripped v1.18+ manifests), with per-generation staging and owner-only private-key ACLs in `draftr-sign`.
- **Live MCP stdio handshake probe & Integrations polish:** Split **Deep Links** from **Call Auto-Detect**, added a `Browse…` folder picker for Vibe Coding, masked developer paths in previews, and wired **Test MCP Handshake** to run a real bounded 4-second `Draftr.exe mcp` stdio handshake.

### Fixed
- **8 GB GPU sharing & conflict-free cross-process sync:** Added crash-safe `builtin-llm.lock` VRAM leasing and shared `Local\DraftrSingleInstance` MCP-to-GUI deference so IDE MCP calls never spawn a second `llama-server.exe` on an 8 GB GPU, capped MCP replies at `512 KiB`, preserved unknown future JSON fields across all 7 stores, and hardened 3-way read-modify-write sync for Settings, Meetings, Scratchpad, and Tasks.
- **Hardened Settings, Models, Deep Links & Indexers:** Pinned immutable SHA-256 verification on Whisper and Built-in LLM downloads, wired all 4 Sound Packs, added `160%` zoom viewport scaling and universal `TextEdit` shortcut guards, gated deep links strictly on opt-in registration (removing browser-triggerable `draftr://dictate/*`), hardened CLI flag parsing and non-dictation filtering, and enforced secret redaction before excerpt truncation plus symlink/DOS-device blocks across Vibe Coding and Toolbox indexers.

[Release v1.18.0](https://github.com/Sczitzo/draftr/releases/tag/v1.18.0)

## [1.12.0] - 2026-12-05

### Added
- **2-tier Insights cockpit & `7d | 30d | All` window selector:** Opens with 4 high-signal KPIs (`Total Words`, `Dictation Speed`, `Clean Rate`, `Time Saved`) plus a `SYSTEM & ACTIVITY` strip with expandable `All 8 charts`, clickable chart/heatmap/fix drill-downs into **History**, and consistent `7d`, `30d`, and `All` scoping.
- **One-at-a-time Vocabulary Triage card:** Compact queue inside **Insights → Overview** for reviewing pending post-paste auto-learn corrections and high-signal spoken terms with **Add** (`Y`), **Ignore** (`N`), **Undo** (`Z`), **See uses**, and **Reset N ignored**.
- **Trust docs & runnable CLI/MCP examples:** Added `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, structured issue/PR templates, and three self-contained PowerShell scripts under `examples/`.

### Fixed
- **Unified Vocabulary source of truth & background persistence:** Synced `dictionary.json` and `settings.vocab` atomically across Dictate, Insights Triage, CLI, and MCP without clobbering background dictionary hits or auto-learned suggestions, and enforced `>= 4.5:1` WCAG AA badge contrast across all 18 themes.

[Release v1.12.0](https://github.com/Sczitzo/draftr/releases/tag/v1.12.0)

## [1.11.0] - 2026-12-05

### Added
- **Project-folder context in Prompt Lab:** Attach any local folder via Browse, drag-and-drop, pasted path, recent folders, or `Ctrl+K` so Engineer, Refine, Rebuild, and Check ground prompts in real repository files, commands, and stack conventions.
- **Privacy-first context preview and 8K fitting:** Nested `.gitignore` filtering, secret-file exclusions, inline secret scrubbing, XML boundary isolation, Write/Check destination labels, and evidence-first Step 2 fitting.

### Changed
- **Theme-tinted brand mark and collapsed sidebar:** The Draftr icon adapts immediately when switching themes, and collapsing the sidebar centers a clean expand button (including instant toggles under Windows Reduced Motion).

[Release v1.11.0](https://github.com/Sczitzo/draftr/releases/tag/v1.11.0)

## [1.10.2] - 2026-12-05

### Fixed
- **Zero provider prose in diagnostics logs:** Cloud AI diagnostic entries now record only provider, HTTP status, and Draftr reason codes so provider-quoted draft text never enters `diagnostics-log.txt` or **Copy diagnostics**.
- **Retry-After HTTP-dates and 503 fast-fail:** Added RFC 9110 HTTP-date `Retry-After` parsing, fail-fast on `503`/`529` waits over 15 seconds, tighter `429` hard-cap matching, and deadline/cancel-checked error-body reads.
- **Unsaved Step 2 recovery warning:** When a Step 2 checking failure leaves a rewrite open in memory because disk saving failed, the error banner warns you to copy it before closing.

[Release v1.10.2](https://github.com/Sczitzo/draftr/releases/tag/v1.10.2)

## [1.10.1] - 2026-12-05

### Fixed
- **Clearer spending, quota, and rate-limit errors:** HTTP `429` responses distinguish spending or quota caps from temporary rate limits and show the sanitized first sentence of the provider's explanation.
- **Fail-fast caps and Gemini `retryDelay` support:** Hard spending caps and waits over 15 seconds fail immediately instead of wasting retries, while short rate limits honor HTTP `Retry-After` and Gemini JSON `retryDelay`.
- **One-click Recovery and cloud diagnostics:** Prompt Lab error banners include a direct **View recovery** button when a Step 1 draft was saved, and cloud AI failures record sanitized entries in `diagnostics-log.txt`.

[Release v1.10.1](https://github.com/Sczitzo/draftr/releases/tag/v1.10.1)

## [1.10.0] - 2026-12-05

### Added
- **Unified Voice & AI writing preferences:** Pick a writing context in **Settings → Voice & AI**, inspect live formatting highlights as you switch or hover tones, or expand **Compare all 5 with AI** to test your own text with your local model.
- **Fine-tune formatting and writing samples:** Customize capitalization, trailing periods, contractions, and filler removal under **Fine-tune**, manage **Writing samples**, toggle **AI rewording** (`Keep words` / `Tighten`), and configure per-app tone rules under **App exceptions**.

[Release v1.10.0](https://github.com/Sczitzo/draftr/releases/tag/v1.10.0)

## [1.9.1] - 2026-12-04

### Added
- **Lantern style stepper buttons:** Step backward or forward through all seven Lantern voice animations beside the dropdown, with an `X/7` position pill.
- **Click preview or hover-scroll:** Click the live Lantern preview box to advance, or hover over the preview or picker row and scroll the mouse wheel without jumping the page.

[Release v1.9.1](https://github.com/Sczitzo/draftr/releases/tag/v1.9.1)

## [1.9.0] - 2026-12-04

### Changed
- **Writing workspace:** Grouped **Rewrite text** and **Prompt Lab** under **Writing** while preserving separate editors, drafts, and model choices.
- **Writing preferences in Voice & AI:** Moved saved writing samples, formatting, cleanup, and the Dictionary shortcut under **Settings → Voice & AI** (keeping a direct **Dictionary** tab in **Dictation Only**).
- **Sidebar & Windows icons:** Expanding the sidebar widens a narrow window automatically; added Classic Voice Ring and theme-colored Windows icons in **Appearance**.

[Release v1.9.0](https://github.com/Sczitzo/draftr/releases/tag/v1.9.0)

## [1.8.0] - 2026-12-04

### Added
- **Dictation tone comparison:** View five preset examples together per writing context and compare generated rewrites of your own sample text using your local model.

[Release v1.8.0](https://github.com/Sczitzo/draftr/releases/tag/v1.8.0)

## [1.7.0] - 2026-12-04

### Added
- **Inline Transforms editing & editable recipes:** Highlight text in **Rewrite text** and right-click to open the selection editing toolbar; edit built-in and custom recipes in place under **Manage recipes**.

### Fixed
- **Punctuation around dictation pauses:** Improved handling of thinking pauses that previously split sentences too early.

[Release v1.7.0](https://github.com/Sczitzo/draftr/releases/tag/v1.7.0)

## [1.6.4] - 2026-12-03

### Fixed
- **Prompt Lab Active models & Target control:** Replaced overlapping header pills with a two-band layout, added an accessible `Auto / Coding / General` segmented control across all 18 themes, and clamped narrow `480 px` header banners.

[Release v1.6.4](https://github.com/Sczitzo/draftr/releases/tag/v1.6.4)

## [1.6.3] - 2026-12-02

### Fixed
- **Gemini & OpenAI compatibility:** Dedicated Gemini output ceilings (`8K` scoring, `16K` rewriting, `4K` Screen Assistant) and `gpt-4.1` / `o`-series compatibility without HTTP 400 errors.

[Release v1.6.3](https://github.com/Sczitzo/draftr/releases/tag/v1.6.3)

## [1.6.2] - 2026-12-02

### Changed
- **Settings summary cards:** Centered notched bottom-border titles, active chip values, and pixel-snapped DPI borders across `125%`/`150%` scaling and Compact `2×2` layouts.

[Release v1.6.2](https://github.com/Sczitzo/draftr/releases/tag/v1.6.2)

## [1.6.1] - 2026-12-02

### Added
- **In-app What's New & signed update summaries:** Offline-first post-update highlights modal (re-openable via Settings or `Ctrl+K`) and signed one-line summaries inside update banners.

[Release v1.6.1](https://github.com/Sczitzo/draftr/releases/tag/v1.6.1)

## [1.6.0] - 2026-12-02

### Added
- **Dictation Only mode & live voice previews:** Switch between focused dictation and Full Workspace without losing data, preview Windows SAPI / ElevenLabs / Gemini Live voices inline, and inspect `(?)` hover tips.

[Release v1.6.0](https://github.com/Sczitzo/draftr/releases/tag/v1.6.0)

## [1.5.7] - 2026-12-02

### Added
- **Warm persistent Whisper server & Voice benchmarks:** Keeps a dedicated local `whisper-server` warm on `127.0.0.1` for fast multilingual Whisper dictation, adds side-by-side Voice & AI benchmarks, and deduplicates history app icons into `app-icons.json`.

[Release v1.5.7](https://github.com/Sczitzo/draftr/releases/tag/v1.5.7)

## [1.5.6] - 2026-12-02

### Fixed
- **Punctuation & stale clipboard recovery:** Improved comma-break accuracy during AI cleanup and automatic reconciliation of untouched pending recovery entries.

[Release v1.5.6](https://github.com/Sczitzo/draftr/releases/tag/v1.5.6)

## [1.5.0] - 2026-12-01 to [1.5.5] - 2026-12-02

- **v1.5.5 (2026-12-02) & v1.5.4 (2026-12-01):** Windows hotfixes.
- **v1.5.3 (2026-12-01):** Zero-telemetry user-initiated error reporting, crash banner, `diagnostics-log.txt` ring log, and structured GitHub Issue Forms.
- **v1.5.2 (2026-12-01):** Selectable Lantern voice animations.
- **v1.5.0 – v1.5.1 (2026-12-01):** Built-in Local AI (`llama-server.exe`), Personalization & Workspace suite (Scratchpad, unified Tasks, Insights, Dictionary & Snippets, Transforms & Style), `draftr-cli.exe`, `Draftr.exe mcp`, and `draftr://` deep links.

## [1.4.0] - 2026-11-30 to [1.4.3] - 2026-12-01

- **v1.4.3 (2026-12-01 checkpoint):** Isolated headless `--speech-worker` child process eliminating NVIDIA OpenGL `nvoglv64.dll` thread-attach memory leaks.
- **v1.4.2 (2026-11-30):** Studio LED keycap toggles and right-aligned Settings rows.
- **v1.4.1 (2026-11-30):** Full crate/binary rename to `draftr` / `draftr-sign` and `%APPDATA%\Draftr` storage migration.
- **v1.4.0 (2026-11-30):** Draftr rebrand, Blueprint architectural theme system (18 WCAG AA themes), and initial `Sczitzo/draftr` release.
