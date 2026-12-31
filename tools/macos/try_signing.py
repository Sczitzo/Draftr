"""Check that signing with one key makes two different builds the same app to macOS, and nothing else does.

Usage: python3 tools/macos/try_signing.py dist/Draftr-macos-arm64.dmg
Only for GitHub's throwaway Macs. It makes its own keys and leaves none behind.
"""

import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

import try_packaged_app as app

SCRIPTS = app.ROOT / "scripts"


def make_key(folder):
    said = app.output("bash", SCRIPTS / "make-mac-signing-key.sh", folder)
    return {name: (folder / f"{name}.txt").read_text() for name in ("MAC_SIGN_CERTIFICATE", "MAC_SIGN_PASSWORD")}, said.split()[-1]


def sign(key, dmg, out, *expected):
    clean = {name: value for name, value in os.environ.items() if not name.startswith("MAC_SIGN_")}
    clean.pop("GITHUB_OUTPUT", None)
    with tempfile.TemporaryDirectory(prefix="draftr-own-") as own:
        done = subprocess.run(["bash", str(SCRIPTS / "sign-mac.sh"), str(dmg), str(out), *expected],
                              env={**clean, **key, "TMPDIR": own}, capture_output=True, text=True, timeout=300)
        left = os.listdir(own)
    if left:
        raise SystemExit(f"Signing left {left} behind")
    return done


def signed(key, dmg, out, *expected):
    done = sign(key, dmg, out, *expected)
    if done.returncode:
        raise SystemExit(f"Signing failed:\n{done.stdout}\n{done.stderr}")
    print(done.stderr, end="", file=sys.stderr)  # Says so if it had to try again.
    return done.stdout


def refused(because, key, dmg, out, *expected):
    done = sign(key, dmg, out, *expected)
    if done.returncode == 0 or out.exists() or because not in done.stderr:
        raise SystemExit(f"Signing should stop with {because!r}, but said:\n{done.stdout}\n{done.stderr}")


def changed(dmg, folder):
    """Another build of the same app: one more file inside, so macOS sees another program."""
    app.install(dmg)
    (app.APP / "Contents/Resources/another-build.txt").write_text("Another build")
    app.run("codesign", "--force", "--sign", "-", app.APP)
    out = folder / "changed.dmg"
    app.run("bash", "-c", f'source "{SCRIPTS}/mac-lib.sh" && make_dmg "{app.APP}" "{out}"')
    return out


def installed(dmg):
    app.install(dmg)
    shown = subprocess.run(["codesign", "-dvvv", "-r-", str(app.APP)], check=True, capture_output=True, text=True)
    text = shown.stdout + shown.stderr
    return re.search(r"^CDHash=(\w+)", text, re.M)[1], re.search(r"designated => (.+)", text)[1]


def fits(rule):
    return subprocess.run(["codesign", "--verify", "--strict", f"-R={rule}", str(app.APP)], capture_output=True).returncode == 0


def main():
    if os.environ.get("GITHUB_ACTIONS") != "true" or sys.platform != "darwin":
        raise SystemExit("This replaces the installed app, so it only runs on GitHub's Macs.")
    dmg = Path(sys.argv[1]).resolve()
    keychains = app.output("security", "list-keychains", "-d", "user")
    with tempfile.TemporaryDirectory(prefix="draftr-signing-") as name:
        folder = Path(name)
        key, number = make_key(folder / "key")
        same_name, other = make_key(folder / "same-name")
        first, second, copycat, out = (folder / f"{name}.dmg" for name in ("first", "second", "copycat", "out"))
        another = changed(dmg, folder)

        said = signed(key, dmg, first)
        if number not in said:
            raise SystemExit(f"The key says it is {number}, but signing says {said}")
        signed(key, another, second, number.lower())
        signed(same_name, dmg, copycat)

        old_hash, rule = installed(first)
        app.check_signer(number)
        unreadable = [path for path in app.APP.rglob("*") if path.stat().st_mode & 0o044 != 0o044]
        if unreadable:
            raise SystemExit(f"Other people on the same Mac can't read {unreadable}")
        new_hash, new_rule = installed(second)
        if new_hash == old_hash or new_rule != rule or not fits(rule):
            raise SystemExit(f"Two builds with one key should be one app: {old_hash} {rule}, then {new_hash} {new_rule}")
        print("ok: two different builds with one key follow the same rule, so they are one app to macOS")
        for what, wrong in (("a key with the same name", copycat), ("no key", dmg)):
            installed(wrong)
            if fits(rule):
                raise SystemExit(f"A build with {what} passes as Draftr")
        print("ok: another key with the same name, or none, is another app")

        refused("is missing", {}, dmg, out)
        refused("is missing", {**key, "MAC_SIGN_PASSWORD": ""}, dmg, out)
        refused("doesn't open", {**key, "MAC_SIGN_PASSWORD": "wrong"}, dmg, out)
        refused("a key file", {**key, "MAC_SIGN_CERTIFICATE": "%"}, dmg, out)
        refused("another key", same_name, dmg, out, number)
        for nothing in ("", " ", "\r\n", number[:-1]):
            refused("should be a SHA-1", key, dmg, out, nothing)
        print("ok: signing stops without the key, with a wrong password, with another key and without a proper number")
        if app.output("security", "list-keychains", "-d", "user") != keychains or \
                b"Draftr" in subprocess.run(["security", "find-identity"], capture_output=True).stdout:
            raise SystemExit("Signing left a key behind in the keychains")
        print("ok: no key and no working file is left behind")


if __name__ == "__main__":
    main()
