"""Check that a packaged Mac copy opens, keeps an older version's data, and understands speech.

Usage: python3 tools/macos/try_packaged_app.py dist/Draftr-macos-arm64.dmg --shots shots
Only for GitHub's throwaway Macs: it replaces /Applications/Draftr.app and writes to its data folder.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import wave

ROOT = Path(__file__).resolve().parents[2]
APP = Path("/Applications/Draftr.app")
DATA = Path.home() / "Library/Application Support/Draftr"
CRASHES = Path.home() / "Library/Logs/DiagnosticReports"

# The last Mac version before this check existed, so the oldest one people upgrade from.
OLD_VERSION = "1.24.1"
OLD_URL = "https://github.com/Sczitzo/Draftr/releases/download/v1.24.1/Draftr-v1.24.1-macos-arm64.dmg"
OLD_SHA256 = "2818eb0427fff628234da23870c955d24c25fdb6d1eada6714b1a94c0bd31a3e"

# "Whisper Small English" in src/models.rs.
MODEL_URL = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.en-q5_1.bin"
MODEL_SHA256 = "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30"

FRAME_MAGIC = 0x44525731
MAX_WORD_ERRORS = 0.10
NOTE = "Upgrade check note"
PAGES = ["dictate", "lab", "meetings", "scratchpad", "transforms", "settings"]


def run(*command, timeout=120, **options):
    return subprocess.run([str(part) for part in command], check=True, timeout=timeout, **options)


def output(*command, timeout=60):
    return run(*command, timeout=timeout, capture_output=True, text=True).stdout


def download(url, path, sha256):
    run("curl", "--fail", "--location", "--silent", "--show-error", "--retry", "5", "--retry-all-errors",
        "--output", path, url, timeout=600)
    found = hashlib.sha256(path.read_bytes()).hexdigest()
    if found != sha256:
        raise SystemExit(f"{url} has SHA-256 {found}, expected {sha256}")


def log_who_holds(dmg):
    """Which programs have this file open, and which disk images macOS has open."""
    for command in (["sudo", "-n", "lsof", str(dmg)], ["hdiutil", "info"]):
        print("$", *command, file=sys.stderr, flush=True)
        try:
            subprocess.run(command, stdout=sys.stderr, timeout=30)
        except (OSError, subprocess.TimeoutExpired) as error:
            print(error, file=sys.stderr, flush=True)


def attach(dmg, folder, mount):
    """hdiutil sometimes says "Resource temporarily unavailable" about a file, and still does three minutes
    later. So every try opens a new copy."""
    for wait in (0, 3, 6, 9):
        copy = folder / f"copy-{wait}.dmg"
        shutil.copyfile(dmg, copy)
        time.sleep(wait)
        try:
            return run("hdiutil", "attach", copy, "-nobrowse", "-readonly", "-mountpoint", mount, stdout=subprocess.DEVNULL)
        except subprocess.CalledProcessError as error:
            failed = error
            log_who_holds(copy)
    raise failed


def install(dmg):
    """Do what a person does: open the disk image and drag the app over the old one."""
    with tempfile.TemporaryDirectory(prefix="draftr-dmg-") as name:
        folder = Path(name)
        mount = folder / "mount"
        mount.mkdir()
        attach(dmg, folder, mount)
        try:
            shutil.rmtree(APP, ignore_errors=True)
            run("ditto", mount / "Draftr.app", APP)
        finally:
            run("hdiutil", "detach", mount, "-force", stdout=subprocess.DEVNULL)


def app_version():
    with open(APP / "Contents/Info.plist", "rb") as file:
        return plistlib.load(file)["CFBundleShortVersionString"]


def running():
    found = subprocess.run(["pgrep", "-f", f"^{APP}/Contents/MacOS/draftr$"], capture_output=True, text=True)
    return [int(pid) for pid in found.stdout.split()]


def crash_files():
    return {path.name for path in CRASHES.glob("draftr*")} if CRASHES.is_dir() else set()


def open_app(label, seconds, shots):
    """Open the app, leave it alone for a while, and check that the same process is still there."""
    before = crash_files()
    last_error = DATA / "last-error.txt"
    last_error.unlink(missing_ok=True)
    run("open", APP)
    first = []
    for _ in range(20):
        time.sleep(0.5)
        first = running()
        if first:
            break
    if len(first) != 1:
        raise SystemExit(f"{label} did not start (processes: {first})")
    time.sleep(seconds)
    subprocess.run(["screencapture", "-x", str(shots / f"{label}.png")], timeout=60)
    if running() != first:
        raise SystemExit(f"{label} stopped or restarted by itself (was {first}, now {running()})")
    if crash_files() - before:
        raise SystemExit(f"{label} crashed: {sorted(crash_files() - before)}")
    if last_error.exists():
        raise SystemExit(f"{label} wrote an error report:\n{last_error.read_text(errors='replace')[:4000]}")
    os.kill(first[0], signal.SIGTERM)
    for _ in range(40):
        if not running():
            break
        time.sleep(0.25)
    else:
        raise SystemExit(f"{label} did not quit")
    print(f"ok: {label} opened and stayed open for {seconds} seconds")


def cli(*arguments):
    return output(APP / "Contents/Helpers/draftr-cli", *arguments)


def check_signer(certificate):
    """macOS keeps a permission only for an app with exactly this rule."""
    rule = f'identifier "com.sczitzo.draftr" and certificate leaf = H"{certificate.lower()}"'
    shown = output("codesign", "-d", "-r-", APP)
    if f"designated => {rule}" not in shown.splitlines():
        raise SystemExit(f"The app should have the rule {rule}, but has: {shown}")
    for program in [APP, *sorted((APP / "Contents/Helpers").iterdir())]:
        run("codesign", "--verify", "--strict", f'-R=certificate leaf = H"{certificate}"', program)
    print(f"ok: signed with certificate {certificate}")


def check_bundle(version):
    run("codesign", "--verify", "--deep", "--strict", APP)
    if app_version() != version:
        raise SystemExit(f"The app says it is {app_version()}, expected {version}")
    programs = [APP / "Contents/MacOS/draftr", *sorted((APP / "Contents/Helpers").iterdir())]
    for program in programs:
        if output("lipo", "-archs", program).split() != ["arm64"]:
            raise SystemExit(f"{program.name} is not an Apple Silicon program")
        outside = [line.split()[0] for line in output("otool", "-L", program).splitlines()[1:]
                   if not line.strip().startswith(("/System/", "/usr/lib/"))]
        if outside:
            raise SystemExit(f"{program.name} needs files that other Macs don't have: {outside}")
    print(f"ok: signature, version {version} and programs ({', '.join(p.name for p in programs)})")
    # Draftr asks itself this way what macOS allows. Any other code would leave it guessing.
    code = subprocess.run([str(programs[0]), "--look-up-keys"], timeout=30).returncode
    if code not in range(64, 68):
        raise SystemExit(f"The app answered {code} when asked what macOS allows")
    print("ok: the app can look up what macOS allows")


def check_screens(shots):
    program = APP / "Contents/MacOS/draftr"
    with tempfile.TemporaryDirectory(prefix="draftr-ui-") as folder:
        run(program, "--ui-check", folder, timeout=300)
        report = json.loads((Path(folder) / "result.json").read_text())
    if not report["passed"] or not all(check["ok"] for check in report["checks"]):
        raise SystemExit("The interface check failed")
    print(f"ok: the interface check drew {len(report['checks'])} screens")
    for page in PAGES:
        shot = shots / f"page-{page}.png"
        run(program, "--screenshot", shot, "--page", page, timeout=120)
        if not shot.is_file():
            raise SystemExit(f"No picture of the {page} page")
    print(f"ok: pictures of {', '.join(PAGES)}")


def check_mcp(version):
    request = {"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"protocolVersion": "2024-11-05", "capabilities": {},
                          "clientInfo": {"name": "check", "version": "1"}}}
    reply = run(APP / "Contents/MacOS/draftr", "mcp", input=json.dumps(request) + "\n",
                capture_output=True, text=True, timeout=30).stdout
    found = json.loads(reply.splitlines()[0])["result"]["serverInfo"]["version"]
    if found != version:
        raise SystemExit(f"The MCP server says it is {found}, expected {version}")
    print("ok: the MCP server answers")


def words(text):
    return re.findall(r"[a-z0-9']+", text.lower())


def word_errors(expected, heard):
    row = list(range(len(heard) + 1))
    for i, want in enumerate(expected, 1):
        previous, row[0] = row[0], i
        for j, got in enumerate(heard, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (want != got))
    return row[-1]


def check_speech(folder):
    """The Mac reads two sentences aloud, and the packaged speech worker writes them down."""
    model = folder / "model.bin"
    download(MODEL_URL, model, MODEL_SHA256)
    document = json.loads((ROOT / "tools/benchmark/prompts.json").read_text())
    prompts = [document["warmup"], document["prompts"][0]]
    worker = subprocess.Popen(
        [APP / "Contents/Helpers/draftr-whisper-worker", "--model", model, "--threads", "3", "--lang", "en"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    total = wrong = 0
    try:
        ready = worker.stdout.readline().decode().strip()
        if ready != "READY":
            raise SystemExit(f"The speech worker said {ready!r}")
        for prompt in prompts:
            spoken, sound = folder / "spoken.aiff", folder / "spoken.wav"
            run("say", "-o", spoken, "--", prompt["spoken_script"])
            run("afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", spoken, sound)
            with wave.open(str(sound), "rb") as file:
                count = file.getnframes()
                samples = struct.unpack(f"<{count}h", file.readframes(count))
            worker.stdin.write(struct.pack("<III", FRAME_MAGIC, 0, count))
            worker.stdin.write(struct.pack(f"<{count}f", *(sample / 32768 for sample in samples)))
            worker.stdin.flush()
            status, size = struct.unpack("<II", worker.stdout.read(8))
            heard = worker.stdout.read(size).decode()
            print(f"    {prompt['id']}: {heard}")
            if status:
                raise SystemExit("The speech worker reported an error")
            expected = words(prompt["raw_reference"])
            total += len(expected)
            wrong += word_errors(expected, words(heard))
    finally:
        worker.kill()
        worker.wait()
    if wrong / total > MAX_WORD_ERRORS:
        raise SystemExit(f"Speech got {wrong} of {total} words wrong")
    print(f"ok: speech got {wrong} of {total} words wrong")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dmg", type=Path)
    parser.add_argument("--shots", type=Path, required=True, help="Folder for screenshots")
    parser.add_argument("--version", help="Version the app should have. Without it, the one in Cargo.toml")
    parser.add_argument("--signer", help="SHA-1 of the certificate that must have signed the app")
    options = parser.parse_args()
    if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
        raise SystemExit("This replaces the installed app and its data, so it only runs on GitHub's Macs.")
    # The unit tests leave an empty data folder behind. The old version must start on a clean Mac.
    shutil.rmtree(DATA, ignore_errors=True)
    options.shots.mkdir(parents=True, exist_ok=True)
    version = options.version or re.search(r'^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.MULTILINE)[1]

    with tempfile.TemporaryDirectory(prefix="draftr-check-") as name:
        folder = Path(name)
        old = folder / "old.dmg"
        download(OLD_URL, old, OLD_SHA256)
        install(old)
        if app_version() != OLD_VERSION:
            raise SystemExit(f"Expected version {OLD_VERSION}, found {app_version()}")
        open_app(f"before-{OLD_VERSION}", 10, options.shots)
        cli("--allow-writes", "notes", "add", "--title", NOTE, "--body", "Written by the old version.")
        cli("--allow-writes", "dict", "add", "--wrong", "drafter", "--right", "Draftr")

        install(options.dmg)
        check_bundle(version)
        if options.signer is not None:
            check_signer(options.signer)
        open_app(f"after-{version}", 20, options.shots)
        if NOTE not in cli("notes", "list") or "Draftr" not in cli("dict", "list"):
            raise SystemExit("The old version's note or dictionary word is gone")
        print(f"ok: data from {OLD_VERSION} is still there")
        check_screens(options.shots)
        check_mcp(version)
        check_speech(folder)


if __name__ == "__main__":
    main()
