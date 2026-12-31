from pathlib import Path
import contextlib
import io
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent / "macos"))
import try_packaged_app as app


class InstallTests(unittest.TestCase):
    """GitHub's Macs sometimes call one disk image busy and never stop, however long the check waits."""

    def install(self, busy, broken_log=False):
        """Install from an image whose first `busy` openings fail. Returns the files opened and what else ran."""
        opened, others = [], []

        def fake(command, **_):
            command = [str(part) for part in command]
            if command[:2] == ["hdiutil", "attach"]:
                opened.append(command[2])
                self.assertEqual(Path(command[2]).read_bytes(), b"the image")
                self.assertTrue(Path(command[command.index("-mountpoint") + 1]).is_dir())
                if len(opened) <= busy:
                    raise subprocess.CalledProcessError(1, command)
                return
            others.append(command)
            if broken_log and command[0] != "ditto" and command[1] != "detach":
                raise subprocess.TimeoutExpired(command, 30)

        with tempfile.TemporaryDirectory() as name:
            self.dmg = Path(name) / "Draftr.dmg"
            self.dmg.write_bytes(b"the image")
            with mock.patch.object(app.subprocess, "run", fake), mock.patch.object(app.time, "sleep"), \
                    mock.patch.object(app, "APP", Path(name) / "Draftr.app"), contextlib.redirect_stderr(io.StringIO()):
                try:
                    app.install(self.dmg)
                    self.installed = True
                except subprocess.CalledProcessError:
                    self.installed = False
        return opened, others

    def test_every_try_opens_a_new_copy(self):
        opened, _ = self.install(busy=3)
        self.assertTrue(self.installed)
        self.assertEqual(len(set(opened)), 4)
        self.assertNotIn(str(self.dmg), opened)

    def test_the_log_says_who_holds_each_copy_that_failed(self):
        opened, others = self.install(busy=2)
        asked = [command[-1] for command in others if "lsof" in command]
        self.assertEqual(asked, opened[:2])

    def test_a_good_image_needs_one_try_and_no_log(self):
        opened, others = self.install(busy=0)
        self.assertEqual((self.installed, len(opened)), (True, 1))
        self.assertEqual([command[:2] for command in others if command[0] != "ditto"], [["hdiutil", "detach"]])

    def test_an_image_that_never_opens_still_fails(self):
        opened, others = self.install(busy=99)
        self.assertEqual((self.installed, len(opened)), (False, 4))
        self.assertFalse([command for command in others if command[0] == "ditto"])

    def test_a_log_that_hangs_does_not_stop_the_next_try(self):
        self.install(busy=1, broken_log=True)
        self.assertTrue(self.installed)


if __name__ == "__main__":
    unittest.main()
