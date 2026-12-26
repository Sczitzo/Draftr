"""Measure a trusted Windows Draftr release speech worker with the benchmark's synthetic clips."""

from __future__ import annotations

import argparse
from array import array
import ctypes
from ctypes import wintypes
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
from time import perf_counter, sleep
import wave

BENCH_DIR = Path(__file__).resolve().parent
if str(BENCH_DIR) not in sys.path:
    sys.path.insert(0, str(BENCH_DIR))

import bench

SAMPLE_RATE = 16_000
MAX_CHUNK_SAMPLES = 20 * SAMPLE_RATE
SEARCH_MIN_SAMPLES = 15 * SAMPLE_RATE
LIVE_MAX_CHUNK_SAMPLES = 18 * SAMPLE_RATE
LIVE_SEARCH_MIN_SAMPLES = 15 * SAMPLE_RATE
SILENCE_RMS_THRESHOLD = 1e-4
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000


def _rms(chunk: array) -> float:
    if not chunk:
        return 0.0
    return math.sqrt(sum(x * x for x in chunk) / len(chunk))


def _split_chunks_max(
    samples: array,
    max_samples: int = MAX_CHUNK_SAMPLES,
    search_min_samples: int = SEARCH_MIN_SAMPLES,
) -> list[array]:
    """Mirror `speech::split_chunks_max` in src/speech.rs."""
    n = len(samples)
    max_samples = max(max_samples, SAMPLE_RATE)
    search_min_samples = min(search_min_samples, max_samples)
    out: list[array] = []
    start = 0
    while start < n:
        end = min(start + max_samples, n)
        if end < n:
            lo = max(start + search_min_samples, max(0, end - 3 * SAMPLE_RATE))
            best = lo
            best_e = float("inf")
            at = lo
            while at < end:
                w = samples[at : min(at + 1600, n)]
                e = sum(x * x for x in w) / max(1, len(w))
                if e < best_e:
                    best_e = e
                    best = at
                at += 1600
            end = min(best + 800, n)
        out.append(samples[start:end])
        start = end
    return out


def load_wav_samples(path: Path) -> tuple[array, float, str]:
    with wave.open(str(path)) as wav:
        if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (SAMPLE_RATE, 1, 2):
            raise ValueError(f"Expected 16 kHz mono PCM16 in {path}")
        pcm = array("h", wav.readframes(wav.getnframes()))
    if not pcm:
        raise ValueError(f"Empty clip: {path}")
    samples = array("f", (v / 32768.0 for v in pcm))
    return samples, len(pcm) / SAMPLE_RATE, hashlib.sha256(pcm.tobytes()).hexdigest()


def prepare(path: Path) -> tuple[list[array], float, str]:
    """Mirror the 16 kHz split and RMS silence rules in src/speech.rs."""
    samples, seconds, digest = load_wav_samples(path)
    chunks = [c for c in _split_chunks_max(samples) if _rms(c) >= SILENCE_RMS_THRESHOLD]
    return chunks, seconds, digest


def is_speculative_tail_model(model_path: Path) -> bool:
    """Mirror `dll_model_profile` in src/speech.rs."""
    name = model_path.name.lower()
    if any(k in name for k in ("cohere-transcribe", "qwen3-asr", "parakeet-ultra")):
        return False
    return "parakeet" in name or not name


