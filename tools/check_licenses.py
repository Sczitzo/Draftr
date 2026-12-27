"""Check the licence of every Rust package, font and sound that Draftr ships.

Run `python tools/check_licenses.py` from anywhere. It fails when something has a licence that
isn't on the list below, or an asset has no recorded source. Add an exception only after reading
the licence, with the reason next to it.
"""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys


APP = Path(__file__).resolve().parents[1]
MANIFESTS = (
    "Cargo.toml",
    "tools/live-input-setup/Cargo.toml",
    "tools/live-input-service/Cargo.toml",
)

# Permissive licences approved by the Open Source Initiative.
ALLOWED = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "ISC", "MIT", "MIT-0",
    "OFL-1.1", "Unicode-3.0", "Unlicense", "Zlib",
}
ALLOWED_WITH = {("Apache-2.0", "LLVM-exception")}

# Read by hand. Package name -> (the licences accepted for it, why).
EXCEPTIONS = {
    "webpki-roots": (
        {"CDLA-Permissive-2.0"},
        "Mozilla's list of certificate authorities. This is data under an open data licence.",
    ),
    "hexf-parse": (
        {"CC0-1.0"},
        "Public domain number parser used by the wgpu graphics library. The OSI has not reviewed CC0.",
    ),
    "epaint_default_fonts": (
        {"LicenseRef-UFL-1.0", "UFL-1.0", "Ubuntu-font-1.0"},
        "The Ubuntu font that egui embeds. Its licence allows free use and bundling.",
    ),
}

VCSL = "Versilian Community Sample Library"
FANTASY = "Fantasy Accessory SFX Library"
# Asset folder -> (licence, names that NOTICE.md must credit). Every file must match a pattern.
ASSETS = {
    "assets/fonts": ("OFL-1.1", ("Sora",), r"Sora-SemiBold\.ttf"),
    "assets/first-launch": ("OFL-1.1", ("Noto Sans",), r"(ja|zh|ko|ar|ru|hi)-(hello|sentence)\.png"),
    "assets/sounds": ("CC0-1.0", (VCSL, FANTASY), r"(deck|line)-[a-z]+(-2)?\.wav"),
}

# Nothing with these endings may sit outside the folders above.
ASSET_ENDINGS = {".ttf", ".otf", ".ttc", ".woff", ".woff2", ".wav", ".mp3", ".ogg", ".flac", ".m4a"}

# Shipped next to the app without being a Rust package. Reported, never hidden.
BUNDLED = (
    ("transcribe.cpp 0.6.0 speech runtime", "MIT", True),
    ("Cohere Transcribe 2.0 Nano speech model", "Apache-2.0", True),
)
# Speech and AI models that people can choose to download in the app.
OPTIONAL = (
    ("Parakeet Unified 0.6B speech model", "NVIDIA Open Model License", False),
    ("Parakeet Ultra 0.6B speech model", "CC-BY-4.0", False),
    ("Qwen3-ASR 1.7B speech model", "Apache-2.0", True),
    ("Whisper speech models", "MIT", True),
)


def tokens(expression):
    # Old manifests write "MIT/Apache-2.0" for a choice.
    return re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))


def allowed(expression, extra=frozenset()):
    """Whether an SPDX licence expression can be met with allowed licences."""
    words = tokens(expression)
    position = 0

    def peek():
        return words[position] if position < len(words) else None

    def take():
        nonlocal position
        word = peek()
        if word is None:
            raise ValueError(f"Incomplete licence expression: {expression!r}")
        position += 1
        return word

    def one():
        word = take()
        if word == "(":
            result = either()
            if take() != ")":
                raise ValueError(f"Unbalanced licence expression: {expression!r}")
            return result
        if word in (")", "AND", "OR", "WITH"):
            raise ValueError(f"Unexpected {word} in licence expression: {expression!r}")
        if peek() == "WITH":
            take()
            return (word, take()) in ALLOWED_WITH
        return word in ALLOWED or word in extra

    def both():
        result = one()
        while peek() == "AND":
            take()
            result = one() and result
        return result

    def either():
        result = both()
        while peek() == "OR":
            take()
            result = both() or result
        return result

    result = either()
    if peek() is not None:
        raise ValueError(f"Unexpected {peek()} in licence expression: {expression!r}")
    return result


