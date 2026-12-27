import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_files as rf

CHANGELOG = """# Changelog

## [Unreleased]

- Not out yet.

## [9.8.7] - 2030-01-02

- A [privacy policy](PRIVACY.md) and a [site](https://example.com).

## [9.8.6] - 2030-01-01

- Older.
"""


def project(folder):
    root = Path(folder)
    package = root / "dist" / "Draftr"
    (package / "models").mkdir(parents=True)
    (root / "Cargo.toml").write_text('[package]\nname = "draftr"\nversion = "9.8.7"\n\n[dependencies]\n')
    (root / "CHANGELOG.md").write_text(CHANGELOG)
    (package / "models" / "speech.gguf").write_bytes(b"model" * 1000)
    for name in rf.PROGRAMS:
        (package / name).write_bytes(b"MZ" + name.encode())
        (root / "dist" / name).write_bytes(b"MZ" + name.encode())
    return root


def draft(*names):
    return {"draft": True, "assets": [
        {"name": name, "state": "uploaded", "digest": "sha256:" + "a" * 64,
         "uploader": {"login": rf.GITHUB_BOT}} for name in names]}


class PackTests(unittest.TestCase):
    def test_the_zip_and_the_notes_describe_the_same_files(self):
        with tempfile.TemporaryDirectory() as folder:
            root = project(folder)
            rf.pack(root, "abcdef1234567", "https://example.com/run")
            target = root / "dist" / "Draftr-v9.8.7-windows-x64.zip"
            with zipfile.ZipFile(target) as archive:
                self.assertEqual(sorted(archive.namelist()), ["Draftr.exe", "draftr-cli.exe", "models/speech.gguf"])
            notes = (root / "dist" / "release-notes.md").read_text()
            small = root / "dist" / "Draftr-v9.8.7-windows-x64-small.zip"
            with zipfile.ZipFile(small) as archive:
                self.assertEqual(sorted(archive.namelist()), ["Draftr.exe", "draftr-cli.exe"])
            for path in (target, small, *(root / "dist" / name for name in rf.PROGRAMS)):
                self.assertIn(rf.sha256(path).upper(), notes)
            self.assertIn("blob/main/PRIVACY.md", notes)
            self.assertIn("](https://example.com)", notes)
            self.assertNotIn("Not out yet", notes)
            self.assertNotIn("Older", notes)

            first = rf.sha256(target)
            rf.pack(root, "abcdef1234567", "https://example.com/run")
            self.assertEqual(rf.sha256(target), first)

    def test_a_different_standalone_program_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = project(folder)
            (root / "dist" / "Draftr.exe").write_bytes(b"MZ other")
            with self.assertRaises(SystemExit):
                rf.pack(root, "abcdef1", "")

    def test_a_full_download_without_a_model_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            root = project(folder)
            (root / "dist" / "Draftr" / "models" / "speech.gguf").unlink()
            with self.assertRaises(SystemExit):
                rf.pack(root, "abcdef1", "")

    def test_a_version_without_notes_is_refused(self):
        for version in ("9.8.8", "9.8"):
            with self.assertRaises(SystemExit):
                rf.changes_for(version, CHANGELOG)


class DraftTests(unittest.TestCase):
    files = ("Draftr-v9.8.7-windows-x64.zip", "Draftr-v9.8.7-windows-x64-small.zip", *rf.PROGRAMS)

    def test_the_files_from_github_are_accepted(self):
        self.assertEqual(set(rf.check_draft(draft(*self.files), "9.8.7")), set(self.files))

    def test_the_owner_may_add_only_the_manifest(self):
        release = draft(*self.files, rf.MANIFEST)
        release["assets"][-1]["uploader"]["login"] = "owner"
        rf.check_draft(release, "9.8.7", with_manifest=True)
        for index in range(4):
            changed = copy.deepcopy(release)
            changed["assets"][index]["uploader"]["login"] = "owner"
            with self.assertRaises(SystemExit):
                rf.check_draft(changed, "9.8.7", with_manifest=True)

    def test_anything_unexpected_is_refused(self):
        published = draft(*self.files)
        published["draft"] = False
        unfinished = draft(*self.files)
        unfinished["assets"][0]["state"] = "starter"
        no_digest = draft(*self.files)
        no_digest["assets"][0]["digest"] = None
        for release in (published, unfinished, no_digest, draft(*self.files[:3]), draft(*self.files[1:]),
                        draft(*self.files, "extra.exe"), draft(*self.files, rf.MANIFEST)):
            with self.assertRaises(SystemExit):
                rf.check_draft(release, "9.8.7")


