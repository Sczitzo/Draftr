from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_licenses as cl


def package(name, license_name):
    return {"name": name, "version": "1.0.0", "license": license_name}


class LicenseExpressionTests(unittest.TestCase):
    def test_a_choice_needs_one_allowed_licence_and_a_combination_needs_all(self):
        for good in ("MIT", "MIT OR GPL-3.0", "MIT/Apache-2.0", "Apache-2.0 AND ISC",
                     "(MIT OR GPL-2.0) AND BSD-3-Clause", "Apache-2.0 WITH LLVM-exception"):
            self.assertTrue(cl.allowed(good), good)
        for bad in ("GPL-3.0", "MIT AND GPL-3.0", "MPL-2.0", "MIT WITH LLVM-exception",
                    "MIT AND (GPL-2.0 OR LGPL-2.1)", "GPL-2.0 OR MIT AND MPL-2.0"):
            self.assertFalse(cl.allowed(bad), bad)

    def test_malformed_expressions_are_errors(self):
        for bad in ("", "MIT OR", "(MIT", "MIT)", "AND MIT", "MIT Apache-2.0"):
            with self.assertRaises(ValueError, msg=bad):
                cl.allowed(bad)


class PackageTests(unittest.TestCase):
    def test_missing_and_disallowed_licences_are_reported(self):
        rows, problems = cl.check_packages([
            package("fine", "MIT"), package("copyleft", "GPL-3.0"), package("blank", None),
        ])
        self.assertEqual([row[0] for row in rows], ["copyleft", "fine"])
        self.assertEqual(len(problems), 2)

    def test_an_exception_covers_only_its_own_package(self):
        license_name = "CDLA-Permissive-2.0"
        rows, problems = cl.check_packages([package("webpki-roots", license_name)])
        self.assertEqual(problems, [])
        self.assertTrue(rows[0][3])
        self.assertTrue(cl.check_packages([package("other", license_name)])[1])
        self.assertTrue(cl.check_packages([package("webpki-roots", "GPL-3.0")])[1])


class AssetTests(unittest.TestCase):
    def test_the_real_assets_pass(self):
        rows, problems = cl.check_assets(cl.APP)
        self.assertEqual(problems, [])
        self.assertTrue(all(count for _, count, _, _ in rows))

    def test_an_unknown_sound_or_missing_credit_is_reported(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "assets/fonts").mkdir(parents=True)
            (root / "assets/sounds").mkdir()
            (root / "assets/first-launch").mkdir()
            (root / "assets/first-launch/ja-hello.png").touch()
            (root / "assets/fonts/Sora-SemiBold.ttf").touch()
            (root / "assets/sounds/borrowed.wav").touch()
            (root / "src").mkdir()
            (root / "src/stray.MP3").touch()
            (root / "NOTICE.md").write_text(f"Sora, Noto Sans, {cl.VCSL}", encoding="utf-8")
            problems = cl.check_assets(root)[1]
        self.assertEqual(len(problems), 3)
        self.assertIn("borrowed.wav", problems[0])
        self.assertIn(cl.FANTASY, problems[1])
        self.assertIn("src/stray.MP3", problems[2])


class ReportTests(unittest.TestCase):
    def test_everything_packaged_is_open_source_and_optional_models_are_named(self):
        self.assertTrue(all(open_source for _, _, open_source in cl.BUNDLED))
        text = cl.report([], [], [])
        packaged, optional = text.split("## Optional speech downloads")
        self.assertNotIn("not an OSI-approved", packaged)
        self.assertIn("NVIDIA Open Model License (not an OSI-approved", optional)


if __name__ == "__main__":
    unittest.main()
