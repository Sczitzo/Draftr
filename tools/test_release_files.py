import copy
from pathlib import Path
import sys
import tempfile
import unittest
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
            for path in (target, *(root / "dist" / name for name in rf.PROGRAMS)):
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

    def test_a_version_without_notes_is_refused(self):
        for version in ("9.8.8", "9.8"):
            with self.assertRaises(SystemExit):
                rf.changes_for(version, CHANGELOG)


class DraftTests(unittest.TestCase):
    files = ("Draftr-v9.8.7-windows-x64.zip", *rf.PROGRAMS)

    def test_the_files_from_github_are_accepted(self):
        self.assertEqual(set(rf.check_draft(draft(*self.files), "9.8.7")), set(self.files))

    def test_the_owner_may_add_only_the_manifest(self):
        release = draft(*self.files, rf.MANIFEST)
        release["assets"][-1]["uploader"]["login"] = "owner"
        rf.check_draft(release, "9.8.7", with_manifest=True)
        for index in range(3):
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
        for release in (published, unfinished, no_digest, draft(*self.files[:2]),
                        draft(*self.files, "extra.exe"), draft(*self.files, rf.MANIFEST)):
            with self.assertRaises(SystemExit):
                rf.check_draft(release, "9.8.7")


if __name__ == "__main__":
    unittest.main()