def plan_live_stop_segments(
    samples: array,
    *,
    speculative_tail: bool,
    hold_after_ms: int = 0,
) -> tuple[list[array], array]:
    """Plan committed background chunks vs. key-release tail decode under live_preview rules.

    Both Parakeet 0.6B and Cohere Nano commit completed 15-18 s pause chunks during long speech.
    Parakeet 0.6B (`speculative_tail=True`) also previews the active tail while speaking, so a
    350 ms post-speech hold catches up cleanly (0 samples left at key release), whereas an
    immediate 0 ms release still decodes the uncommitted tail window. Non-streaming models
    (`speculative_tail=False`) always decode the uncommitted tail at key release.
    """
    pieces = _split_chunks_max(
        samples,
        max_samples=LIVE_MAX_CHUNK_SAMPLES,
        search_min_samples=LIVE_SEARCH_MIN_SAMPLES,
    )
    if not pieces:
        return [], array("f")
    committed = [c for c in pieces[:-1] if _rms(c) >= SILENCE_RMS_THRESHOLD]
    tail = pieces[-1]
    if _rms(tail) < SILENCE_RMS_THRESHOLD:
        return committed, array("f")
    if speculative_tail and hold_after_ms >= 350:
        return committed, array("f")
    return committed, tail


def str_frame(text: str) -> bytes:
    data = text.encode("utf-8")
    return struct.pack("<I", len(data)) + data


def path_frame(path: Path) -> bytes:
    return str_frame(str(path))


def encode_run_request(
    chunk: array,
    *,
    vocab: str = "",
    language: str = "en",
    protocol: str = "v060",
) -> bytes:
    if len(chunk) == 0:
        raise ValueError("chunk must not be empty (u32(0) is the worker shutdown frame)")
    clean = array("f", (x if math.isfinite(x) else 0.0 for x in chunk))
    body = struct.pack("<I", len(clean)) + clean.tobytes()
    if protocol == "v042":
        return body
    if protocol != "v060":
        raise ValueError(f"Unsupported worker protocol: {protocol!r}")
    return body + str_frame(vocab) + str_frame(language)


def resolve_runtime_dir(bundle: Path, explicit: Path | None) -> Path:
    if explicit is not None:
        return explicit.resolve()
    for name in ("transcribe-0.6.0-cpu-vulkan", "transcribe-0.4.2-cpu-vulkan"):
        candidate = bundle / "runtime" / name
        if (candidate / "transcribe.dll").is_file():
            return candidate
    return bundle / "runtime" / "transcribe-0.6.0-cpu-vulkan"


def resolve_model_path(bundle: Path, explicit: Path | None) -> Path:
    if explicit is not None:
        return explicit.resolve()
    models = bundle / "models"
    parakeet = models / "parakeet-unified-en-0.6b-Q8_0.gguf"
    cohere = models / "cohere-transcribe-2.0-nano-Q8_0.gguf"
    return cohere if cohere.is_file() and not parakeet.is_file() else parakeet


def _read_exact(stream, count: int) -> bytes:
    buf = bytearray()
    while len(buf) < count:
        part = stream.read(count - len(buf))
        if not part:
            raise EOFError(f"Expected {count} bytes from worker, got {len(buf)}")
        buf.extend(part)
    return bytes(buf)


def exchange(worker: subprocess.Popen, request: bytes) -> str:
    assert worker.stdin is not None and worker.stdout is not None
    worker.stdin.write(request)
    worker.stdin.flush()
    status, length = struct.unpack("<BI", _read_exact(worker.stdout, 5))
    if length > 1024 * 1024:
        raise ValueError("Unexpected worker response length")
    data = _read_exact(worker.stdout, length)
    if status:
        raise RuntimeError(f"Worker error: {data[:256]!r}")
    return data.decode("utf-8", errors="replace").strip()


class _ProcessMemoryCounters(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
    ]


def sample_process_working_set_mb(pid: int) -> float | None:
    if sys.platform != "win32":
        return None
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CloseHandle.restype = wintypes.BOOL
    kernel32.K32GetProcessMemoryInfo.argtypes = [
        wintypes.HANDLE,
        ctypes.POINTER(_ProcessMemoryCounters),
        wintypes.DWORD,
    ]
    kernel32.K32GetProcessMemoryInfo.restype = wintypes.BOOL

    handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, int(pid))
    if not handle:
        return None
    try:
        counters = _ProcessMemoryCounters()
        counters.cb = ctypes.sizeof(counters)
        if not kernel32.K32GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            return None
        return round(counters.WorkingSetSize / (1024.0 * 1024.0), 2)
    finally:
        kernel32.CloseHandle(handle)


