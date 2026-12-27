"""Rebuild src/speech_picks.json, the speech model comparison that Draftr carries.

The scores come from the makers of transcribe.cpp, the speech engine Draftr uses:

    git clone --depth 1 https://github.com/handy-computer/transcribe.cpp
    python tools/update_speech_picks.py transcribe.cpp/catalog

Add `--check` to change nothing. It fails when the file is out of date. Both ways list models that
Draftr doesn't offer yet and that beat a pick by more than chance. Offering one is a decision for
the maintainer, after trying it in Draftr.
"""

import argparse
from datetime import date
import json
from pathlib import Path
import sys


PICKS = Path(__file__).resolve().parents[1] / "src" / "speech_picks.json"

# Draftr's model id -> (its name in the catalog, seconds of work per second of speech, same file?).
# Speeds: Draftr v1.27.3 on one Windows PC, December 22, 2026, tools/benchmark/v1.27.3-speech-models.md.
# The catalog tests Q8_0 files. Where Draftr offers another file of the same model, the score is close.
MODELS = {
    "transcribe:cohere-transcribe-2.0-nano": ("cohere-transcribe-2.0-nano", 0.067, True),
    "parakeet-unified-en-0.6b": ("parakeet-unified-en-0.6b", 0.078, True),
    "transcribe:parakeet-ultra-0.6b": ("parakeet-ultra", 0.082, True),
    "transcribe:qwen3-asr-1.7b": ("qwen3-asr-1.7b", 0.275, False),
    "whisper:ggml-large-v3-turbo-q5_0.bin": ("whisper-large-v3-turbo", 0.765, False),
    "whisper:ggml-medium.en-q5_0.bin": ("whisper-medium.en", 0.472, False),
    "whisper:ggml-small.en-q5_1.bin": ("whisper-small.en", 0.137, False),
}
# The catalog names the license of the copy it tested. Draftr downloads these from whisper.cpp, under
# OpenAI's own MIT license, as in tools/check_licenses.py.
LICENSES = {name: "MIT" for name in MODELS if name.startswith("whisper:")}
# The only one that shows words while someone is still speaking.
LIVE = "parakeet-unified-en-0.6b"
# The languages in Draftr's list (SPEECH_LANGUAGE_OPTIONS in src/storage.rs).
LANGUAGES = ("en", "es", "fr", "de", "pt", "it", "nl", "ja", "zh", "ko", "hi", "ru", "pl", "tr", "ar")
QUICK = 0.15  # At most this much work per second of speech feels instant on an ordinary PC.
MAX_BYTES = 2500 * 1024 * 1024  # MAX_SPEECH_MODEL_BYTES in src/models.rs.
OPEN = {"apache-2.0", "mit", "cc-by-4.0", "bsd-3-clause"}


def errors(entry, dataset="fleurs"):
    """Language -> [mistakes in 100, lowest likely, highest likely]. FLEURS covers every language."""
    found = {}
    for row in entry.get("accuracy_benchmarks", []):
        if row["dataset"] == dataset and row.get("quant") == "Q8_0" and row["language"] in LANGUAGES and None not in (row.get("ci95") or [None]):
            found[row["language"]] = [row["err_pct"], *row["ci95"]]
    return found


def beats(new, old):
    """Better by more than chance, in every test that both took."""
    shared = [(new[d], old[d]) for d in new if new[d] and old.get(d)]
    return bool(shared) and all(n[2] < o[0] for n, o in shared)


def choose(models, language, second=None):
    """The everyday pick, and others only where they are clearly better at something.

    `second` holds the scores of a larger test, LibriSpeech, which exists for English only.
    """
    second = second or {}
    scored = {name: m["errors"][language] for name, m in models.items() if language in m["errors"]}
    if not scored:
        return None
    quick = {name: e for name, e in scored.items() if models[name]["speed"] <= QUICK} or scored
    limit = min(quick.values())[2]
    # Scores this close are a tie, so the quicker one wins.
    everyday = min((n for n, e in quick.items() if e[0] <= limit), key=lambda n: models[n]["speed"])
    pick = {"everyday": everyday}
    if LIVE != everyday and LIVE in scored and scored[LIVE][0] <= scored[everyday][2]:
        pick["live"] = LIVE
    both = {n: {"fleurs": e, "librispeech": second.get(n)} for n, e in scored.items()}
    better = [n for n in scored if beats(both[n], both[everyday])]
    if better:
        pick["accurate"] = min(better, key=lambda n: scored[n][0])
    return pick


def build(catalog, checked):
    models = {}
    for name, (variant, speed, same_file) in MODELS.items():
        entry = catalog[variant]
        models[name] = {
            "license": LICENSES.get(name, entry["license"]["display"]),
            "speed": speed,
            "same_file": same_file,
            "errors": errors(entry),
        }
    second = {name: errors(catalog[MODELS[name][0]], "librispeech").get("en") for name in models}
    picks = {language: choose(models, language, second if language == "en" else None) for language in LANGUAGES}
    return {"checked": checked, "models": models, "picks": {k: v for k, v in picks.items() if v}}


def tested(catalog, data, name, language):
    libri = errors(catalog.get(MODELS[name][0], {}), "librispeech").get("en") if language == "en" else None
    return {"fleurs": data["models"][name]["errors"][language], "librispeech": libri}


def worth_a_look(catalog, data):
    """Models Draftr doesn't offer, may ship, and that beat every pick by more than chance."""
    known = {variant for variant, _, _ in MODELS.values()}
    found = []
    for variant, entry in sorted(catalog.items()):
        size = next((d["size_bytes"] for d in entry.get("downloads", []) if d["quant"] == "Q8_0"), None)
        if variant in known or entry["license"]["spdx"] not in OPEN or not size or size > MAX_BYTES:
            continue
        better = []
        for language, scores in errors(entry).items():
            tests = {"fleurs": scores, "librispeech": errors(entry, "librispeech").get("en") if language == "en" else None}
            pick = data["picks"].get(language)
            if pick and all(beats(tests, tested(catalog, data, name, language)) for name in pick.values()):
                better.append(language)
        # Half the languages or English: one lucky language isn't news.
        if better and ("en" in better or len(better) * 2 >= len(errors(entry))):
            found.append(f"{entry['display_name']}: {', '.join(better)} ({size / 1e6:.0f} MB, {entry['license']['display']})")
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("catalog", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    catalog = {}
    for path in args.catalog.glob("[!_]*.json"):
        entry = json.loads(path.read_text(encoding="utf-8"))
        catalog[entry["variant"]] = entry
    old = json.loads(PICKS.read_text(encoding="utf-8")) if PICKS.exists() else {}
    today = date.today()
    data = build(catalog, f"{today:%B} {today.day}, {today.year}")
    changed = {k: v for k, v in data.items() if k != "checked"} != {k: v for k, v in old.items() if k != "checked"}
    if not args.check:
        PICKS.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print("Changed" if changed else "Same scores and picks")
    for line in worth_a_look(catalog, data):
        print("Worth a look:", line)
    return 1 if args.check and changed else 0


if __name__ == "__main__":
    sys.exit(main())
