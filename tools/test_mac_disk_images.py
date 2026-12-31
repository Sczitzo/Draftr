"""Tests how the Mac scripts make and open disk images, with a stand-in for hdiutil, so it runs anywhere."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent

# Fails as often as FAILURES says, like the real one does. "create" also notes which file it made, and
# "attach" refuses that very file, because a hung helper of "create" would still have it open.
HDIUTIL = """#!/usr/bin/env bash
echo "$1" >> "$FAKE/calls"
if [[ $(wc -l < "$FAKE/calls") -le "$FAILURES" ]]; then
    echo "hdiutil: $1 failed - Resource temporarily unavailable" >&2; exit 1
fi
if [[ "$1" == create ]]; then
    echo "image $$" > "${@: -1}"; ls -i "${@: -1}" | awk '{ print $1 }' > "$FAKE/held"
elif [[ -f "$FAKE/held" && "$(ls -i "$2" | awk '{ print $1 }')" == "$(< "$FAKE/held")" ]]; then
    echo "hdiutil: attach failed - Resource temporarily unavailable" >&2; exit 1
fi
"""
PYTHON = """
import subprocess, sys, types
sys.path.insert(0, sys.argv[1])
import try_packaged_app as app
app.time = types.SimpleNamespace(sleep=lambda seconds: subprocess.run(["sleep", str(seconds)], check=True))
app.attach("some.dmg", "mount")
"""
SLEEP = '#!/usr/bin/env bash\necho "$1" >> "$FAKE/slept"\n'
DITTO = '#!/usr/bin/env bash\ncp -R "$1" "$2"\n'


class DiskImages(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        (self.folder / "tmp").mkdir()
        (self.folder / "Draftr.app").mkdir()
        self.programs = {"hdiutil": HDIUTIL, "sleep": SLEEP, "ditto": DITTO}

    def env(self, failures):
        for name, text in self.programs.items():
            (self.folder / "bin").mkdir(exist_ok=True)
            (self.folder / "bin" / name).write_text(text)
            (self.folder / "bin" / name).chmod(0o755)
        for name in ("calls", "slept", "held"):
            (self.folder / name).unlink(missing_ok=True)
        return {**os.environ, "PATH": f"{self.folder}/bin:{os.environ['PATH']}", "FAKE": str(self.folder),
                "FAILURES": str(failures), "TMPDIR": str(self.folder / "tmp")}

    def lines(self, name):
        path = self.folder / name
        return path.read_text().split() if path.is_file() else []

    def result(self, command, failures):
        done = subprocess.run(command, env=self.env(failures), cwd=self.folder, capture_output=True, text=True)
        return done.returncode == 0, done.stderr, [int(pause) for pause in self.lines("slept")]

    def shell(self, script, failures=0, start="set -euo pipefail; "):
        return self.result(["bash", "-c", f'{start}source "{ROOT}/scripts/mac-lib.sh"; {script}'], failures)

    def both(self, failures):
        """retry() in scripts/mac-lib.sh and attach() in tools/macos/try_packaged_app.py do and say the same."""
        shell = self.shell("retry hdiutil attach some.dmg", failures)
        done, said, slept = self.result([sys.executable, "-c", PYTHON, str(ROOT / "tools/macos")], failures)
        said, stopped, why = said.partition("Traceback")
        self.assertEqual((done, said, slept), shell)
        self.assertEqual("CalledProcessError" in why, not done)
        return shell

    def test_an_image_that_opens_at_once_waits_for_nothing(self):
        self.assertEqual(self.both(0), (True, "", []))

    def test_an_image_that_opens_on_the_last_try_passes_and_says_how_long_it_waited(self):
        opened, said, slept = self.both(3)
        self.assertTrue(opened)
        self.assertEqual(slept, [3, 6, 9])
        self.assertEqual([line for line in said.splitlines() if "try " in line], [
            "hdiutil attach: try 1 of 4 failed, trying again in 3 seconds (3 in all)",
            "hdiutil attach: try 2 of 4 failed, trying again in 6 seconds (9 in all)",
            "hdiutil attach: try 3 of 4 failed, trying again in 9 seconds (18 in all)"])

    def test_an_image_that_never_opens_stops_with_the_real_error(self):
        opened, said, slept = self.both(1000)
        self.assertFalse(opened)
        self.assertEqual(sum(slept), 18)
        self.assertEqual(self.lines("calls"), ["attach"] * 4)
        self.assertEqual(said.count("hdiutil: attach failed - Resource temporarily unavailable"), 4)
        self.assertTrue(said.endswith("hdiutil attach: gave up after 4 tries and 18 seconds of waiting\n"), said)

    def test_a_new_image_opens_even_if_the_file_from_hdiutil_stays_in_use(self):
        done, said, slept = self.shell("make_dmg Draftr.app out.dmg; retry hdiutil attach out.dmg")
        self.assertTrue(done, said)
        self.assertEqual((said, slept), ("", []))
        self.assertEqual(self.lines("calls"), ["create", "attach"])
        self.assertEqual(list((self.folder / "tmp").iterdir()), [], "a working file is left behind")

    def test_a_new_image_replaces_an_old_one_that_is_still_in_use(self):
        out = self.folder / "out.dmg"
        out.write_text("old")
        with out.open() as old:
            self.assertTrue(self.shell("make_dmg Draftr.app out.dmg")[0])
            self.assertNotEqual(os.fstat(old.fileno()).st_ino, out.stat().st_ino)
        self.assertTrue(out.read_text().startswith("image "))

    def test_a_failure_stops_with_the_real_error_and_leaves_no_image(self):
        half_a_copy = '#!/usr/bin/env bash\necho half > "${@: -1}"; echo "No space left" >&2; exit 1\n'
        for broken, error in {"hdiutil": "hdiutil create: gave up after 4 tries", "ditto": "No space left",
                              "cp": "No space left"}.items():
            # The scripts stop at the first error, and tools/macos/try_signing.py doesn't.
            for start in ("set -euo pipefail; ", ""):
                with self.subTest(broken=broken, start=start), mock.patch.dict(self.programs):
                    if broken != "hdiutil":
                        self.programs[broken] = half_a_copy
                    (self.folder / "out.dmg").write_text("old")
                    done, said, _ = self.shell("make_dmg Draftr.app out.dmg", 1000 if broken == "hdiutil" else 0, start)
                    self.assertFalse(done)
                    self.assertIn(error, said)
                    self.assertFalse((self.folder / "out.dmg").exists())
                    self.assertEqual(list((self.folder / "tmp").iterdir()), [], "a working file is left behind")


if __name__ == "__main__":
    unittest.main()