class FakeTools:
    """Stands in for git, gh and the signing tool."""

    def __init__(self, root):
        self.commit = self.remote = self.head = "c" * 40
        self.dirty = ""
        self.uploads = []
        self.after_upload = lambda: None
        self.site = root / "site"
        self.site.mkdir()
        rf.pack(root, self.commit, "")
        for name in DraftTests.files:
            (self.site / name).write_bytes((root / "dist" / name).read_bytes())

    def release(self):
        release = draft(*sorted(path.name for path in self.site.iterdir()))
        release["tag_name"] = "v9.8.7"
        for asset in release["assets"]:
            asset["digest"] = "sha256:" + rf.sha256(self.site / asset["name"])
        return release

    def run(self, *command, capture=False):
        words = [str(word) for word in command]
        if words[:2] == ["git", "rev-parse"]:
            return self.head if words[2] == "HEAD" else self.commit
        if words[:2] == ["git", "status"]:
            return self.dirty
        if words[:2] == ["gh", "api"]:
            return self.remote if "/commits/" in words[2] else json.dumps([[], [self.release()]])
        if words[:3] == ["gh", "release", "download"]:
            for path in self.site.iterdir():
                (Path(words[5]) / path.name).write_bytes(path.read_bytes())
        elif words[:3] == ["gh", "release", "upload"]:
            self.uploads.append(Path(words[4]).name)
            (self.site / rf.MANIFEST).write_bytes(Path(words[4]).read_bytes())
            self.after_upload()
        elif words[0] == "cargo" and "sign" in words:
            Path(words[words.index("--out") + 1]).write_text("signed")
        elif not (words[0] == "cargo" and "verify" in words):
            raise AssertionError(words)


class SignTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = project(folder.name)
        self.tools = FakeTools(self.root)
        for name, value in (("ROOT", self.root), ("run", self.tools.run)):
            patcher = mock.patch.object(rf, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def refuse(self, action=lambda: rf.sign("v9.8.7", "key"), uploads=()):
        with self.assertRaises(SystemExit):
            action()
        self.assertEqual(self.tools.uploads, list(uploads))

    def test_only_the_manifest_is_added(self):
        rf.sign("v9.8.7", "key")
        self.assertEqual(self.tools.uploads, [rf.MANIFEST])
        rf.check("v9.8.7")

    def test_the_wrong_source_is_never_signed(self):
        self.tools.head = "d" * 40
        self.refuse()
        self.tools.head = self.tools.commit
        self.tools.remote = "d" * 40
        self.refuse()
        self.tools.remote = self.tools.commit
        self.tools.dirty = " M src/release_notes.rs"
        self.refuse()
        self.tools.dirty = ""
        self.refuse(lambda: rf.sign("v9.8.6", "key"))

    def test_a_program_that_differs_inside_the_zip_is_never_signed(self):
        (self.tools.site / "Draftr.exe").write_bytes(b"MZ other")
        self.refuse()

    def test_a_small_download_that_differs_is_never_signed(self):
        small = self.tools.site / rf.small_zip_name("9.8.7")
        for names in (("Draftr.exe",), ("Draftr.exe", "draftr-cli.exe", "extra.dll")):
            with zipfile.ZipFile(small, "w") as archive:
                for name in names:
                    archive.writestr(name, b"MZ" + name.encode())
            self.refuse()
            for path in (self.root / "dist" / "release-v9.8.7").rglob("*"):
                if path.is_file():
                    path.unlink()
            for path in sorted((self.root / "dist" / "release-v9.8.7").rglob("*"), reverse=True):
                path.rmdir()
            (self.root / "dist" / "release-v9.8.7").rmdir()

    def test_a_leftover_folder_is_not_reused(self):
        (self.root / "dist" / "release-v9.8.7").mkdir()
        self.refuse()

    def test_a_draft_that_changes_is_caught_before_publishing(self):
        self.tools.after_upload = lambda: (self.tools.site / "draftr-cli.exe").write_bytes(b"MZ other")
        self.refuse(uploads=[rf.MANIFEST])

    def test_check_refuses_a_draft_without_a_manifest_or_with_a_moved_tag(self):
        self.refuse(lambda: rf.check("v9.8.7"))
        rf.sign("v9.8.7", "key")
        self.tools.remote = "d" * 40
        self.refuse(lambda: rf.check("v9.8.7"), uploads=[rf.MANIFEST])


if __name__ == "__main__":
    unittest.main()
