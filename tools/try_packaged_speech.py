"""Check that a packaged Windows copy turns speech into text with its own model, on the CPU.

Usage: python tools/try_packaged_speech.py dist/Draftr
Windows reads the benchmark's sentences aloud, and the packaged app writes them down.
"""

from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent / "benchmark"))
import bench
import worker_bench

MAX_WORD_ERRORS = 0.10


def main():
    package = Path(sys.argv[1]).resolve()
    models = list((package / "models").glob("*.gguf"))
    if len(models) != 1:
        raise SystemExit(f"Expected one packaged speech model, found {len(models)}")
    document = bench.load_prompts_doc()
    with tempfile.TemporaryDirectory(prefix="draftr-speech-", ignore_cleanup_errors=True) as folder:
        audio = Path(folder) / "audio"
        bench.synthesize_audio_clips(document, audio)
        prompts = [document["warmup"], *document["prompts"]]
        for prompt in prompts:
            prompt.setdefault("include_in_wer", False)
        clips = {prompt["id"]: worker_bench.prepare(audio / f"{prompt['id']}.wav") for prompt in prompts}
        result = worker_bench.measure(
            package, folder, prompts, clips,
            runtime_dir=worker_bench.resolve_runtime_dir(package, None),
            model_path=models[0], device="cpu", threads=4, timeout_s=300,
        )
    for trial in result["trials"]:
        print(f"{trial['id']}: {trial['text']}")
    words = sum(trial.get("words", 0) for trial in result["trials"])
    edits = sum(trial.get("edits", 0) for trial in result["trials"])
    if not words:
        raise SystemExit("No words were scored")
    print(f"{models[0].name}: {edits} of {words} words wrong ({edits / words:.1%})")
    if edits / words > MAX_WORD_ERRORS:
        raise SystemExit("The packaged app made too many mistakes")


if __name__ == "__main__":
    main()
