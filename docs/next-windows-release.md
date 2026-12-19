# Next Windows release checklist

Local work only. Compare the proposed release tag with this list before packaging. A successful build alone does not establish which features shipped.

| Request | Published Windows v1.25.0 | Local candidate | Evidence required to close |
| --- | --- | --- | --- |
| Smart taps | Absent | Integrated the branch containing `e7dae79` through `0cd7bf0` in `2ff5e13`, including the runtime tray fix. Plain finish corrected in `10b1f3a` | Show both finishes on identical speech, idle menu, field and clipboard safety, and capture on a real microphone |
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

## Local verification on Windows

- `cargo test --locked --offline -j 4 --no-fail-fast -- --test-threads=4` passed 1,072 app, 212 CLI and 9 signing tests. Twelve ignored by default. Five passed separately in disposable profiles, including offline Parakeet dictation, preserving a spoken revision through the plain delivery path, stale clipboard prevention, fallback delivery and 100,000 native Rich Edit replacements.
- The gesture test exercised 100,000 simulated sequences. Timing stress does not measure a field failure rate. The preview tests cover cancelled and stale work, matching speech and vocabulary, late speech, and repeated finish events.
- Thirteen cross-process Windows editor cases passed. They covered exact single-line, multiline, Unicode and selected text, refused stale, disabled and read-only targets, and exercised blocked storage. The clipboard sequence stayed unchanged. The harness uses controlled focus observations.
- In the offline Windows VM, a release-mode GUI and separate MCP process used two fictional meetings in Desk and Compact. Both showed the edit details, focused Reject all, rejected safely, blocked a locked file, changed second meeting and revoked permission, and applied both changes with one click. The triple tap opened a native menu. The automated renderer also checked long and mixed-direction batches, scrolling, keyboard controls and themes.
- The first speech replay exposed an automatic correction in both finishes. The fix carries the finish decision into both direct and background delivery. The replay uses injected Right Ctrl key events and a separate build substituting fixed audio for the microphone. No fixture input code is in the product.

## Release gates

The optimized Windows executable from `10b1f3a` passed both approval replays. SHA-256 `AD992E0D2CB5898E54420D6E0BC79EDAB999C8274740CA7E8E2C33A86D6657E6`. The follow-up commit `2166685` adds test coverage only. All 44 UI smoke checks passed. Mechanics reported 13 matches, zero differences and 110 unmeasured entries. Clippy completed with warnings.

The native fixture test preserves “Let's meet Monday, sorry, Tuesday.” when plain is selected. With queued delivery enabled, the timed Windows VM replay double-tapped to start each recording. Two taps delivered “Let's meet Monday, sorry, Tuesday.” and one delivered “Let's meet Tuesday.” Both matched History, kept focus, left the other field unchanged and restored the clipboard marker. Triple-tap opened the native quick menu on the unmodified optimized app. One prior untimed two-tap attempt produced cleaned text. Timing of that failure is unknown. Earlier startup runs either lost focus to Draftr or stopped before capture. Keep the release on hold until the double-tap path is repeatable with a real microphone and the intended editor in focus. Verify Quiet mode, long-running background work and clipboard restoration in other apps before packaging.

## Excluded

No permission for a session, automatic approvals, new batch CLI command, Mac release, packaging, installed-app update, public deployment or Reddit action. Before tagging, check the candidate contains the tested fixes, repeat the pending hardware checks and verify the actual package and updater separately.
