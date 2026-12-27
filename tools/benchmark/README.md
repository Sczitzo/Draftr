# Windows dictation benchmarks

- **[v1.27.3 speech model comparison (December 22, 2026)](v1.27.3-speech-models.md)** — Paired CPU (`6t`/`8t`) and RTX 4060 Vulkan GPU comparison of bundled **Parakeet Unified English 0.6B** vs. optional 1-click **Cohere Transcribe 2.0 Nano (`Q8_0`)** on `transcribe.cpp v0.6.0` (including Dictionary priority vocabulary boosting and simulated live-stop tail decode).
- **[v1.20.1 virtual-mic & desktop measurements](v1.20.1.md)** — Windows download sizes, desktop stopwatch dictation results, clipboard restoration, and offline speech engine timings.
- **[Apple M2 (8 GB) CPU-only benchmark](r03-macos-m2.md)** — Worst-case CPU-only laptop comparison on macOS.

## Offline speech engine only (`worker_bench.py`)

Use a trusted Windows release extracted into a separate folder. With Python, Windows speech synthesis and FFmpeg available, run these commands from the repository root. Replace `C:\Bench\Draftr` with the folder containing `Draftr.exe`.

```powershell
python -m unittest tools/benchmark/test_worker_bench.py
python tools/benchmark/bench.py --self-test
python tools/benchmark/bench.py --synthesize

# The packaged model: Cohere Transcribe 2.0 Nano, or Parakeet Unified 0.6B up to v1.29.1 (CPU 8 threads & Vulkan GPU)
python tools/benchmark/worker_bench.py C:\Bench\Draftr --device cpu --threads 8 --live-stop
python tools/benchmark/worker_bench.py C:\Bench\Draftr --device gpu --threads 6 --live-stop

# A downloaded Cohere Transcribe 2.0 Nano Q8_0 (CPU 8 threads & Vulkan GPU)
python tools/benchmark/worker_bench.py C:\Bench\Draftr --model "$env:APPDATA\Draftr\models\speech\cohere-transcribe-2.0-nano-Q8_0.gguf" --device cpu --threads 8 --live-stop
python tools/benchmark/worker_bench.py C:\Bench\Draftr --model "$env:APPDATA\Draftr\models\speech\cohere-transcribe-2.0-nano-Q8_0.gguf" --device gpu --threads 6 --live-stop
```

`worker_bench.py` auto-detects `runtime/transcribe-0.6.0-cpu-vulkan` (falling back to `0.4.2`; pass `--protocol v042` when benchmarking older pre-`v1.27.3` binaries), records 1 initial cold worker run separately from 5 timed warm worker runs, and outputs JSON with clip checksums, timings, word edits, Private Commit RAM, Working Set RSS, GPU VRAM delta, and optional `--live-stop` key-release tail timings. It uses temporary profiles and needs no desktop focus, microphone, or clipboard. Exit code `0` means all runs completed.

> **Important:** Always run commands with `python` (for example `python tools/benchmark/bench.py`). Do **not** use `py`, which hits a WindowsApps `Access is denied` error on this machine.

---

## Hands-Off Automated Mode (Synthesized TTS Clips)

**Use a dedicated test desktop and a fresh output folder.** Save your clipboard first. The stopwatch replaces it with a text marker, sends real shortcuts and plays audio into the selected device. Keep other dictation apps closed and leave the desktop untouched. Verify the capture box receives the warm-up. If focus or delivery fails, check the destination before restarting. Cloud modes can send audio to a provider and consume quota.

Use separate `--results`, `--out` and `--html-out` paths per session to avoid mixing runs. The default local results and generated reports are excluded from Git.

