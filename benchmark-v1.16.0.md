# Archived Draftr v1.16.0 benchmark report

> These results are from December 2026. See the [v1.20.1 report](https://github.com/Sczitzo/Draftr/blob/main/tools/benchmark/v1.20.1.md) for the newer tests. Memory values below use MiB despite the original MB labels.

> **Mode & Acoustic Caveat:** Draftr Raw Local (no LLM) vs Wispr Flow Free (cloud LLM) vs Superwhisper (S1-Voice Raw Cloud) vs Superwhisper (Turbo Raw Local); synthesized TTS audio (Windows SAPI Microsoft Zira) routed via `SteelSeries Sonar - Microphone`. Differences reflect both speech/LLM pipeline choices (raw local transcription vs cloud LLM rewrite) and synthesized speech timing.

## Draftr Settings Snapshot

- Source: `%APPDATA%\Draftr\settings.json`
- `cleanup`: `False` | `live_preview`: `True` | `restore_clipboard`: `True` | `quiet_mode`: `False`
- `sounds`: `True` | `destination`: `LastApp` | `microphone`: `SteelSeries Sonar - Microphone (SteelSeries Sonar Virtual Audio Device)` | `auto_pause_media`: `False`
- `vocab_count`: `110` | `snippets_count`: `0`

## Executive Summary

_Aggregate WER includes only prompts with `include_in_wer == true` (excludes `warmup` and `03_messy_speech`). Latency is reported as median (min–max)._

| Metric | Draftr v1.16 (Just Dictate) | Wispr Flow (Free Cloud) | Superwhisper (S1-Voice Raw Cloud) | Superwhisper (Turbo Raw Local) |
| --- | --- | --- | --- | --- |
| Aggregate WER (`include_in_wer` only) | 2.9% (21/717 edits) | 5.9% (42/717 edits) | 1.3% (9/717 edits) | 3.6% (26/717 edits) |
| Latency median (min–max) | 78 ms (54–490) | 1398 ms (936–2438) | 120 ms (45–418) | 318 ms (233–905) |
| Delivery rate | 100.0% (15/15) | 100.0% (15/15) | 100.0% (15/15) | 100.0% (15/15) |
| Clipboard canary pass rate | 100.0% (15/15) | 100.0% (15/15) | 0.0% (0/15) | 0.0% (0/15) |
| Tech jargon (exact / normalized) | 0/18 exact · 6/18 norm | 7/18 exact · 12/18 norm | 9/18 exact · 12/18 norm | 9/18 exact · 9/18 norm |
| Messy speech (fillers left / self-correction) | 0 fillers · 0/3 corrected | 0 fillers · 3/3 corrected | 0 fillers · 0/3 corrected | 6 fillers · 0/3 corrected |
| Private Commit RAM (Idle -> Post-Prompt 5) | 471.5 MB -> 526.0 MB | 886.3 MB -> 921.2 MB | 1244.1 MB -> 1232.7 MB | 1194.1 MB -> 2911.4 MB |
| Offline / Cost | Yes (100% local CPU) · $0 / unlimited | No (cloud LLM) · Free tier (2,000 words/week cap) | No (cloud sv-1, no LLM) · Pro tier ($8.49/mo) | Yes (100% local Whisper) · Free tier ($0 / unlimited) |

## Hold-Duration Consistency

- No hold-duration skew detected (all prompts within `<= 0.75s` median delta).

## Per-Prompt Results

| Prompt | WER Included | Draftr v1.16 (Just Dictate) Latency | Draftr v1.16 (Just Dictate) Delivery | Draftr v1.16 (Just Dictate) Canary | Draftr v1.16 (Just Dictate) WER | Draftr v1.16 (Just Dictate) Hold (med) | Wispr Flow (Free Cloud) Latency | Wispr Flow (Free Cloud) Delivery | Wispr Flow (Free Cloud) Canary | Wispr Flow (Free Cloud) WER | Wispr Flow (Free Cloud) Hold (med) | Superwhisper (S1-Voice Raw Cloud) Latency | Superwhisper (S1-Voice Raw Cloud) Delivery | Superwhisper (S1-Voice Raw Cloud) Canary | Superwhisper (S1-Voice Raw Cloud) WER | Superwhisper (S1-Voice Raw Cloud) Hold (med) | Superwhisper (Turbo Raw Local) Latency | Superwhisper (Turbo Raw Local) Delivery | Superwhisper (Turbo Raw Local) Canary | Superwhisper (Turbo Raw Local) WER | Superwhisper (Turbo Raw Local) Hold (med) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `warmup` | No | 268 ms (268–268) | 1/1 | 1/1 | Excluded | 5.79s | 1939 ms (1939–1939) | 1/1 | 1/1 | Excluded | 5.78s | 58 ms (58–58) | 1/1 | 0/1 | Excluded | 5.99s | 8968 ms (8968–8968) | 1/1 | 0/1 | Excluded | 5.99s |
| `01_quick_reply` | Yes | 55 ms (54–62) | 3/3 | 3/3 | 0.0% | 6.08s | 949 ms (936–997) | 3/3 | 3/3 | 0.0% | 6.08s | 56 ms (45–66) | 3/3 | 0/3 | 0.0% | 6.29s | 235 ms (233–243) | 3/3 | 0/3 | 0.0% | 6.29s |
| `02_everyday_paragraph` | Yes | 75 ms (60–80) | 3/3 | 3/3 | 0.0% | 21.17s | 1272 ms (1247–1454) | 3/3 | 3/3 | 4.5% | 21.17s | 194 ms (147–219) | 3/3 | 0/3 | 0.0% | 21.37s | 385 ms (368–420) | 3/3 | 0/3 | 5.8% | 21.38s |
| `03_messy_speech` | No | 135 ms (123–140) | 3/3 | 3/3 | Excluded | 11.15s | 1070 ms (1022–2438) | 3/3 | 3/3 | Excluded | 11.15s | 92 ms (73–95) | 3/3 | 0/3 | Excluded | 11.36s | 271 ms (259–280) | 3/3 | 0/3 | Excluded | 11.36s |
| `04_tech_jargon` | Yes | 78 ms (71–117) | 3/3 | 3/3 | 23.3% | 15.25s | 1456 ms (1398–1484) | 3/3 | 3/3 | 21.1% | 15.25s | 120 ms (113–142) | 3/3 | 0/3 | 10.0% | 15.46s | 318 ms (315–319) | 3/3 | 0/3 | 18.9% | 15.45s |
| `05_long_brain_dump` | Yes | 439 ms (69–490) | 3/3 | 3/3 | 0.0% | 52.54s | 1828 ms (1673–1900) | 3/3 | 3/3 | 3.7% | 52.55s | 408 ms (393–418) | 3/3 | 0/3 | 0.0% | 52.75s | 897 ms (883–905) | 3/3 | 0/3 | 0.0% | 52.75s |

## Text Normalizer Rules

WER and normalized jargon matching apply `normalize_text(text)` in this exact order:
1. Trim leading/trailing whitespace and convert to lowercase.
2. Normalize curly apostrophes/quotes (`‘`/`’` -> `'`, `“`/`”` -> `"`).
3. Expand standard contractions (`can't` -> `cannot`, `won't` -> `will not`, `shan't` -> `shall not`, `let's` -> `let us`, `i'm` -> `i am`, `it's`/`that's`/`there's`/`here's`/`what's`/`who's`/`where's`/`when's`/`how's`/`he's`/`she's` -> `<stem> is`, plus `n't` -> `not`, `'ll` -> `will`, `'re` -> `are`, `'ve` -> `have`, `'d` -> `would`).
4. Replace hyphens, dashes, underscores, and punctuation with spaces.
5. Collapse consecutive whitespace to single spaces.
