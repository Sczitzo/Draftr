"""Measure a trusted, extracted Windows release with the benchmark's synthetic clips."""

import argparse
from array import array
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import threading
from time import perf_counter
import wave

import bench


def prepare(path):
    """Mirror the 16 kHz Parakeet split and silence rules in src/speech.rs."""
    with wave.open(str(path)) as wav:
        if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (16000, 1, 2):
            raise ValueError(f"Expected 16 kHz mono PCM16 in {path}")
        pcm = array("h", wav.readframes(wav.getnframes()))
    if not pcm:
        raise ValueError(f"Empty clip: {path}")
    samples = array("f", (v / 32768 for v in pcm))
    frames = []
    start = 0
    while start < len(samples):
        end = min(start + 320000, len(samples))
        if end < len(samples):
            windows = range(end - 48000, end, 1600)
            quiet = min(windows, key=lambda i: sum(x*x for x in samples[i:i+1600]))
            end = quiet + 800
        chunk = samples[start:end]
        if sum(x*x for x in chunk) / len(chunk) >= 1e-8:
            frames.append(struct.pack("<I", len(chunk)) + chunk.tobytes())
        start = end
    return frames, len(pcm) / 16000, hashlib.sha256(pcm.tobytes()).hexdigest()


def path_frame(path):
    data = str(path).encode("utf-8")
    return struct.pack("<I", len(data)) + data


def exchange(worker, request):
    worker.stdin.write(request)
    worker.stdin.flush()
    status, length = struct.unpack("<BI", worker.stdout.read(5))
    if length > 1024 * 1024:
        raise ValueError("Unexpected worker response length")
    data = worker.stdout.read(length)
    if len(data) != length or status:
        raise RuntimeError(f"Worker error: {data[:256]!r}")
    return data.decode("utf-8").strip()


def measure(bundle, profile, prompts, clips):
    init = (path_frame(bundle / "runtime/transcribe-0.4.2-cpu-vulkan")
            + path_frame(bundle / "models/parakeet-unified-en-0.6b-Q8_0.gguf")
            + struct.pack("<i", 8))
    env = dict(os.environ, APPDATA=profile, LOCALAPPDATA=profile)
    result = {"trials": []}
    start = perf_counter()
    with subprocess.Popen([bundle / "Draftr.exe", "--speech-worker"], cwd=bundle,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env) as worker:
        timer = threading.Timer(120, worker.kill)
        timer.start()
        try:
            exchange(worker, init)
            result["ready_ms"] = round(1000 * (perf_counter() - start), 2)
            for prompt in prompts:
                frames = clips[prompt["id"]][0]
                start = perf_counter()
                text = " ".join(filter(None, (exchange(worker, frame) for frame in frames)))
                elapsed = 1000 * (perf_counter() - start)
                if not text:
                    raise RuntimeError(f"No text for {prompt['id']}")
                trial = {"id": prompt["id"], "ms": round(elapsed, 2), "text": text}
                if prompt["include_in_wer"]:
                    trial["edits"], trial["words"] = bench.word_edit_counts(prompt["raw_reference"], text)
                result["trials"].append(trial)
            result["private_mib"] = bench.sample_pids_private_ram_mb([worker.pid])
            worker.stdin.write(struct.pack("<I", 0))
            worker.stdin.flush()
            if worker.wait(timeout=10):
                raise RuntimeError("Worker exited abnormally")
        finally:
            timer.cancel()
            if worker.poll() is None:
                worker.kill()
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path, help="Folder containing Draftr.exe")
    parser.add_argument("--audio-dir", type=Path, default=bench.DEFAULT_AUDIO_DIR)
    args = parser.parse_args()
    doc = bench.load_prompts_doc()
    prompts = [doc["warmup"], *doc["prompts"]]
    clips = {p["id"]: prepare(args.audio_dir / (p["id"] + ".wav")) for p in prompts}
    info = {key: {"seconds": seconds, "pcm_sha256": digest, "chunks": len(frames)}
            for key, (frames, seconds, digest) in clips.items()}
    with tempfile.TemporaryDirectory() as profile:
        runs = [measure(args.bundle.resolve(), profile, prompts, clips) for _ in range(5)]
    print(json.dumps({"clips": info, "runs": runs}, indent=2))


if __name__ == "__main__":
    main()
