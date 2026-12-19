# Next Windows release checklist

Local work only. Compare the proposed release tag with this list before packaging. A successful build alone does not establish which features shipped.

| Request | Published Windows v1.25.0 | Local candidate | Evidence required to close |
| --- | --- | --- | --- |
| Smart taps | Absent | Integrated the branch containing `e7dae79` through `0cd7bf0` in `2ff5e13`, including the runtime tray fix. Plain finish corrected in `10b1f3a`, timing corrected in `ed143ca` | Show both finishes on identical speech, idle menu, field and clipboard safety, and capture on a real microphone |
| Confirm each meeting task | One pending change, reviewed in Draftr | Kept single-task review and existing pending requests | Single-task regression and permissions tests |
| Review several meetings together | Absent | Added in `18d14e2` | Review every edit, one decision, no partial changes on failure |

## How to check

- On Windows, enable **Smart taps**. With focus in a text field, double-tap Right Ctrl and wait for Listening. Say “Let's meet Monday, sorry, Tuesday.” Tap once. Expect “Let's meet Tuesday.” Repeat and double-tap to finish. Expect the recognized words including Monday. When idle, triple-tap for the quick menu and press Escape to dismiss.
- This optional shortcut inserts on finish. The ordinary shortcuts keep their existing behavior. The plain Smart finish skips automatic editing and honors spoken commands. Check that the original field receives one insertion and the clipboard keeps its previous content.
- MCP starts read-only. Enable writes inside the disposable Draftr profile. Use keys returned by `list_tasks`. For example, if task 101 is open and 102 is done, call `manage_task` with the following arguments.

```json
{"action":"batch","changes":[
  {"task_key":"meeting:101:0","action":"set_done"},
  {"task_key":"meeting:102:0","action":"set_open"}
]}
```

- Expect `pending_approval` with `task_changed: false`. Check each meeting number, title, date, task number, text and direction. Reject is focused first. Scroll to the end for long requests. Cancel or Escape keeps the proposal pending. Reject all consumes it. Only Apply all saves the reviewed changes.
- Repeat with expired, replaced, edited or deleted meetings, revoked writes, and an unwritable file. Verify unchanged records and no replay. A batch accepts 2–20 distinct status changes. Duplicates and redundant or invalid edits reject the whole proposal.

## Earlier Windows verification through `2166685`

- `cargo test --locked --offline -j 4 --no-fail-fast -- --test-threads=4` passed 1,072 app, 212 CLI and 9 signing tests. Twelve ignored by default. Five passed separately in disposable profiles, including offline Parakeet dictation, preserving a spoken revision through the plain delivery path, stale clipboard prevention, fallback delivery and 100,000 native Rich Edit replacements.
- The gesture test exercised 100,000 simulated sequences. Timing stress does not measure a field failure rate. The preview tests cover cancelled and stale work, matching speech and vocabulary, late speech, and repeated finish events.
- Thirteen cross-process Windows editor cases passed. They covered exact single-line, multiline, Unicode and selected text, refused stale, disabled and read-only targets, and exercised blocked storage. The clipboard sequence stayed unchanged. The harness uses controlled focus observations.
- In the offline Windows VM, a release-mode GUI and separate MCP process used two fictional meetings in Desk and Compact. Both showed the edit details, focused Reject all, rejected safely, blocked a locked file, changed second meeting and revoked permission, and applied both changes with one click. The triple tap opened a native menu. The automated renderer also checked long and mixed-direction batches, scrolling, keyboard controls and themes.
- The first speech replay exposed an automatic correction in both finishes. The fix carries the finish decision into both direct and background delivery. The replay uses injected Right Ctrl key events and a separate build substituting fixed audio for the microphone. No fixture input code is in the product.

## Fresh microphone and background checks

Before the keyboard-only patch, the physical PC's default microphone was captured in a disposable profile using the same recorder source as the candidate. Each 5.11-second reading returned 81,760 samples at 16 kHz. The optimized speech worker recognized all five words at normal volume and both words in Quiet mode. Only measurements were retained. This tested capture and recognition independently of the desktop shortcut.

Two synthetic samples attenuated to 0.002 peak 100 ms RMS fell below the normal 0.004 speech threshold. Quiet processing raised them to approximately 0.007, above the 0.0012 Quiet threshold. A single candidate speech worker returned the expected words on 120 alternating normal and quiet inputs and exited successfully. This run measured repeated recognition, without timing cleanup or delivery.