def check_packages(packages):
    """Return (rows, problems) for packages from `cargo metadata`."""
    rows, problems = [], []
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        name, version = package["name"], package["version"]
        expression = package.get("license")
        label = f"{name} {version}"
        if not expression:
            problems.append(f"{label}: no licence is recorded")
            continue
        try:
            plain = allowed(expression)
            extra, reason = EXCEPTIONS.get(name, (frozenset(), ""))
            excepted = not plain and allowed(expression, extra)
        except ValueError as error:
            problems.append(f"{label}: {error}")
            continue
        if not plain and not excepted:
            problems.append(f"{label}: {expression} is not on the allowed list")
        rows.append((name, version, expression, reason if excepted else ""))
    return rows, problems


def tracked_files(root):
    if not (root / ".git").exists():
        return sorted(p for p in root.rglob("*") if p.is_file())
    names = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z"], check=True, stdout=subprocess.PIPE,
    ).stdout.decode("utf-8")
    return [root / name for name in names.split("\0") if name]


def check_assets(root):
    rows, problems = [], []
    notice = (root / "NOTICE.md").read_text(encoding="utf-8")
    for folder, (license_name, credits, pattern) in ASSETS.items():
        files = sorted(p for p in (root / folder).rglob("*") if p.is_file())
        if not files:
            problems.append(f"{folder}: no files found")
        for path in files:
            relative = path.relative_to(root / folder).as_posix()
            if not re.fullmatch(pattern, relative):
                problems.append(f"{folder}/{relative}: no source is recorded for this file")
        for credit in credits:
            if credit not in notice:
                problems.append(f"{folder}: NOTICE.md no longer credits {credit}")
        rows.append((folder, len(files), license_name, ", ".join(credits)))
    known = [root / folder for folder in ASSETS]
    for path in tracked_files(root):
        if path.suffix.lower() in ASSET_ENDINGS and not any(k in path.parents for k in known):
            problems.append(f"{path.relative_to(root).as_posix()}: no source is recorded for this file")
    return rows, problems


def shipped_packages(manifest):
    output = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--manifest-path", str(manifest)],
        check=True, stdout=subprocess.PIPE,
    ).stdout
    # Only Draftr's own package is skipped. A copied-in package still needs a licence.
    own = str(manifest.resolve())
    return [p for p in json.loads(output)["packages"] if str(Path(p["manifest_path"]).resolve()) != own]


def report(packages, assets, problems):
    lines = ["# Draftr licence check", ""]
    lines.append("Every package, font and sound passed." if not problems else "Needs a decision:")
    lines += [f"- {problem}" for problem in problems]
    for title, parts in (("Shipped beside the app", BUNDLED), ("Optional speech downloads", OPTIONAL)):
        lines += ["", f"## {title}", ""]
        for name, license_name, open_source in parts:
            note = "" if open_source else " (not an OSI-approved open source licence)"
            lines.append(f"- {name}: {license_name}{note}")
    lines += ["", "## Fonts and sounds", ""]
    lines += [f"- {folder} ({count} files): {name}, from {credit}" for folder, count, name, credit in assets]
    lines += ["", f"## Rust packages ({len(packages)})", "", "| Package | Version | Licence | Exception |", "| --- | --- | --- | --- |"]
    lines += [f"| {name} | {version} | {expression} | {reason} |" for name, version, expression, reason in packages]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, help="also write the full list to this file")
    args = parser.parse_args()
    found = {}
    for manifest in MANIFESTS:
        for package in shipped_packages(APP / manifest):
            found[(package["name"], package["version"])] = package
    packages, problems = check_packages(found.values())
    assets, asset_problems = check_assets(APP)
    problems += asset_problems
    if args.report:
        args.report.write_text(report(packages, assets, problems), encoding="utf-8")
    print(f"Checked {len(packages)} packages and {sum(row[1] for row in assets)} fonts and sounds.")
    for problem in problems:
        print(f"  {problem}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
