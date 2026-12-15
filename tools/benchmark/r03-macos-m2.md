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
| Whisper Small.en (Q5_1) | CPU-only (-ng -ac 512) | 4 | 494 ms | 7024 ms | 12.88× | 2.51% (6/239) | 2/30 | 416.5 MiB |
| Whisper Small.en (Q5_1) | CPU-only (-ng -ac 512) | 8 | 165 ms | 12118 ms | 7.47× | 2.51% (6/239) | 2/30 | 415.1 MiB |
| Whisper Medium.en (Q5_0) | CPU-only (-ng -ac 512) | 4 | 491 ms | 17610 ms | 5.14× | 4.60% (11/239) | 5/30 | 895.4 MiB |
| Whisper Medium.en (Q5_0) | CPU-only (-ng -ac 512) | 8 | 273 ms | 27054 ms | 3.35× | 4.60% (11/239) | 5/30 | 894.9 MiB |
| Whisper Large v3 Turbo (Q5_0) | CPU-only (-ng -ac 512) | 4 | 490 ms | 23921 ms | 3.78× | 2.93% (7/239) | 3/30 | 807.9 MiB |
| Whisper Large v3 Turbo (Q5_0) | CPU-only (-ng -ac 512) | 8 | 273 ms | 29998 ms | 3.02× | 2.93% (7/239) | 3/30 | 808.1 MiB |
| Qwen3-ASR 0.6B (Accelerate) | CPU + Accelerate BLAS | 4 | 2955 ms | 13995 ms | 6.47× | 5.02% (12/239) | 7/30 | 2070.1 MiB |
| Qwen3-ASR 0.6B (Accelerate) | CPU + Accelerate BLAS | 8 | 2440 ms | 14337 ms | 6.31× | 5.02% (12/239) | 7/30 | 2597.5 MiB |
| Apple SpeechAnalyzer (Ref) | macOS Neural Engine / Reference | — | 601 ms | 1800 ms | 50.29× | 8.79% (21/239) | 12/30 | 13.8 MiB |

### Per-Clip Median Latency (ms)

| Config | 01_quick_reply | 02_everyday | 03_messy | 04_tech_jargon | 05_long_dump |
| --- | ---: | ---: | ---: | ---: | ---: |
| `whisper-small.en-q5_1-cpu-4t` | 533 | 1195 | 576 | 1132 | 3553 |
| `whisper-small.en-q5_1-cpu-8t` | 886 | 2133 | 1037 | 1895 | 6225 |
| `whisper-medium.en-q5_0-cpu-4t` | 1363 | 3036 | 1518 | 2816 | 8843 |
| `whisper-medium.en-q5_0-cpu-8t` | 2021 | 4829 | 2624 | 4425 | 13329 |
| `whisper-large-v3-turbo-q5_0-cpu-4t` | 1946 | 4031 | 2008 | 3965 | 11996 |
| `whisper-large-v3-turbo-q5_0-cpu-8t` | 2512 | 5026 | 2449 | 4805 | 15996 |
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

- **4 threads (P-cores) vs 8 threads (4P+4E):** 4 threads outperformed 8 threads by **1.25–1.73×** on CPU-only Whisper and **1.86–2.34×** generation `tok/s` on CPU-only `llama-server` across every model tested, because 8 threads introduces GGML barrier contention across the 4 slower Efficiency cores.
- **CPU-only Speech winner:** `Whisper Small.en (Q5_1)` at 4 threads (`7.02 s` for 5 clips, `12.88× RT`, `2.51%` WER, `416.5 MiB` RSS) vs `Large v3 Turbo` (`2.93%` WER) at `3.4×` the speed and nearly half the RAM. `Apple SpeechAnalyzer` (Neural Engine/OS reference) ran the same 5 clips in `1.80 s` (`50.29× RT`, `13.8 MiB` RSS).
- **CPU-only Local AI winner:** `Qwen 3.5 2B (Q4_K_M)` at 4 threads (`31.52 tok/s`, `12.03 s` total across 4 prompts, fillers removed, `6/6` jargon terms, `clean` tags, `2,340.5 MiB` RSS), with `Qwen 2.5 1.5B` at 4 threads (`37.69 tok/s`, `11.37 s`, `2,157.8 MiB`) as the lightest filler-removing option (adds minor preamble/backticks). `Granite 4.0 H-1B` leaked `<transcript>` wrapper tags on `01_quick_reply` and left `Um` on `03_messy_speech`. `Qwen 3 4B` at 4 threads dropped to `6.41 tok/s` (`51.22 s`, `3,237.5 MiB`) and exceeded the `120 s` per-prompt timeout at 8 threads.

## Methodology & Caveats

- **Synthetic TTS pronunciation:** `/usr/bin/say` mispronounced technical literals (`Cargo.toml`, `kubectl`, `localhost:8080`) on `04_tech_jargon` (and dropped `"key"` in `"hotkey"` on `05_long_brain_dump`), yielding e.g. `"Cargo Tombo"` / `"Quebec to get pods"` on `Apple SpeechAnalyzer` and `"Cargo Tomil"` on Whisper, which inflates absolute WER relative to live human speech.
- **Pause-aware `-ac 512` word-boundary chunking (`split_whisper_server_chunks`):** CPU-only Whisper runs target `<= 8.5 s` chunks on genuine `>= 160 ms` pauses and use bounded `-ac 512` headroom up to `9.6 s` (leaving `0.64 s` margin inside `10.24 s`) when continuous speech crosses `8.5 s`, keeping `"workflows."` (`05_long_brain_dump`) and `"prepare."` (`03_messy_speech`) intact without mid-word truncation.
- **Single-pass Part B & background session note:** Part B (`llama-server --n-gpu-layers 0`) ran 1 timed pass per model/thread config after 1 warmup (`qwen3-4b-cpu-8t` timed out at `120 s` before completion, so its ready/RSS fields are `—`). An idle pre-existing Metal `llama-server` process (`3.1 MiB` swapped RSS from an earlier session) was resident during the benchmark.
- **CPU-only Whisper binary:** Part A measured Homebrew `whisper-server -ng` (`--no-gpu`) because Draftr's bundled macOS `draftr-whisper-worker` enables Metal (`use_gpu = true`).