The six WAV clips use the default Windows speech voice and FFmpeg. To match the v1.20.1 test, use the [desktop settings](v1.20.1.md#desktop-dictation), close unrelated Draftr processes before measuring memory and keep the virtual microphone selected in Draftr.

```powershell
# 1. Synthesize warmup + 5 prompt WAV clips (16 kHz mono PCM)
python tools/benchmark/bench.py --synthesize

# 2. List Windows audio devices and check whether your output loops back to your mic
python tools/benchmark/bench.py --list-audio
python tools/benchmark/bench.py --probe-audio --out-device "SteelSeries Sonar - Microphone" --in-device "SteelSeries Sonar - Microphone"

# 3. Quick 1-clip sanity test before a full run (with only Draftr open)
$run = "target/bench-$(Get-Date -Format yyyyMMdd-HHmmss)"
python tools/benchmark/bench.py --auto --app draftr_raw_local --out-device "SteelSeries Sonar - Microphone" --smoke-only --results "$run/check.json" --out "$run/check.md" --html-out "$run/check.html"

# 4. Run full 3-round hands-off benchmark (run one app at a time!)
python tools/benchmark/bench.py --auto --app draftr_raw_local --out-device "SteelSeries Sonar - Microphone" --results "$run/results.json" --out "$run/report.md" --html-out "$run/report.html"
```

- If `--probe-audio` reports `NO_SIGNAL` for virtual loopback, pass your normal speakers (e.g. `--out-device "Beyond TV"`) so audio plays cleanly into your desk microphone.
- If Wispr Flow ignores scripted `SendInput` (`Left Ctrl + Left Win`), add `--manual-hotkey` so `bench.py` still plays every clip and scores everything automatically while you hold/release `Left Ctrl + Left Win` on cue.
- The commands above save each trial under `$run` and write Markdown and HTML reports on completion. Keep the full JSON private. It can contain captured text, clipboard contents and local paths.

---

## Manual Phone-Clip Mode (Alternative)

### 1. Record the Phone Clips Once

Open [`prompts.json`](prompts.json) and record **6 short voice memos** on your phone at a natural speaking pace (leave ~1 second of silence before the first word and after the last word):

1. `warmup` — Warm-Up (12 words, not counted)
2. `01_quick_reply` — Quick Reply (14 words)
3. `02_everyday_paragraph` — Everyday Paragraph (51 words)
4. `03_messy_speech` — Messy Speech with `"um"`, `"uh"`, and `"actually make that Wednesday"` (26 words; excluded from aggregate WER)
5. `04_tech_jargon` — Tech Jargon (`Cargo.toml`, `Draftr`, `RTX 4060`, `SteelSeries GG`, `kubectl`, `localhost:8080`, 28 words)
6. `05_long_brain_dump` — Long Brain Dump (140 words)

Total spoken budget is **259 words per round**, or **789 words per app** across 3 rounds + 1 warm-up (comfortably under Wispr Flow's 2,000-word weekly free quota, even with a couple of redos).

---

## 2. 60-Second Pre-Flight Check

Launch the stopwatch UI:

```powershell
python tools/benchmark/bench.py
```

Before starting Round 1, verify these five items:

1. **Pin the exact same Windows microphone in both apps:**
   SteelSeries GG exposes both `SteelSeries Sonar - Microphone` and your raw headset mic. Pick **one** device and select that exact same device in both Draftr and Wispr Flow.
2. **Mark one phone spot (~75% volume) and test Sonar gating:**
   Put your phone on a single marked spot on your desk at ~75% volume (clear, non-clipping). Run one quick test dictation into the Stopwatch text box with each app to confirm:
   - SteelSeries Sonar ClearCast AI noise cancellation/gating is **not** clipping the start of words.
   - Both apps paste cleanly into the Stopwatch box.
3. **Check Draftr settings & Wispr Flow quota:**
   - In Draftr: `AI cleanup: OFF`, `Sounds: OFF` (if speakers could bleed into the mic), `Restore clipboard: ON`, `Destination: Last app`, `Auto-pause media: OFF`. Note whether custom `Vocabulary` or `Snippets` are empty or populated (the stopwatch snapshots `%APPDATA%\Draftr\settings.json` read-only for the report).
   - In Wispr Flow: verify you have at least **~900 free-tier words** remaining for the week.
4. **Run one app at a time:**
   Fully quit the inactive app from the system tray between blocks so `Right Ctrl` (Draftr) and `Ctrl+Win` (Wispr Flow) never collide.
5. **Check Wispr Flow's `Ctrl+Win` release behavior:**
   Use **Left Ctrl + Left Win** for Wispr Flow. During your pre-flight test, check whether releasing the **first** key stops Wispr Flow or whether it waits until **both** keys are up, and match the Stopwatch chord trigger setting (`first_up` or `all_up`) to what you observe.

---

## 3. Running the Counterbalanced Rounds

Run the 6 app blocks in counterbalanced order to minimize thermal or fatigue drift:

- **Round 1:** `draftr_raw_local` → `wispr_flow`
- **Round 2:** `wispr_flow` → `draftr_raw_local`
- **Round 3:** `draftr_raw_local` → `wispr_flow`

For each app block:

1. Ensure only the active app is running and click **Snapshot Idle RAM** once before starting the block (Post-Prompt-5 Private RAM is captured automatically after Prompt 5 completes).
2. Click inside the Stopwatch capture box (or click **Arm / Start Trial**, which requires the capture box to have focus).
3. Use the exact same rhythm on every trial:
   - **Hold hotkey** (`Right Ctrl` for Draftr, `Left Ctrl + Left Win` for Wispr Flow)
   - **Wait 0.5s**
   - **Tap Play** on the phone
   - **Release hotkey right after the last word**
   *(Avoid tapping `< 0.35s`—the stopwatch treats short taps as non-trials and stays armed; press `Esc` if Draftr accidentally enters hands-free lock.)*
4. Wait ~1–2 seconds for the text to settle and the clipboard canary check to finish, then click **Accept & Next**.
5. **Redo vs. Log Failure:**
   - Click **Operator Mistake — Redo (Don't Count)** if *you* fumbled (forgot to tap Play, wrong clip, released too early, desk bump).
   - Click **App Failed — Log Failure** if the *app* failed (dropped audio, refused to paste, crashed, or timed out at 15s / 25s).
6. **If a Draftr trial times out:** Check Draftr for a pending clipboard recovery banner and resolve it before arming the next trial.

---

## 4. Generating & Interpreting the Report

Generate `tools/benchmark/REPORT.md` from the GUI (**Generate Report Now**) or CLI:

```powershell
python tools/benchmark/bench.py --report
```

*(Optional unit-test check for the harness itself: `python tools/benchmark/bench.py --self-test`.)*

Keep these caveats in mind when reading `REPORT.md`:

- **Phone-speaker acoustic caveat:** Playing phone recordings into a desk/headset mic through SteelSeries Sonar introduces speaker coloration and noise-gate behavior that differs from speaking live into the headset mic. Treat accuracy numbers as a controlled A/B comparison on identical audio, not an absolute live-mic ceiling.
- **Draftr Raw Local (no LLM) vs. Wispr Flow Free (cloud LLM):** Draftr in Raw Local mode runs pure offline speech-to-text with zero LLM rewriting, whereas Wispr Flow Free sends audio to the cloud and applies an LLM pass for formatting, filler stripping, and self-corrections. Because of that, Prompt 3 (`03_messy_speech`) is excluded from aggregate WER and reported separately.
- **Memory & GPU note:** `bench.py` measures process-tree Private Commit RAM (`Idle` vs. `Post-Prompt-5`). Neither Draftr Raw Local nor Wispr Flow Free runs CUDA compute here, so if you are curious you can optionally glance at Task Manager's **Dedicated GPU memory** column alongside the report's Private RAM numbers.
