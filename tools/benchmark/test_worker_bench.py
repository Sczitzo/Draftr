"""Unit tests for v1.27.3 worker_bench.py framing, chunking, live-stop, and summary math."""

from __future__ import annotations

from array import array
import math
from pathlib import Path
import struct
import sys
import tempfile
import unittest
import wave

BENCH_DIR = Path(__file__).resolve().parent
if str(BENCH_DIR) not in sys.path:
    sys.path.insert(0, str(BENCH_DIR))

import worker_bench


def _write_wav(path: Path, samples: list[int], rate: int = 16000) -> None:
    with wave.open(str(path), "wb") as wav:
        wav.setnchannels(1)
        wav.setsampwidth(2)
        wav.setframerate(rate)
        wav.writeframes(array("h", samples).tobytes())


class TestWorkerBenchProtocolAndMath(unittest.TestCase):
    def test_encode_run_request_v060_matches_rust_wire_contract(self) -> None:
        chunk = array("f", [0.25, -0.5, 0.0, float("nan"), float("inf")])
        payload = worker_bench.encode_run_request(
            chunk, vocab="Cargo.toml, Draftr", language="en", protocol="v060"
        )
        sample_count = struct.unpack_from("<I", payload, 0)[0]
        self.assertEqual(sample_count, 5)
        floats = struct.unpack_from("<5f", payload, 4)
        self.assertEqual(floats, (0.25, -0.5, 0.0, 0.0, 0.0))

        off = 4 + 5 * 4
        vocab_len = struct.unpack_from("<I", payload, off)[0]
        off += 4
        vocab = payload[off : off + vocab_len].decode("utf-8")
        off += vocab_len
        lang_len = struct.unpack_from("<I", payload, off)[0]
        off += 4
        lang = payload[off : off + lang_len].decode("utf-8")
        off += lang_len

        self.assertEqual(vocab, "Cargo.toml, Draftr")
        self.assertEqual(lang, "en")
        self.assertEqual(off, len(payload))

    def test_encode_run_request_v042_omits_vocab_and_language_frames(self) -> None:
        chunk = array("f", [0.125, -0.25])
        payload = worker_bench.encode_run_request(
            chunk, vocab="ignored", language="en", protocol="v042"
        )
        self.assertEqual(len(payload), 4 + 2 * 4)
        sample_count = struct.unpack_from("<I", payload, 0)[0]
        self.assertEqual(sample_count, 2)

    def test_encode_run_request_rejects_empty_chunk(self) -> None:
        with self.assertRaises(ValueError):
            worker_bench.encode_run_request(array("f"))

    def test_compute_gpu_vram_delta_uses_post_exit_baseline_and_flags_zero_anomaly(self) -> None:
        delta, anomaly = worker_bench.compute_gpu_vram_delta(
            vram_during=2400.0, vram_before=2400.0, vram_after_exit=1682.0
        )
        self.assertEqual(delta, 718.0)
        self.assertFalse(anomaly)

        zero_delta, is_anomaly = worker_bench.compute_gpu_vram_delta(
            vram_during=1682.0, vram_before=1682.0, vram_after_exit=1682.0
        )
        self.assertEqual(zero_delta, 0.0)
        self.assertTrue(is_anomaly)

    def test_prepare_uses_rust_rms_silence_threshold_and_20s_chunking(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            # 25 s audio: first 17 s loud, 0.5 s quiet valley at 17..17.5 s, remaining loud
            loud = [4000] * (17 * 16000)
            quiet = [0] * (8000)
            tail = [4000] * (7 * 16000 + 8000)
            wav_path = Path(tmp) / "long.wav"
            _write_wav(wav_path, loud + quiet + tail)

            chunks, seconds, digest = worker_bench.prepare(wav_path)
            self.assertAlmostEqual(seconds, 25.0, places=3)
            self.assertEqual(len(digest), 64)
            self.assertEqual(len(chunks), 2)
            # First cut should land inside the 17.0..17.5 s quiet valley (around 272000..280000)
            self.assertGreaterEqual(len(chunks[0]), 272000)
            self.assertLessEqual(len(chunks[0]), 280800)
            self.assertEqual(len(chunks[0]) + len(chunks[1]), 25 * 16000)

            # Near-silent clip below 1e-4 RMS must be filtered out (matches src/speech.rs:171)
            silent_path = Path(tmp) / "silent.wav"
            _write_wav(silent_path, [1] * 16000)  # 1/32768 ~= 3.05e-5 < 1e-4
            silent_chunks, _, _ = worker_bench.prepare(silent_path)
            self.assertEqual(silent_chunks, [])

    def test_resolve_runtime_dir_prefers_v060_over_v042(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bundle = Path(tmp)
            v042 = bundle / "runtime" / "transcribe-0.4.2-cpu-vulkan"
            v060 = bundle / "runtime" / "transcribe-0.6.0-cpu-vulkan"
            v042.mkdir(parents=True)
            (v042 / "transcribe.dll").write_bytes(b"042")
            self.assertEqual(worker_bench.resolve_runtime_dir(bundle, None), v042)

            v060.mkdir(parents=True)
            (v060 / "transcribe.dll").write_bytes(b"060")
            self.assertEqual(worker_bench.resolve_runtime_dir(bundle, None), v060)

    def test_simulate_live_stop_tail_separates_streaming_vs_nonstreaming(self) -> None:
        # 22 s spoken audio: live_chunk_bounds is (18s, 15s) -> commits one 15..18s chunk before stop,
        # leaving a ~4..7s tail at key release.
        samples = array("f", [0.15] * (22 * 16000))
        # Non-streaming (Cohere Nano, speculative_tail=False):
        # At 0ms and 350ms post-speech release, the uncommitted tail must still be decoded on stop.
        committed_ns, tail_ns_0 = worker_bench.plan_live_stop_segments(
            samples, speculative_tail=False, hold_after_ms=0
        )
        _, tail_ns_350 = worker_bench.plan_live_stop_segments(
            samples, speculative_tail=False, hold_after_ms=350
        )
        self.assertEqual(len(committed_ns), 1)
        self.assertGreater(len(tail_ns_0), 0)
        self.assertEqual(len(tail_ns_0), len(tail_ns_350))

        # Streaming (Parakeet 0.6B, speculative_tail=True):
        # At 350ms post-audio hold, speculative tail already covered the ending; at 0ms release,
        # the uncommitted tail chunk still decodes on stop (worst-case 15-18s chunk-boundary model).
        committed_st, tail_st_0 = worker_bench.plan_live_stop_segments(
            samples, speculative_tail=True, hold_after_ms=0
        )
        _, tail_st_350 = worker_bench.plan_live_stop_segments(
            samples, speculative_tail=True, hold_after_ms=350
        )
        self.assertEqual(len(committed_st), 1)
        self.assertGreater(len(tail_st_0), 0)
        self.assertEqual(len(tail_st_350), 0)

    def test_summarize_runs_computes_median_mean_range_and_wer(self) -> None:
        def _run(ready: float, quick: float, total: float, edits: int, priv: float, ws: float, vram: float):
            return {
                "ready_ms": ready,
                "five_clips_ms": total,
                "rt_x": round(101810.0 / total, 2),
                "edits": edits,
                "words": 239,
                "wer_pct": round(100.0 * edits / 239.0, 2),
                "private_mib": priv,
                "working_set_mib": ws,
                "gpu_vram_delta_mib": vram,
                "trials": [
                    {"id": "warmup", "ms": 50.0, "text": "warm"},
                    {"id": "01_quick_reply", "ms": quick, "text": "hi.", "edits": 0, "words": 14},
                    {"id": "04_tech_jargon", "ms": 120.0, "text": "x.", "edits": edits, "words": 30},
                ],
            }

        cold = _run(2500.0, 65.0, 900.0, 3, 910.0, 1020.0, 620.0)
        warms = [
            _run(700.0, 60.0, 820.0, 3, 840.0, 960.0, 600.0),
            _run(740.0, 64.0, 850.0, 3, 844.0, 965.0, 610.0),
            _run(720.0, 62.0, 840.0, 3, 842.0, 962.0, 605.0),
        ]
        summary = worker_bench.summarize_runs(warms, cold_run=cold, total_audio_s=101.81)
        self.assertEqual(summary["warm_runs"], 3)
        self.assertEqual(summary["cold_ready_ms"], 2500.0)
        self.assertEqual(summary["ready_ms"]["median"], 720.0)
        self.assertEqual(summary["five_clips_ms"]["median"], 840.0)
        self.assertEqual(summary["five_clips_ms"]["min"], 820.0)
        self.assertEqual(summary["five_clips_ms"]["max"], 850.0)
        self.assertAlmostEqual(summary["rt_x"]["median"], round(101810.0 / 840.0, 2), places=2)
        self.assertEqual(summary["wer_pct"]["median"], 1.26)
        self.assertEqual(summary["edits"]["median"], 3)
        self.assertEqual(summary["per_clip_ms"]["01_quick_reply"]["median"], 62.0)
        self.assertEqual(summary["private_mib"]["median"], 842.0)
        self.assertEqual(summary["working_set_mib"]["median"], 962.0)
        self.assertEqual(summary["gpu_vram_delta_mib"]["median"], 605.0)
        self.assertTrue(math.isfinite(summary["five_clips_ms"]["mean"]))


if __name__ == "__main__":
    unittest.main()
