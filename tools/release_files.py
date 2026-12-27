"""Prepare the files of a Windows release.

On GitHub, after package.bat:  python tools/release_files.py pack
On the owner's PC, for the draft release that GitHub made:
                               py tools/release_files.py sign vX.Y.Z
Right before publishing it:    py tools/release_files.py check vX.Y.Z

`pack` puts both ZIPs and the release notes next to the two programs in dist. The small ZIP is the same
package without its speech model, which Draftr then offers to download at its first launch.
`sign` downloads GitHub's files, checks them, signs the update manifest with the key that stays on
the PC and adds only that manifest to the draft. `check` changes nothing. No command publishes.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parent.parent
REPO_URL = "https://github.com/Sczitzo/Draftr"
PROGRAMS = ("Draftr.exe", "draftr-cli.exe")
MANIFEST = "update-manifest.json"
GITHUB_BOT = "github-actions[bot]"
KEY_FILE = Path.home() / ".draftr-release-key.b64"


def version_of(root):
    text = (root / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^\[package\].*?^version = "([^"]+)"', text, re.S | re.M)
    if not match:
        raise SystemExit("No version in Cargo.toml")
    return match.group(1)


def zip_name(version):
    return f"Draftr-v{version}-windows-x64.zip"


def small_zip_name(version):
    return f"Draftr-v{version}-windows-x64-small.zip"


def zip_names(version):
    return zip_name(version), small_zip_name(version)


def sha256(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def package_files(folder, small=False):
    """Everything in the package. The small download leaves out the speech model and its licence."""
    return {path.relative_to(folder).as_posix(): path for path in sorted(folder.rglob("*"))
            if path.is_file() and not (small and path.relative_to(folder).parts[0] == "models")}


def make_zip(folder, target, small=False):
    """The files sit at the top of the ZIP. Fixed dates keep the same input giving the same ZIP."""
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, path in package_files(folder, small).items():
            entry = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.file_size = path.stat().st_size
            with open(path, "rb") as source, archive.open(entry, "w") as packed:
                shutil.copyfileobj(source, packed, 1 << 20)
    check_zip(target, folder, small)


def check_zip(target, folder, small=False):
    wanted = package_files(folder, small)
    with zipfile.ZipFile(target) as archive:
        if sorted(archive.namelist()) != sorted(wanted):
            raise SystemExit(f"{target.name} doesn't hold the same files as {folder}")
        for name, path in wanted.items():
            with archive.open(name) as packed:
                if hashlib.file_digest(packed, "sha256").hexdigest() != sha256(path):
                    raise SystemExit(f"{name} differs inside {target.name}")


def changes_for(version, changelog):
    match = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## \[|\Z)", changelog, re.S | re.M)
    if not match or not match.group(1).strip():
        raise SystemExit(f"CHANGELOG.md has no notes for {version}")
    # Links to files in the project don't work on a release page, so point them at main.
    return re.sub(r"\]\((?!https?://|#)([^)\s]+)\)", rf"]({REPO_URL}/blob/main/\1)", match.group(1).strip())


def release_notes(version, changelog, files, commit, run_url):
    rows = "\n".join(f"| `{path.name}` | {path.stat().st_size:,} bytes | `{sha256(path).upper()}` |" for path in files)
    return f"""{changes_for(version, changelog)}

### Download

- `{zip_name(version)}` has speech inside, so it works without internet from the start.
- `{small_zip_name(version)}` is the same Draftr without a speech model. It offers to download one when you first open it.

Extract all files of the ZIP before you open `Draftr.exe`. If you already use Draftr, choose **Check for updates** in Draftr instead.

GitHub built these files from commit [`{commit[:7]}`]({REPO_URL}/commit/{commit}) in [this run]({run_url}).

| File | Size | SHA-256 |
| --- | ---: | --- |
{rows}

`{MANIFEST}` holds the signature that Draftr checks before it installs an update.

### Code signing