def sample_gpu_vram_used_mb() -> float | None:
    try:
        proc = subprocess.run(
            ["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"],
            capture_output=True,
            text=True,
            timeout=5,
            check=True,
        )
        first = proc.stdout.strip().splitlines()[0].strip()
        return float(first)
    except (OSError, subprocess.SubprocessError, IndexError, ValueError):
        return None


def _stats_dict(values: list[float]) -> dict[str, float] | None:
    clean = [float(v) for v in values if v is not None]
    if not clean:
        return None
    return {
        "median": round(statistics.median(clean), 2),
        "mean": round(statistics.mean(clean), 2),
        "min": round(min(clean), 2),
        "max": round(max(clean), 2),
    }


def summarize_runs(
    warm_runs: list[dict],
    *,
    cold_run: dict | None = None,
    total_audio_s: float = 101.81,
) -> dict:
    if not warm_runs:
        raise ValueError("warm_runs must not be empty")
    per_clip: dict[str, list[float]] = {}
    for run in warm_runs:
        for trial in run.get("trials", []):
            per_clip.setdefault(trial["id"], []).append(float(trial["ms"]))

    live_0: dict[str, list[float]] = {}
    live_350: dict[str, list[float]] = {}
    live_0_all: list[float] = []
    live_350_all: list[float] = []
    for run in warm_runs:
        for row in run.get("live_stop", []):
            live_0.setdefault(row["id"], []).append(float(row["stop_0ms_ms"]))
            live_350.setdefault(row["id"], []).append(float(row["stop_350ms_ms"]))
            live_0_all.append(float(row["stop_0ms_ms"]))
            live_350_all.append(float(row["stop_350ms_ms"]))

    five_ms_stats = _stats_dict([r["five_clips_ms"] for r in warm_runs])
    assert five_ms_stats is not None
    summary: dict = {
        "warm_runs": len(warm_runs),
        "total_audio_s": round(total_audio_s, 2),
        "cold_ready_ms": cold_run["ready_ms"] if cold_run else None,
        "cold_five_clips_ms": cold_run["five_clips_ms"] if cold_run else None,
        "ready_ms": _stats_dict([r["ready_ms"] for r in warm_runs]),
        "five_clips_ms": five_ms_stats,
        "rt_x": _stats_dict([r["rt_x"] for r in warm_runs]),
        "edits": _stats_dict([r["edits"] for r in warm_runs]),
        "words": warm_runs[0].get("words", 239),
        "wer_pct": _stats_dict([r["wer_pct"] for r in warm_runs]),
        "private_mib": _stats_dict([r["private_mib"] for r in warm_runs if r.get("private_mib") is not None]),
        "working_set_mib": _stats_dict(
            [r["working_set_mib"] for r in warm_runs if r.get("working_set_mib") is not None]
        ),
        "gpu_vram_delta_mib": _stats_dict(
            [r["gpu_vram_delta_mib"] for r in warm_runs if r.get("gpu_vram_delta_mib") is not None]
        ),
        "per_clip_ms": {cid: _stats_dict(vals) for cid, vals in per_clip.items()},
    }
    if live_0_all:
        summary["live_stop_0ms_ms"] = _stats_dict(live_0_all)
        summary["live_stop_350ms_ms"] = _stats_dict(live_350_all)
        summary["live_stop_per_clip_0ms_ms"] = {cid: _stats_dict(vals) for cid, vals in live_0.items()}
        summary["live_stop_per_clip_350ms_ms"] = {cid: _stats_dict(vals) for cid, vals in live_350.items()}
    return summary


