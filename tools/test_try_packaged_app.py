from pathlib import Path
import subprocess
import sys
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent / "macos"))
import try_packaged_app as app


def attach(busy_for):
    """Open a disk image that macOS calls busy for that many seconds. Returns how long it waited."""
    waited = []

    def hdiutil(command, **_):
        if sum(waited) < busy_for:
            raise subprocess.CalledProcessError(1, command)

    with mock.patch.object(app.subprocess, "run", hdiutil), mock.patch.object(app.time, "sleep", waited.append):
        try:
            app.attach("Draftr.dmg", "mount")
        except subprocess.CalledProcessError:
            return "gave up", sum(waited)
    return "opened", sum(waited)


class AttachTests(unittest.TestCase):
    def test_a_free_image_opens_at_once(self):
        self.assertEqual(attach(0), ("opened", 0))

    def test_an_image_that_is_busy_for_two_minutes_still_opens(self):
        # On 2026-12-31 it was busy for more than 18 seconds in two runs, and the check gave up.
        for busy_for in (1, 19, 60, 120):
            self.assertEqual(attach(busy_for)[0], "opened", busy_for)

    def test_an_image_that_never_opens_fails_within_five_minutes(self):
        said, waited = attach(float("inf"))
        self.assertEqual(said, "gave up")
        self.assertLessEqual(waited, 300)


if __name__ == "__main__":
    unittest.main()
