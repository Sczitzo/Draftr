# Draftr R03 Laptop CPU-Only Benchmark — Apple Silicon M2 (8 GB)

- **Hardware:** `Apple M2` (`8` logical CPUs: `4`P + `4`E), `8.0 GB` unified RAM
- **OS:** macOS `27.3` (`arm64`)
- **Corpus:** 6 clips (`warmup` + 5 timed prompts from [`prompts.json`](prompts.json)), synthesized via `/usr/bin/say` + `afconvert` (16 kHz mono PCM16 WAV)

## Corpus Checksums & Durations

| Clip | Seconds | PCM16 SHA-256 |
| --- | ---: | --- |
| `warmup` | 4.296 s | `cb3b04b5cd98e741…` |
| `01_quick_reply` | 4.275 s | `4d25e43d0871e851…` |
| `02_everyday_paragraph` | 17.582 s | `6cb2132c1bbd9744…` |
| `03_messy_speech` | 8.971 s | `d17587eabab23fc7…` |
| `04_tech_jargon` | 13.023 s | `32fa6ef73808214f…` |
| `05_long_brain_dump` | 46.656 s | `b172e3caa2e145a4…` |

## Part A — Sequential Speech ASR (CPU-Only Whisper `-ng -ac 512` + Apple Silicon References)

| Engine | Mode | Threads | Cold Ready | 5-Clip Median | RTF | WER (4 scored) | Jargon Edits | Peak RSS |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Whisper Small.en (Q5_1) | CPU-only (-ng -ac 512) | 4 | 260 ms | 8253 ms | 10.97× | 3.77% (9/239) | 2/30 | 413.0 MiB |
| Whisper Small.en (Q5_1) | CPU-only (-ng -ac 512) | 8 | 221 ms | 16591 ms | 5.46× | 3.77% (9/239) | 2/30 | 415.5 MiB |
| Whisper Medium.en (Q5_0) | CPU-only (-ng -ac 512) | 4 | 575 ms | 20524 ms | 4.41× | 4.60% (11/239) | 5/30 | 847.2 MiB |
| Whisper Medium.en (Q5_0) | CPU-only (-ng -ac 512) | 8 | 489 ms | 38784 ms | 2.33× | 4.60% (11/239) | 5/30 | 865.1 MiB |
| Whisper Large v3 Turbo (Q5_0) | CPU-only (-ng -ac 512) | 4 | 536 ms | 28965 ms | 3.12× | 3.77% (9/239) | 3/30 | 791.4 MiB |
| Whisper Large v3 Turbo (Q5_0) | CPU-only (-ng -ac 512) | 8 | 838 ms | 46370 ms | 1.95× | 4.18% (10/239) | 3/30 | 723.9 MiB |
| Qwen3-ASR 0.6B (Accelerate) | CPU + Accelerate BLAS | 4 | 2955 ms | 13995 ms | 6.47× | 5.02% (12/239) | 7/30 | 2070.1 MiB |
| Qwen3-ASR 0.6B (Accelerate) | CPU + Accelerate BLAS | 8 | 2440 ms | 14337 ms | 6.31× | 5.02% (12/239) | 7/30 | 2597.5 MiB |
| Apple SpeechAnalyzer (Ref) | macOS Neural Engine / Reference | — | 601 ms | 1800 ms | 50.29× | 8.79% (21/239) | 12/30 | 13.8 MiB |

### Per-Clip Median Latency (ms)

| Config | 01_quick_reply | 02_everyday | 03_messy | 04_tech_jargon | 05_long_dump |
| --- | ---: | ---: | ---: | ---: | ---: |
| `whisper-small.en-q5_1-cpu-4t` | 588 | 1725 | 1121 | 1140 | 3656 |
| `whisper-small.en-q5_1-cpu-8t` | 1202 | 3316 | 2105 | 2466 | 7607 |
| `whisper-medium.en-q5_0-cpu-4t` | 1418 | 4317 | 2769 | 2896 | 9090 |
| `whisper-medium.en-q5_0-cpu-8t` | 2544 | 8247 | 5149 | 5421 | 16610 |
| `whisper-large-v3-turbo-q5_0-cpu-4t` | 2009 | 6122 | 4033 | 4087 | 12716 |
| `whisper-large-v3-turbo-q5_0-cpu-8t` | 3854 | 9607 | 6209 | 6698 | 20832 |
| `qwen3-asr-0.6b-accel-4t` | 820 | 2705 | 1402 | 1975 | 7147 |
| `qwen3-asr-0.6b-accel-8t` | 808 | 2811 | 1486 | 2058 | 7188 |
| `apple-speechanalyzer-ref` | 102 | 308 | 180 | 350 | 862 |

## Part B — Sequential Local AI Cleanup (`llama-server --n-gpu-layers 0`, `Style::Clean`)