def compute_gpu_vram_delta(
    vram_during: float | None,
    vram_before: float | None,
    vram_after_exit: float | None = None,
) -> tuple[float | None, bool]:
    """Compute GPU VRAM delta (MiB) and flag anomalous <=0 readings caused by WDDM lag."""
    if vram_during is None:
        return None, False
    baseline = vram_after_exit if vram_after_exit is not None else vram_before
    if baseline is None:
        return None, False
    raw_delta = vram_during - baseline
    if raw_delta <= 0.0:
        return 0.0, True
    return round(raw_delta, 2), False


def _wait_gpu_vram_settle(
    vram_during: float | None,
    *,
    max_wait_s: float = 2.5,
    poll_s: float = 0.25,
) -> float | None:
    """Wait briefly after worker exit so WDDM/Vulkan teardown releases VRAM before sampling."""
    sleep(0.4)
    deadline = perf_counter() + max_wait_s
    last = sample_gpu_vram_used_mb()
    prev = last
    while perf_counter() < deadline:
        if last is not None and vram_during is not None and (vram_during - last) > 32.0:
            sleep(poll_s)
            nxt = sample_gpu_vram_used_mb()
            if nxt is not None and abs(nxt - last) <= 4.0:
                return nxt
            last = nxt
            continue
        sleep(poll_s)
        nxt = sample_gpu_vram_used_mb()
        if nxt is not None and prev is not None and abs(nxt - prev) <= 4.0 and (
            vram_during is None or nxt < vram_during
        ):
            return nxt
        prev = last
        last = nxt
    return last