Draftr's Windows files are not code-signed yet, so Windows may warn about an unrecognized app. See the [code signing policy]({REPO_URL}/blob/main/CODE_SIGNING.md) and the [privacy policy]({REPO_URL}/blob/main/PRIVACY.md).
"""


def pack(root, commit, run_url):
    dist = root / "dist"
    version = version_of(root)
    for name in PROGRAMS:
        if sha256(dist / name) != sha256(dist / "Draftr" / name):
            raise SystemExit(f"dist/{name} isn't the packaged {name}")
    full, small = (dist / name for name in zip_names(version))
    make_zip(dist / "Draftr", full)
    make_zip(dist / "Draftr", small, small=True)
    if len(package_files(dist / "Draftr")) == len(package_files(dist / "Draftr", small=True)):
        raise SystemExit("dist/Draftr has no speech model for the full download")
    files = [full, small, *(dist / name for name in PROGRAMS)]
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    notes = release_notes(version, changelog, files, commit, run_url)
    (dist / "release-notes.md").write_text(notes, encoding="utf-8", newline="\n")
    for path in files:
        print(f"{sha256(path)}  {path.name}  {path.stat().st_size:,} bytes")


def check_draft(release, version, with_manifest=False):
    """Refuse anything but an unpublished release whose files GitHub itself added."""
    if not release["draft"]:
        raise SystemExit(f"v{version} is already published")
    assets = {asset["name"]: asset for asset in release["assets"]}
    built = {*zip_names(version), *PROGRAMS}
    wanted = built | ({MANIFEST} if with_manifest else set())
    if set(assets) != wanted:
        raise SystemExit(f"The draft holds {sorted(assets)}, expected {sorted(wanted)}")
    for name, asset in assets.items():
        if asset["state"] != "uploaded" or not (asset.get("digest") or "").startswith("sha256:"):
            raise SystemExit(f"{name} isn't completely uploaded")
    for name in built:
        if assets[name]["uploader"]["login"] != GITHUB_BOT:
            raise SystemExit(f"{name} was not added by GitHub's own build. Don't sign it.")
    return {name: asset["digest"].removeprefix("sha256:") for name, asset in assets.items()}


def run(*command, capture=False):
    done = subprocess.run([str(part) for part in command], cwd=ROOT, check=True, text=True,
                          encoding="utf-8", stdout=subprocess.PIPE if capture else None)
    return done.stdout


def find_release(tag):
    pages = json.loads(run("gh", "api", "--paginate", "--slurp",
                           "repos/{owner}/{repo}/releases?per_page=100", capture=True))
    found = [release for page in pages for release in page if release["tag_name"] == tag]
    if len(found) != 1:
        raise SystemExit(f"Expected one release for {tag}, found {len(found)}")
    return found[0]


def tagged_commit(tag):
    """The commit that the tag names, which has to be the same here and on GitHub."""
    here = run("git", "rev-parse", f"{tag}^{{commit}}", capture=True).strip()
    if run("gh", "api", f"repos/{{owner}}/{{repo}}/commits/{tag}", "--jq", ".sha", capture=True).strip() != here:
        raise SystemExit(f"{tag} names another commit on GitHub than here. Don't sign or publish it.")
    return here


def signer(*command):
    run("cargo", "run", "--release", "--locked", "--bin", "draftr-sign", "--", *command)


def programs_in(folder):
    return ("--exe", folder / PROGRAMS[0], "--cli-exe", folder / PROGRAMS[1])


def sign(tag, key, pubkey=None):
    # The signing tool and the update's short description come from this copy of the project.
    if run("git", "rev-parse", "HEAD", capture=True).strip() != tagged_commit(tag):
        raise SystemExit(f"Check out {tag} first")
    if run("git", "status", "--porcelain", "--untracked-files=no", capture=True).strip():
        raise SystemExit("This copy of the project has changes that aren't in the tag")
    version = version_of(ROOT)
    if tag != f"v{version}":
        raise SystemExit(f"{tag} holds version {version}")
    digests = check_draft(find_release(tag), version)

    folder = ROOT / "dist" / f"release-{tag}"
    if folder.exists():
        raise SystemExit(f"{folder} is left from an earlier try. Delete it and run this again.")
    folder.mkdir(parents=True)
    run("gh", "release", "download", tag, "--dir", folder)
    for name, digest in digests.items():
        if sha256(folder / name) != digest:
            raise SystemExit(f"{name} doesn't match GitHub's checksum")
    with zipfile.ZipFile(folder / zip_name(version)) as archive:
        archive.extractall(folder / "Draftr")
    check_zip(folder / small_zip_name(version), folder / "Draftr", small=True)
    for name in PROGRAMS:
        if sha256(folder / "Draftr" / name) != digests[name]:
            raise SystemExit(f"{name} in the ZIP isn't the one on the release")

    keys = () if os.environ.get("DRAFTR_UPDATE_SIGNING_KEY") else ("--key", key)
    signer("sign", *keys, *programs_in(folder), "--out", folder / MANIFEST)
    run("gh", "release", "upload", tag, folder / MANIFEST)
    check(tag, pubkey)


def check(tag, pubkey=None):
    """Run this again right before publishing: the draft must still be exactly what was signed."""
    tagged_commit(tag)
    version = tag.removeprefix("v")
    folder = ROOT / "dist" / f"release-{tag}"
    digests = check_draft(find_release(tag), version, with_manifest=True)
    for name, digest in digests.items():
        if not (folder / name).is_file() or sha256(folder / name) != digest:
            raise SystemExit(f"{name} on the draft isn't the one in {folder}. Don't publish it.")
    signer("verify", "--manifest", folder / MANIFEST, *programs_in(folder), "--version", version,
           *(("--pubkey", pubkey) if pubkey else ()))
    print(f"{tag} is signed, complete and still a draft. Its files are in {folder}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("pack")
    signing, checking = commands.add_parser("sign"), commands.add_parser("check")
    signing.add_argument("--key", type=Path, default=KEY_FILE)
    for command in (signing, checking):
        command.add_argument("tag")
        command.add_argument("--pubkey", help="only for a test key")
    args = parser.parse_args()
    if args.command == "pack":
        env = os.environ
        pack(ROOT, env["GITHUB_SHA"], f"{REPO_URL}/actions/runs/{env['GITHUB_RUN_ID']}")
    elif args.command == "sign":
        sign(args.tag, args.key, args.pubkey)
    else:
        check(args.tag, args.pubkey)


if __name__ == "__main__":
    sys.exit(main())