After the timing fix, one hundred rounds of 18 focused checks covered out-of-order completion, skipped recordings, stale work, preview reuse, shortcut conflicts and quiet gain. All 1,800 executions passed. The earlier 45-check run covered gestures, clipboard, background and audio before the timing fix.

## Build evidence

The optimized Windows executable from `10b1f3a` passed both approval replays. SHA-256 `AD992E0D2CB5898E54420D6E0BC79EDAB999C8274740CA7E8E2C33A86D6657E6`. The follow-up commit `2166685` adds test coverage only. All 44 UI smoke checks passed. Mechanics reported 13 matches, zero differences and 110 unmeasured entries. Clippy completed with warnings.

### Timing regression and verification

A fresh direct-mode replay delivered cleaned text when the second press began 65 ms after release and stayed down for 899 ms. A regression test reproduced the missed second press under delayed polling. In `ed143ca`, Windows key timestamps can confirm the next press during an already accepted keyboard finish in that same recording. The window remains 220 ms. The new tests cover delayed polling, stale events, changed sessions, repeats, intervening keys and typing after release.

The uninstrumented optimized executable built with `cargo build --release --locked --offline` at `ed143ca` has SHA-256 `59AC0BC646C5DB3AE4CF45FDB8370DE9F93011B86BFA30C771755BE999046B4F`. On Windows, `cargo test --locked --offline` passed 1,296 tests with 12 ignored. Five of those ignored tests passed separately with isolated speech, recovery and clipboard fixtures. The external editor harness passed 13/13 cases. All 44 UI smoke checks passed. Mechanics again reported 13 matches, zero differences and 110 unmeasured entries. Clippy completed with warnings.

A fresh offline Windows guest used virtual keyboard scan codes and a separate test executable with recorded input substituted for the microphone. Across the post-fix runs, all 12 completed dictations (four direct and eight queued) matched the intended text and History, retained focus, left the second field untouched and restored the clipboard marker. Double-tap started each of these recordings. One tap produced “Let's meet Tuesday.” Two kept “Let's meet Monday, sorry, Tuesday.” even with an extended second press. Escape after confirmed capture left no extra text, History entry or clipboard change in both modes.

The optimized executable with the hash above passed Desk and Compact in the offline guest. In each layout triple-tapping opened the native menu. The grouped review, rejection, locked-file, stale second meeting, disabled writes and single Apply all checks passed in both layouts.

## Remaining checks before packaging

The VM sometimes stalled. One queued start timed out despite host scan codes, and an earlier cancellation attempt did not confirm capture within its short wait. There were also setup failures before input, including foreground checks and a test-script error. A repeat with a capture-aware wait passed. The failed start has no guest key trace, so its cause remains open. Do not infer a success rate from completed deliveries or replay missed starts after a stall.

### Physical Windows trial, December 19

The optimized worker recognized the two direct Wireless ME RX prompts (5/5 and 2/2 words). Once the microphone was unmuted, a paired five-second check measured 81,600 samples on the PC and 34,748 in the guest. The VM recorded speech but the first delivered sentence differed from the prompt. Use the guest for functional isolation. Do not use its timing to benchmark this PC.

The local diagnostic build used source from `68468af`, a disposable profile, the real recorder, dictation engine and Windows shortcut handler. It mapped the standalone key to F8 and restricted input and delivery to a separate Windows editor. It bypassed normal GUI startup, Windows integrations and startup probes. The installed app kept Right Ctrl.

The initial untimed trial delivered cleaned text on the intended plain run and added a third History entry during the intended cancellation. Key counts were unavailable. A repeat with explicit prompts and F8/Escape timestamps recorded six physical double-tap starts. In both normal and Quiet mode, one tap kept Tuesday alone, two kept Monday and the spoken correction, and Escape added no text or History. All four insertions matched History with the intended focus and unchanged clipboard sequence. All four matched the expected words. Only the Quiet plain result matched punctuation exactly. Quiet used queued delivery with one recording at a time.

**Still open.** The first untimed failures remain unexplained. Repeat on the unmodified optimized build with the intended primary key, including sustained overlapping dictations in ordinary editors. The physical Quiet samples exceeded the usual threshold. Only the attenuated test demonstrated gain below that threshold. The diagnostic run does not measure release-build speed.

## Excluded

No permission for a session, automatic approvals, new batch CLI command, Mac release, packaging, installed-app update, public deployment or Reddit action. Before tagging, check the candidate contains the tested fixes, repeat the pending hardware checks and verify the actual package and updater separately.