def measure(
    bundle: Path,
    profile: str,
    prompts: list[dict],
    clips: dict[str, tuple[list[array], float, str]],
    *,
    runtime_dir: Path,
    model_path: Path,
    device: str = "cpu",
    threads: int = 6,
    vocab: str = "",
    language: str = "en",
    protocol: str = "v060",
    live_stop_samples: dict[str, array] | None = None,
    timeout_s: int = 180,
) -> dict:
    init = path_frame(runtime_dir) + path_frame(model_path) + struct.pack("<i", threads)
    env = dict(
        os.environ,
        APPDATA=profile,
        LOCALAPPDATA=profile,
        DRAFTR_SPEECH_GPU="1" if device == "gpu" else "0",
    )
    vram_before = sample_gpu_vram_used_mb() if device == "gpu" else None
    vram_during: float | None = None
    result: dict = {"trials": []}
    start = perf_counter()
    with tempfile.TemporaryFile() as stderr_file:
        with subprocess.Popen(
            [bundle / "Draftr.exe", "--speech-worker"],
            cwd=bundle,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=stderr_file,
            env=env,
        ) as worker:
            timer = threading.Timer(timeout_s, worker.kill)
            timer.start()
            try:
                exchange(worker, init)
                result["ready_ms"] = round(1000.0 * (perf_counter() - start), 2)
                total_ms = 0.0
                total_audio_s = 0.0
                total_edits = 0
                total_words = 0
                for prompt in prompts:
                    chunks, secs, _ = clips[prompt["id"]]
                    t0 = perf_counter()
                    parts = []
                    for chunk in chunks:
                        req = encode_run_request(chunk, vocab=vocab, language=language, protocol=protocol)
                        out = exchange(worker, req)
                        if out:
                            parts.append(out)
                    elapsed = 1000.0 * (perf_counter() - t0)
                    text = " ".join(parts)
                    if not text:
                        raise RuntimeError(f"No text for {prompt['id']}")
                    trial: dict = {"id": prompt["id"], "ms": round(elapsed, 2), "text": text}
                    if prompt["id"] != "warmup":
                        total_ms += elapsed
                        total_audio_s += secs
                    if prompt["include_in_wer"]:
                        edits, words = bench.word_edit_counts(prompt["raw_reference"], text)
                        trial["edits"] = edits
                        trial["words"] = words
                        total_edits += edits
                        total_words += words
                    result["trials"].append(trial)

                result["five_clips_ms"] = round(total_ms, 2)
                result["rt_x"] = round((total_audio_s * 1000.0) / total_ms, 2) if total_ms > 0 else 0.0
                result["edits"] = total_edits
                result["words"] = total_words
                result["wer_pct"] = round(100.0 * total_edits / total_words, 2) if total_words else 0.0

                if live_stop_samples is not None:
                    spec_tail = is_speculative_tail_model(model_path)
                    live_rows = []
                    for prompt in prompts:
                        if prompt["id"] == "warmup":
                            continue
                        raw_samples = live_stop_samples[prompt["id"]]
                        _, tail_0 = plan_live_stop_segments(
                            raw_samples, speculative_tail=spec_tail, hold_after_ms=0
                        )
                        _, tail_350 = plan_live_stop_segments(
                            raw_samples, speculative_tail=spec_tail, hold_after_ms=350
                        )
                        if len(tail_0) > 0:
                            t_l0 = perf_counter()
                            exchange(
                                worker,
                                encode_run_request(tail_0, vocab=vocab, language=language, protocol=protocol),
                            )
                            ms_0 = round(1000.0 * (perf_counter() - t_l0), 2)
                        else:
                            ms_0 = 0.0
                        if len(tail_350) == 0:
                            ms_350 = 0.0
                        elif len(tail_350) == len(tail_0) and tail_350 == tail_0:
                            # Identical tail buffer (non-streaming model): reuse 0 ms timing to avoid
                            # artificial second-pass cache/clock warmth bias.
                            ms_350 = ms_0
                        else:
                            t_l350 = perf_counter()
                            exchange(
                                worker,
                                encode_run_request(tail_350, vocab=vocab, language=language, protocol=protocol),
                            )
                            ms_350 = round(1000.0 * (perf_counter() - t_l350), 2)
                        live_rows.append(
                            {
                                "id": prompt["id"],
                                "speculative_tail": spec_tail,
                                "tail_0ms_s": round(len(tail_0) / SAMPLE_RATE, 2),
                                "stop_0ms_ms": ms_0,
                                "tail_350ms_s": round(len(tail_350) / SAMPLE_RATE, 2),
                                "stop_350ms_ms": ms_350,
                            }
                        )
                    result["live_stop"] = live_rows

                priv = bench.sample_pids_private_ram_mb([worker.pid])
                result["private_mib"] = round(priv, 2) if priv is not None else None
                result["working_set_mib"] = sample_process_working_set_mb(worker.pid)
                if device == "gpu":
                    vram_during = sample_gpu_vram_used_mb()

                assert worker.stdin is not None
                worker.stdin.write(struct.pack("<I", 0))
                worker.stdin.flush()
                rc = worker.wait(timeout=10)
                if rc:
                    stderr_file.seek(0)
                    err_tail = stderr_file.read(4096).decode("utf-8", errors="replace").strip()
                    raise RuntimeError(f"Worker exited abnormally (rc={rc}): {err_tail}")
            except Exception as exc:
                stderr_file.seek(0)
                err_tail = stderr_file.read(4096).decode("utf-8", errors="replace").strip()
                if err_tail and err_tail not in str(exc):
                    raise RuntimeError(f"{exc} | worker stderr: {err_tail}") from exc
                raise
            finally:
                timer.cancel()
                if worker.poll() is None:
                    worker.kill()
                    worker.wait(timeout=5)
    if device == "gpu":
        vram_after = _wait_gpu_vram_settle(vram_during)
        delta, anomaly = compute_gpu_vram_delta(vram_during, vram_before, vram_after)
        result["gpu_vram_delta_mib"] = delta
        if anomaly:
            result["gpu_vram_anomaly"] = True
    else:
        result["gpu_vram_delta_mib"] = 0.0
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path, help="Folder containing Draftr.exe")
    parser.add_argument("--audio-dir", type=Path, default=bench.DEFAULT_AUDIO_DIR)
    parser.add_argument("--runtime", type=Path, default=None, help="Explicit transcribe runtime dir")
    parser.add_argument("--model", type=Path, default=None, help="Explicit speech GGUF model path")
    parser.add_argument("--device", choices=("cpu", "gpu"), default="cpu")
    parser.add_argument("--threads", type=int, default=6)
    parser.add_argument("--runs", type=int, default=5, help="Timed warm worker runs")
    parser.add_argument("--cold-runs", type=int, default=1, help="Initial cold worker run(s) recorded separately")
    parser.add_argument("--vocab", type=str, default="", help="Comma-separated priority vocabulary terms")
    parser.add_argument("--language", type=str, default="en")
    parser.add_argument("--protocol", choices=("v060", "v042"), default="v060")
    parser.add_argument(
        "--live-stop",
        action="store_true",
        help="Also measure key-release tail latency (0 ms and 350 ms hold) per prompt",
    )
    parser.add_argument("--timeout", type=int, default=180, help="Per-worker watchdog timeout (s)")
    parser.add_argument("--out", type=Path, default=None, help="Optional JSON output path")
    args = parser.parse_args(argv)

    bundle = args.bundle.resolve()
    runtime_dir = resolve_runtime_dir(bundle, args.runtime)
    model_path = resolve_model_path(bundle, args.model)

    doc = bench.load_prompts_doc()
    prompts = [doc["warmup"], *doc["prompts"]]
    clips = {p["id"]: prepare(args.audio_dir / (p["id"] + ".wav")) for p in prompts}
    live_samples = (
        {p["id"]: load_wav_samples(args.audio_dir / (p["id"] + ".wav"))[0] for p in prompts}
        if args.live_stop
        else None
    )
    info = {
        key: {"seconds": seconds, "pcm_sha256": digest, "chunks": len(chunks)}
        for key, (chunks, seconds, digest) in clips.items()
    }
    total_audio_s = sum(info[p["id"]]["seconds"] for p in doc["prompts"])

    with tempfile.TemporaryDirectory(prefix="draftr-worker-bench-") as profile:
        cold_runs = [
            measure(
                bundle,
                profile,
                prompts,
                clips,
                runtime_dir=runtime_dir,
                model_path=model_path,
                device=args.device,
                threads=args.threads,
                vocab=args.vocab,
                language=args.language,
                protocol=args.protocol,
                live_stop_samples=live_samples,
                timeout_s=args.timeout,
            )
            for _ in range(max(0, args.cold_runs))
        ]
        warm_runs = [
            measure(
                bundle,
                profile,
                prompts,
                clips,
                runtime_dir=runtime_dir,
                model_path=model_path,
                device=args.device,
                threads=args.threads,
                vocab=args.vocab,
                language=args.language,
                protocol=args.protocol,
                live_stop_samples=live_samples,
                timeout_s=args.timeout,
            )
            for _ in range(max(1, args.runs))
        ]

    payload = {
        "config": {
            "bundle": str(bundle),
            "runtime": str(runtime_dir),
            "model": str(model_path),
            "model_name": model_path.name,
            "model_bytes": model_path.stat().st_size,
            "speculative_tail": is_speculative_tail_model(model_path),
            "device": args.device,
            "threads": args.threads,
            "vocab": args.vocab,
            "language": args.language,
            "protocol": args.protocol,
            "live_stop": args.live_stop,
        },
        "clips": info,
        "cold_run": cold_runs[0] if cold_runs else None,
        "cold_runs": cold_runs,
        "runs": warm_runs,
        "summary": summarize_runs(
            warm_runs,
            cold_run=cold_runs[0] if cold_runs else None,
            total_audio_s=total_audio_s,
        ),
    }
    rendered = json.dumps(payload, indent=2)
    if args.out is not None:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(rendered + "\n", encoding="utf-8", newline="\n")
    else:
        print(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