| Model (`Q4_K_M`) | Threads | Cold Ready | Quick (ms) | Messy (ms) | Jargon (ms) | Long (ms) | Prompt tok/s | Gen tok/s | Fillers / Jargon / Tags | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| Granite 4.0 H-1B (Q4_K_M) | 4 | 2021 ms | 976 | 1403 | 1779 | 6257 | 80.6 | 41.0 | no · 6/6 · tag leak! | 2078.8 MiB |
| Granite 4.0 H-1B (Q4_K_M) | 8 | 1159 ms | 2152 | 2744 | 3568 | 10779 | 52.2 | 17.6 | no · 6/6 · tag leak! | 2094.2 MiB |
| Qwen 2.5 1.5B (Q4_K_M) | 4 | 2156 ms | 771 | 1214 | 2113 | 7271 | 71.5 | 37.7 | yes · 6/6 · clean | 2157.8 MiB |
| Qwen 2.5 1.5B (Q4_K_M) | 8 | 1153 ms | 1286 | 1904 | 3470 | 11406 | 67.3 | 18.7 | yes · 6/6 · clean | 2238.6 MiB |
| Qwen 3.5 2B (Q4_K_M) | 4 | 4557 ms | 963 | 1462 | 2347 | 7256 | 86.0 | 31.5 | yes · 6/6 · clean | 2340.4 MiB |
| Qwen 3.5 2B (Q4_K_M) | 8 | 3157 ms | 1745 | 2517 | 4149 | 12121 | 61.3 | 16.3 | yes · 6/6 · clean | 2597.6 MiB |
| Granite 4.0 H-Micro 3B (Q4_K_M) | 4 | 9034 ms | 1242 | 2237 | 3468 | 11198 | 39.6 | 21.4 | yes · 6/6 · clean | 2611.7 MiB |
| Granite 4.0 H-Micro 3B (Q4_K_M) | 8 | 6804 ms | 1850 | 3518 | 5420 | 19253 | 29.8 | 11.5 | yes · 6/6 · clean | 2935.9 MiB |
| Qwen 3 4B (Q4_K_M) | 4 | 13186 ms | 4027 | 3656 | 11030 | 32509 | 23.4 | 6.4 | yes · 6/6 · clean | 3237.5 MiB |
| Qwen 3 4B (Q4_K_M) | 8 | — | >120 s timeout | — | — | — | — | — | timed out | — |

## Key Findings (Apple M2 8 GB CPU-Only)

- **4 threads (P-cores) vs 8 threads (4P+4E):** 4 threads outperformed 8 threads by **1.60–2.01×** on CPU-only Whisper and **1.86–2.34×** generation `tok/s` on CPU-only `llama-server` across every model tested, because 8 threads introduces GGML barrier contention across the 4 slower Efficiency cores.
- **CPU-only Speech winner:** `Whisper Small.en (Q5_1)` at 4 threads (`8.25 s` for 5 clips, `10.97× RT`, `3.77%` WER, `413.0 MiB` RSS) matched `Large v3 Turbo` WER (`3.77%`) at `3.5×` the speed and nearly half the RAM. `Apple SpeechAnalyzer` (Neural Engine/OS reference) ran the same 5 clips in `1.80 s` (`50.29× RT`, `13.8 MiB` RSS).
- **CPU-only Local AI winner:** `Qwen 3.5 2B (Q4_K_M)` at 4 threads (`31.52 tok/s`, `12.03 s` total across 4 prompts, fillers removed, `6/6` jargon terms, `clean` tags, `2,340.5 MiB` RSS), with `Qwen 2.5 1.5B` at 4 threads (`37.69 tok/s`, `11.37 s`, `2,157.8 MiB`) as the lightest filler-removing option (adds minor preamble/backticks). `Granite 4.0 H-1B` leaked `<transcript>` wrapper tags on `01_quick_reply` and left `Um` on `03_messy_speech`. `Qwen 3 4B` at 4 threads dropped to `6.41 tok/s` (`51.22 s`, `3,237.5 MiB`) and exceeded the `120 s` per-prompt timeout at 8 threads.

## Methodology & Caveats

- **Synthetic TTS pronunciation:** `/usr/bin/say` mispronounced technical literals (`Cargo.toml`, `kubectl`, `localhost:8080`) on `04_tech_jargon`, yielding e.g. `"Cargo Tombo"` / `"Quebec to get pods"` on `Apple SpeechAnalyzer` and `"Cargo Tomil"` on Whisper, which inflates absolute WER relative to live human speech.
- **`8.5 s` chunk-boundary cut on `05_long_brain_dump`:** All three CPU-only Whisper runs under `-ac 512` split continuous `/usr/bin/say` speech mid-word at `"workflows"` -> `"work"` when no pause existed in the `[6.0 s, 8.5 s]` search window; `Qwen3-ASR` (`25 s` chunks) kept `"workflows"` intact.
- **Single-pass Part B & background session note:** Part B (`llama-server --n-gpu-layers 0`) ran 1 timed pass per model/thread config after 1 warmup (`qwen3-4b-cpu-8t` timed out at `120 s` before completion, so its ready/RSS fields are `—`). An idle pre-existing Metal `llama-server` process (`3.1 MiB` swapped RSS from an earlier session) was resident during the benchmark.
- **CPU-only Whisper binary:** Part A measured Homebrew `whisper-server -ng` (`--no-gpu`) because Draftr's bundled macOS `draftr-whisper-worker` enables Metal (`use_gpu = true`).
