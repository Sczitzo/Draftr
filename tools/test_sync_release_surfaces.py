"""Unit tests for tools/sync_release_surfaces.py."""

import hashlib
import pathlib
import struct
import sys
import tempfile
import unittest

TOOLS_DIR = pathlib.Path(__file__).resolve().parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import sync_release_surfaces as srs  # noqa: E402


def make_png(width: int = 16, height: int = 12) -> bytes:
    return (
        b"\x89PNG\r\n\x1a\n"
        + struct.pack(">I", 13)
        + b"IHDR"
        + struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
        + b"\x00\x00\x00\x00"
    )


def make_webp(width: int = 16, height: int = 12) -> bytes:
    payload = struct.pack("<I", 0) + (width - 1).to_bytes(3, "little") + (height - 1).to_bytes(3, "little")
    chunk = b"VP8X" + struct.pack("<I", len(payload)) + payload
    return b"RIFF" + struct.pack("<I", 4 + len(chunk)) + b"WEBP" + chunk


def make_gif(width: int = 32, height: int = 24) -> bytes:
    return b"GIF89a" + struct.pack("<HH", width, height) + b"\x00\x00\x00;"


def build_valid_fixture(root: pathlib.Path, version: str = "1.22.0") -> tuple[pathlib.Path, pathlib.Path, pathlib.Path]:
    main_root = root / "main"
    pages_root = root / "pages"
    dist_root = root / "dist"
    (main_root / "src").mkdir(parents=True)
    (main_root / "docs" / "images" / "readme").mkdir(parents=True)
    (main_root / "assets").mkdir(parents=True)
    (main_root / ".ai-context").mkdir(parents=True)
    (main_root / ".github" / "ISSUE_TEMPLATE").mkdir(parents=True)
    (pages_root / "images").mkdir(parents=True)
    (pages_root / "guides").mkdir(parents=True)
    (pages_root / "assets").mkdir(parents=True)
    (dist_root / "Draftr").mkdir(parents=True)

    win_zip_bytes = b"PK\x05\x06" + b"\x00" * 18
    win_zip_sha = hashlib.sha256(win_zip_bytes).hexdigest()
    mac_dmg_sha = "b" * 64

    (main_root / "Cargo.toml").write_text(
        f'[package]\nname = "draftr"\nversion = "{version}"\n',
        encoding="utf-8",
    )
    (main_root / "src" / "theme.rs").write_text(
        "impl ThemeId {\n    pub const ALL: [ThemeId; 24] = [\n"
        + "".join(f"        ThemeId::T{i},\n" for i in range(24))
        + "    ];\n}\n",
        encoding="utf-8",
    )
    (main_root / "src" / "release_notes.rs").write_text(
        f'pub const RELEASES: &[ReleaseEntry] = &[\n'
        f'    ReleaseEntry {{\n'
        f'        version: "{version}",\n'
        f'        date: "December 2026",\n'
        f'        summary: "Natural \\"Actually\\" corrections and lighter updates.",\n'
        f'        highlights: &[\n'
        f'            ReleaseHighlight {{\n'
        f'                title: "Natural corrections",\n'
        f'                detail: "Resolves \\"that\'s Sarah\\" spoken corrections.",\n'
        f'            }},\n'
        f'        ],\n'
        f'    }},\n'
        f'    ReleaseEntry {{\n'
        f'        version: "1.21.0",\n'
        f'        date: "December 2026",\n'
        f'        summary: "Earlier release.",\n'
        f'        highlights: &[],\n'
        f'    }},\n'
        f'];\n',
        encoding="utf-8",
    )

    for img in ("dictation.png", "lantern.png"):
        (main_root / "docs" / "images" / "readme" / img).write_bytes(make_png(2565, 1710))
    (main_root / "assets" / "donate-taco.svg").write_text("<svg/>", encoding="utf-8")

    (main_root / "README.md").write_text(
        f"# Draftr\n\n"
        f"**Current release** [v{version}](https://github.com/Sczitzo/Draftr/releases/tag/v{version})"
        f" · **729 MB** download · **818 MB** extracted · [Draftr-v{version}-macos-arm64.dmg](https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-macos-arm64.dmg)\n\n"
        f"## 1-Step Verify & Run (`v{version}`)\n\n"
        f"```powershell\n"
        f'$zip = "$env:TEMP\\Draftr-v{version}-windows-x64.zip"; $dir = "$env:LOCALAPPDATA\\Programs"\n'
        f'curl.exe -fLo "$zip" "https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-windows-x64.zip"\n'
        f'if ((Get-FileHash "$zip" -Algorithm SHA256).Hash -ne "{win_zip_sha.upper()}") {{ throw "SHA-256 mismatch" }}\n'
        f"```\n\n"
        f"```zsh\n"
        f'dmg="${{TMPDIR%/}}/Draftr-v{version}-macos-arm64.dmg"\n'
        f'curl -fLo "$dmg" "https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-macos-arm64.dmg" && \\\n'
        f'echo "{mac_dmg_sha}  $dmg" | shasum -a 256 -c - && \\\n'
        f'open "$dmg"\n'
        f"```\n\n"
        f"| Inside the v{version} Windows ZIP | Extracted size |\n"
        f"| English speech model | 731.4 MB |\n"
        f"| Desktop app (`Draftr.exe`) | 26.5 MB |\n"
        f"| Command-line app (`draftr-cli.exe`) | 3.7 MB |\n"
        f"| **Total for all 25 files** | **818.3 MB** |\n\n"
        f"Earlier Windows verification for v1.18.0 only. The v1.15.0 warning is unchanged.\n"
        f"Draftr v1.20.1 on Windows 11, December 11, 2026.\n"
        f"Draftr v1.4.3, local CPU.\n"
        f"├── docs/images/readme/ # Refreshed v{version} screenshots and animated GIFs\n"
        f"The feature tour includes screenshots from Draftr `v{version}` in the **Classic blueprint** theme.\n"
        f"![Dictation](docs/images/readme/dictation.png)\n"
        f'<img src="docs/images/readme/lantern.png" alt="Draftr v{version} recording Lantern" width="252" />\n'
        f"Choose from **24 WCAG AA-verified themes**.\n"
        f"[![Buy Me a Taco](assets/donate-taco.svg)](https://www.paypal.com/donate/?hosted_button_id=7UZT2UBJ6E9XG)\n",
        encoding="utf-8",
    )
    (main_root / "CHANGELOG.md").write_text(
        f"# Changelog\n\n## [{version}] - 2026-12-13\n\n"
        f"[Windows download](https://github.com/Sczitzo/Draftr/releases/tag/v{version}) · 729 MB ZIP · 818 MB extracted\n",
        encoding="utf-8",
    )
    (main_root / "SECURITY.md").write_text(
        f"# Security Policy\n\nThe current Windows release is [v{version}](https://github.com/Sczitzo/Draftr/releases/tag/v{version}).\n"
        f"| `{version}` | Current Windows release |\n",
        encoding="utf-8",
    )
    llms_text = (
        f"# Draftr\n\n"
        f"> Draftr v{version} is a free Windows app.\n"
        f"- [Draftr v{version}](https://github.com/Sczitzo/Draftr/releases/tag/v{version}) — "
        f"Download Draftr-v{version}-windows-x64.zip (729 MB). Extract all 25 files (818 MB).\n"
        f"- macOS Apple Silicon: Download Draftr-v{version}-macos-arm64.dmg (14.7 MB).\n"
        f"- Includes the 731.4 MB speech model, 26.5 MB desktop app, and 3.7 MB command-line tool.\n"
        f"- Draftr v1.20.1 measurements, December 11, 2026.\n"
        f"- 24 WCAG AA-verified themes.\n"
    )
    (main_root / "llms.txt").write_text(llms_text, encoding="utf-8")
    (main_root / "AGENTS.md").write_text(
        "# AGENTS\nVerify new controls across all 24 themes.\n",
        encoding="utf-8",
    )
    (main_root / ".ai-context" / "REDDIT-FEEDBACK.md").write_text(
        "## Watched posts\n\n"
        "- [r/SideProject](https://www.reddit.com/r/SideProject/comments/1yi0km2/i_built_draftr/) · `1yi0km2`\n",
        encoding="utf-8",
    )
    (main_root / ".github" / "ISSUE_TEMPLATE" / "bug_report.yml").write_text(
        f"name: Bug Report\n"
        f"body:\n"
        f"  - type: input\n"
        f"    id: version\n"
        f"    attributes:\n"
        f'      description: "Enter the version shown in App Preferences → System & Connections."\n'
        f"      placeholder: v{version}\n"
        f"  - type: textarea\n"
        f"    id: environment\n"
        f"    attributes:\n"
        f'      description: "Windows 10/11 or macOS 14.2+ Apple Silicon"\n',
        encoding="utf-8",
    )
    (main_root / ".github" / "ISSUE_TEMPLATE" / "feature_request.yml").write_text(
        f"name: Feature Request\n"
        f"body:\n"
        f"  - type: input\n"
        f"    id: version\n"
        f"    attributes:\n"
        f"      placeholder: v{version}\n",
        encoding="utf-8",
    )
    (main_root / ".github" / "ISSUE_TEMPLATE" / "config.yml").write_text(
        "blank_issues_enabled: false\n"
        "contact_links:\n"
        "  - name: Security\n"
        "    url: https://github.com/Sczitzo/draftr/security/advisories/new\n"
        "    about: Private security report\n",
        encoding="utf-8",
    )

    # Pages fixture
    (pages_root / "og-card.png").write_bytes(make_png(1280, 640))
    (pages_root / "images" / "dictation.png").write_bytes(make_png(1280, 854))
    (pages_root / "images" / "dictation.webp").write_bytes(make_webp())
    (pages_root / "images" / "lantern.png").write_bytes(make_png(711, 396))
    (pages_root / "images" / "prompt-lab.png").write_bytes(make_png(1280, 854))
    (pages_root / "assets" / "donate-taco.svg").write_text("<svg/>", encoding="utf-8")
    (pages_root / "llms.txt").write_text(llms_text, encoding="utf-8")
    (pages_root / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset><url><loc>https://sczitzo.github.io/Draftr/</loc><lastmod>2026-12-13</lastmod></url></urlset>\n',
        encoding="utf-8",
    )
    (pages_root / "faq.html").write_text(
        f'<!DOCTYPE html><html><head><script type="application/ld+json">'
        f'{{"softwareVersion": "{version}", "fileSize": "729 MB", '
        f'"downloadUrl": "https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-windows-x64.zip"}}'
        f'</script></head><body>\n'
        f'<a href="https://github.com/Sczitzo/Draftr/releases/tag/v{version}">Release v{version}</a>\n'
        f'<a href="https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-macos-arm64.dmg">macOS DMG</a>\n'
        f'<p>729 MB ZIP · 818 MB extracted · 25 files · 731.4 MB · 26.5 MB · 3.7 MB</p>\n'
        f'<p>24 WCAG AA-verified themes.</p>\n'
        f'</body></html>\n',
        encoding="utf-8",
    )
    (pages_root / "about.html").write_text(
        f'<!DOCTYPE html><html><body>\n'
        f'<p>Verified as of Draftr v{version}.</p>\n'
        f'<a href="https://github.com/Sczitzo/Draftr/releases/tag/v{version}">Release v{version}</a>\n'
        f'</body></html>\n',
        encoding="utf-8",
    )
    (pages_root / "index.html").write_text(
        f'<!DOCTYPE html><html><head><script type="application/ld+json">'
        f'{{"softwareVersion": "{version}", "fileSize": "729 MB", '
        f'"downloadUrl": "https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-windows-x64.zip"}}'
        f'</script></head><body>\n'
        f'<a href="https://github.com/Sczitzo/Draftr/releases/tag/v{version}">v{version}</a>\n'
        f'<a href="https://github.com/Sczitzo/Draftr/releases/download/v{version}/Draftr-v{version}-macos-arm64.dmg">macOS DMG</a>\n'
        f'<p>729 MB download · 818 MB extracted · all 25 files · 731.4 MB · 26.5 MB · 3.7 MB</p>\n'
        f'<p>The review did not cover v{version}.</p>\n'
        f'<p>Switch across 24 WCAG AA-verified themes.</p>\n'
        f'<picture><source srcset="images/dictation.webp 1x, images/dictation.png 2x" type="image/webp">'
        f'<img src="images/dictation.png?v=1" alt="Draftr v{version} Home screen in Atelier Obsidian"></picture>\n'
        f'<img src="images/lantern.png" alt="Draftr v{version} recording Lantern in Atelier Obsidian">\n'
        f'<img src="images/prompt-lab.png" alt="Draftr v{version} Prompt Lab in Atelier Obsidian">\n'
        f'<h2>Draftr v1.20.1 benchmarks</h2>\n'
        f'<a href="benchmark-v1.16.0.md">Archived v1.16.0 report</a>\n'
        f'<a href="https://www.paypal.com/donate/?hosted_button_id=7UZT2UBJ6E9XG">'
        f'<img src="assets/donate-taco.svg" alt="Buy Me a Taco"></a>\n'
        f'</body></html>\n',
        encoding="utf-8",
    )
    for guide in ("transcribe-meeting-without-bot.html", "transcribe-mp3-offline.html"):
        (pages_root / "guides" / guide).write_text(
            f'<html><body><p><a href="https://github.com/Sczitzo/Draftr/releases/tag/v{version}">'
            f'Draftr v{version} for Windows</a> · 729 MB download · 818 MB extracted.</p>'
            f'<img src="../images/dictation.png" alt="Dictation"></body></html>\n',
            encoding="utf-8",
        )

    for i in range(25):
        (dist_root / "Draftr" / f"file_{i:02d}.bin").write_bytes(b"x")
    (dist_root / f"Draftr-v{version}-windows-x64.zip").write_bytes(win_zip_bytes)

    return main_root, pages_root, dist_root


class SyncReleaseSurfacesTests(unittest.TestCase):
    def test_png_and_webp_validators(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp)
            png = p / "ok.png"
            png.write_bytes(make_png(2565, 1710))
            self.assertEqual(srs.read_png_dimensions(png), (2565, 1710))

            bad_png = p / "bad.png"
            bad_png.write_bytes(b"not a png")
            with self.assertRaises(ValueError):
                srs.read_png_dimensions(bad_png)

            zero_png = p / "zero.png"
            zero_png.write_bytes(make_png(0, 100))
            with self.assertRaises(ValueError):
                srs.read_png_dimensions(zero_png)

            webp = p / "ok.webp"
            webp.write_bytes(make_webp())
            srs.validate_webp(webp)

            bad_webp = p / "bad.webp"
            bad_webp.write_bytes(b"RIFF\x00\x00\x00\x00AVI ")
            with self.assertRaises(ValueError):
                srs.validate_webp(bad_webp)

            mismatch_webp = p / "mismatch.webp"
            mismatch_webp.write_bytes(b"RIFF" + struct.pack("<I", 999) + b"WEBP" + b"VP8X" + struct.pack("<I", 10) + b"\x00" * 10)
            with self.assertRaises(ValueError):
                srs.validate_webp(mismatch_webp)

            empty_chunk_webp = p / "empty_chunk.webp"
            empty_chunk_webp.write_bytes(b"RIFF" + struct.pack("<I", 12) + b"WEBP" + b"VP8 " + b"\x00\x00\x00\x00")
            with self.assertRaises(ValueError):
                srs.validate_webp(empty_chunk_webp)

    def test_gif_validator_and_surface_media_check(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = pathlib.Path(tmp)
            ok_gif = p / "ok.gif"
            ok_gif.write_bytes(make_gif(32, 24))
            self.assertEqual(srs.read_gif_dimensions(ok_gif), (32, 24))

            bad_gif = p / "bad.gif"
            bad_gif.write_bytes(b"NOTGIF123456")
            with self.assertRaises(ValueError):
                srs.read_gif_dimensions(bad_gif)

            zero_gif = p / "zero.gif"
            zero_gif.write_bytes(make_gif(0, 24))
            with self.assertRaises(ValueError):
                srs.read_gif_dimensions(zero_gif)

            main_root, pages_root, _ = build_valid_fixture(p / "fixture")
            (main_root / "docs" / "images" / "readme" / "proof.gif").write_bytes(b"CORRUPT_GIF_DATA")
            (pages_root / "images" / "proof.gif").write_bytes(b"CORRUPT_GIF_DATA")
            readme = main_root / "README.md"
            readme.write_text(
                readme.read_text(encoding="utf-8") + "\n![Proof](docs/images/readme/proof.gif)\n",
                encoding="utf-8",
            )
            index = pages_root / "index.html"
            index.write_text(
                index.read_text(encoding="utf-8").replace("</body>", '<img src="images/proof.gif" alt="Proof"></body>'),
                encoding="utf-8",
            )
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("README.md" in e and "proof.gif" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "proof.gif" in e for e in errors), errors)

            (main_root / "docs" / "images" / "readme" / "proof.gif").write_bytes(make_gif(960, 540))
            (pages_root / "images" / "proof.gif").write_bytes(make_gif(960, 540))
            self.assertEqual(srs.verify_surfaces(main_root, pages_root=pages_root), [])

    def test_verify_passes_on_valid_fixture_and_allows_historical_labels(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            metrics = srs.DistMetrics(
                zip_mb=729,
                extracted_mb=818,
                extracted_mb_1dp="818.3",
                file_count=25,
                model_mb_1dp="731.4",
                exe_mb_1dp="26.5",
                cli_mb_1dp="3.7",
            )
            errors = srs.verify_surfaces(main_root, pages_root=pages_root, dist_metrics=metrics)
            self.assertEqual(errors, [])

    def test_verify_catches_stale_version_in_docs_guides_and_defender_caveat(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            readme = main_root / "README.md"
            readme.write_text(readme.read_text(encoding="utf-8").replace("v1.22.0", "v1.21.0"), encoding="utf-8")
            guide = pages_root / "guides" / "transcribe-mp3-offline.html"
            guide.write_text(guide.read_text(encoding="utf-8").replace("v1.22.0", "v1.21.0"), encoding="utf-8")
            index = pages_root / "index.html"
            index.write_text(
                index.read_text(encoding="utf-8").replace("The review did not cover v1.22.0.", "The review did not cover v1.21.0."),
                encoding="utf-8",
            )
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("README.md" in e and "1.22.0" in e for e in errors), errors)
            self.assertTrue(any("transcribe-mp3-offline.html" in e and "1.22.0" in e for e in errors), errors)
            self.assertTrue(any("Defender review caveat" in e for e in errors), errors)

    def test_verify_catches_stale_screenshot_alt_and_lantern_labels(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            readme = main_root / "README.md"
            readme.write_text(
                readme.read_text(encoding="utf-8")
                .replace("screenshots from Draftr `v1.22.0`", "screenshots from Draftr `v1.12.0`")
                .replace('alt="Draftr v1.22.0 recording Lantern"', 'alt="Draftr v1.20.1 recording Lantern"'),
                encoding="utf-8",
            )
            index = pages_root / "index.html"
            index.write_text(
                index.read_text(encoding="utf-8")
                .replace("Draftr v1.22.0 Home screen", "Draftr v1.16.0 Home screen")
                .replace("images/lantern.png", "images/lantern-v1.20.1.png")
                .replace("Draftr v1.22.0 recording Lantern", "The earlier v1.20.1 recording Lantern"),
                encoding="utf-8",
            )
            (pages_root / "images" / "lantern-v1.20.1.png").write_bytes(make_png(567, 252))
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("README.md" in e and "v1.12.0" in e for e in errors), errors)
            self.assertTrue(any("README.md" in e and "v1.20.1" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "v1.16.0" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "lantern-v1.20.1.png" in e for e in errors), errors)

    def test_verify_catches_theme_count_mismatch_across_agents_llms_and_index(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            (main_root / "AGENTS.md").write_text("Verify new controls across all 18 themes.\n", encoding="utf-8")
            llms = main_root / "llms.txt"
            llms.write_text(llms.read_text(encoding="utf-8").replace("24 WCAG", "18 WCAG"), encoding="utf-8")
            (pages_root / "llms.txt").write_text(llms.read_text(encoding="utf-8"), encoding="utf-8")
            index = pages_root / "index.html"
            index.write_text(index.read_text(encoding="utf-8").replace("24 WCAG", "18 WCAG"), encoding="utf-8")
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("AGENTS.md" in e and "18 themes" in e for e in errors), errors)
            self.assertTrue(any("llms.txt" in e and "18 WCAG" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "18 WCAG" in e for e in errors), errors)

    def test_verify_catches_dist_size_component_and_file_count_mismatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            wrong_metrics = srs.DistMetrics(
                zip_mb=732,
                extracted_mb=820,
                extracted_mb_1dp="820.1",
                file_count=26,
                model_mb_1dp="740.0",
                exe_mb_1dp="28.1",
                cli_mb_1dp="4.2",
            )
            errors = srs.verify_surfaces(main_root, pages_root=pages_root, dist_metrics=wrong_metrics)
            self.assertTrue(any("732 MB" in e for e in errors), errors)
            self.assertTrue(any("26 files" in e for e in errors), errors)
            self.assertTrue(any("740.0 MB" in e for e in errors), errors)
            self.assertTrue(any("820 MB" in e and "guides" in e for e in errors), errors)

    def test_verify_catches_missing_image_root_escape_llms_drift_and_missing_taco_link(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            (pages_root / "images" / "dictation.webp").unlink()
            (pages_root / "llms.txt").write_text("# drifted\n", encoding="utf-8")
            readme = main_root / "README.md"
            readme.write_text(
                readme.read_text(encoding="utf-8").replace("7UZT2UBJ6E9XG", "REMOVED"),
                encoding="utf-8",
            )
            guide = pages_root / "guides" / "transcribe-mp3-offline.html"
            guide.write_text(
                guide.read_text(encoding="utf-8")
                .replace("../images/dictation.png", "/images/dictation.png"),
                encoding="utf-8",
            )
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("dictation.webp" in e for e in errors), errors)
            self.assertTrue(any("root-relative media path" in e for e in errors), errors)
            self.assertTrue(any("llms.txt" in e and "differs" in e for e in errors), errors)
            self.assertTrue(any("7UZT2UBJ6E9XG" in e for e in errors), errors)

    def test_inspect_dist_metrics_reads_gguf_and_computes_update_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            dist = pathlib.Path(tmp) / "dist"
            stage = dist / "Draftr"
            models = stage / "models"
            models.mkdir(parents=True)
            # Sparse-write synthetic sizes for fast zero-copy test.
            for path, size in (
                (dist / "Draftr-v1.22.0-windows-x64.zip", 729_100_000),
                (models / "parakeet-unified-en-0.6b-Q8_0.gguf", 731_400_000),
                (stage / "Draftr.exe", 26_500_000),
                (stage / "draftr-cli.exe", 3_700_000),
            ):
                with path.open("wb") as fh:
                    fh.truncate(size)
            metrics = srs.inspect_dist_metrics(dist, "1.22.0")
            self.assertEqual(metrics.zip_mb, 729)
            self.assertEqual(metrics.file_count, 3)
            self.assertEqual(metrics.model_mb_1dp, "731.4")
            self.assertEqual(metrics.exe_mb_1dp, "26.5")
            self.assertEqual(metrics.cli_mb_1dp, "3.7")

    def test_parse_latest_release_entry_unescapes_quotes_and_scopes_to_first_entry(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, _, _ = build_valid_fixture(pathlib.Path(tmp))
            ver, summary, highlights = srs.parse_latest_release_entry(main_root)
            self.assertEqual(ver, "1.22.0")
            self.assertIn('"Actually"', summary)
            self.assertEqual(len(highlights), 1)
            self.assertIn('"that\'s Sarah"', highlights[0][1])
            self.assertEqual(
                srs._unescape_rust_str(r'C:\\new\\notes and \"hi\"'),
                'C:\\new\\notes and "hi"',
            )

    def test_reddit_brief_includes_specs_highlights_and_watched_posts(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, _, _ = build_valid_fixture(pathlib.Path(tmp))
            metrics = srs.DistMetrics(
                zip_mb=729,
                extracted_mb=818,
                extracted_mb_1dp="818.3",
                file_count=25,
                model_mb_1dp="731.4",
                exe_mb_1dp="26.5",
                cli_mb_1dp="3.7",
            )
            brief = srs.build_reddit_brief(main_root, dist_metrics=metrics)
            self.assertIn("v1.22.0", brief)
            self.assertIn("729 MB", brief)
            self.assertIn("818 MB", brief)
            self.assertIn("731.4 MB", brief)
            self.assertIn("~30 MB", brief)
            self.assertIn("Natural corrections", brief)
            self.assertIn("1yi0km2", brief)

    def test_prompt_lab_captures_seed_demo_score_tooltip(self):
        readme_by_file = dict(srs.README_CAPTURES)
        self.assertIn("prompt-lab.webp", readme_by_file)
        self.assertIn("--demo-score-tooltip", readme_by_file["prompt-lab.webp"])
        pages_by_file = dict(srs.PAGES_CAPTURES)
        self.assertIn("prompt-lab.png", pages_by_file)
        self.assertIn("--demo-score-tooltip", pages_by_file["prompt-lab.png"])

    def test_parse_theme_count_prefers_curated_over_all(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, _, _ = build_valid_fixture(pathlib.Path(tmp))
            (main_root / "src" / "theme.rs").write_text(
                "impl ThemeId {\n"
                "    pub const CURATED: [ThemeId; 10] = [];\n"
                "    pub const ALL: [ThemeId; 32] = [];\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertEqual(srs.parse_theme_count(main_root), 10)

    def test_captures_use_curated_midnight_beacon_and_include_mcp_screens(self):
        readme_map = dict(srs.README_CAPTURES)
        pages_map = dict(srs.PAGES_CAPTURES)
        self.assertEqual(len(readme_map), 16)
        self.assertIn("ask-screen.webp", readme_map)
        self.assertEqual(
            readme_map["ask-screen.webp"],
            ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "home"),
        )
        self.assertEqual(
            readme_map["writing-preferences.webp"],
            ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "style"),
        )
        crop_spec = srs.README_CROPS["ask-screen.webp"]
        for width, height in ((2565, 1710), (1140, 760)):
            cw, ch, cx, cy = (int(v) for v in srs.resolve_crop_pixels(crop_spec, width, height).split(":"))
            self.assertGreater(cw, 0)
            self.assertGreater(ch, 0)
            self.assertLessEqual(cx + cw, width)
            self.assertLessEqual(cy + ch, height)
        webp_readme = [k for k in readme_map if k.endswith(".webp")]
        self.assertEqual(len(webp_readme), 15)
        for style, look in (("style-command-deck.webp", "command_deck"), ("style-meetings.webp", "command_deck"), ("style-the-line.webp", "line")):
            self.assertIn(look, readme_map[style])
        self.assertIn("lantern.png", readme_map)
        for required_page in (
            "dictation.png",
            "lantern.png",
            "prompt-lab.png",
            "integrations.png",
            "tasks.png",
            "scratchpad.png",
        ):
            self.assertIn(required_page, pages_map)
        for group_name, entries in (("README_CAPTURES", srs.README_CAPTURES), ("PAGES_CAPTURES", srs.PAGES_CAPTURES)):
            for filename, args in entries:
                self.assertIn("--theme", args, f"{group_name}/{filename}")
                theme_idx = args.index("--theme") + 1
                self.assertEqual(args[theme_idx], "midnight-beacon", f"{group_name}/{filename}")

    def test_verify_checks_faq_about_and_og_card_dimensions(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            metrics = srs.DistMetrics(
                zip_mb=729,
                extracted_mb=818,
                extracted_mb_1dp="818.3",
                file_count=25,
                model_mb_1dp="731.4",
                exe_mb_1dp="26.5",
                cli_mb_1dp="3.7",
            )
            self.assertEqual(srs.verify_surfaces(main_root, pages_root=pages_root, dist_metrics=metrics), [])

            faq = pages_root / "faq.html"
            faq.write_text(faq.read_text(encoding="utf-8").replace("1.22.0", "1.21.0"), encoding="utf-8")
            about = pages_root / "about.html"
            about.write_text(about.read_text(encoding="utf-8").replace("1.22.0", "1.21.0"), encoding="utf-8")
            (pages_root / "og-card.png").write_bytes(make_png(640, 320))

            errors = srs.verify_surfaces(main_root, pages_root=pages_root, dist_metrics=metrics)
            self.assertTrue(any("faq.html" in e and "1.22.0" in e for e in errors), errors)
            self.assertTrue(any("about.html" in e and "v1.22.0" in e for e in errors), errors)
            self.assertTrue(any("og-card.png" in e and "1280x640" in e for e in errors), errors)

    def test_verify_catches_secondary_stale_links_md_alts_og_alt_missing_pages_and_guard(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))

            # Secondary stale release link alongside a valid current link
            for rel, extra in (
                (main_root / "README.md", "\n[Old](https://github.com/Sczitzo/Draftr/releases/tag/v1.21.0)\n"
                                           "![Draftr v1.20.1 Settings screen](docs/images/readme/dictation.png)\n"
                                           "18 signature themes and 18 curated signature color scheme jewels.\n"),
                (main_root / "SECURITY.md", "\nSee [old](https://github.com/Sczitzo/Draftr/releases/tag/v1.21.0).\n"),
                (main_root / "llms.txt", "\n- [Old](https://github.com/Sczitzo/Draftr/releases/download/v1.21.0/Draftr-v1.21.0-windows-x64.zip)\n"),
            ):
                rel.write_text(rel.read_text(encoding="utf-8") + extra, encoding="utf-8")
            (pages_root / "llms.txt").write_text((main_root / "llms.txt").read_text(encoding="utf-8"), encoding="utf-8")

            index = pages_root / "index.html"
            index.write_text(
                index.read_text(encoding="utf-8")
                .replace("</head>", '<meta property="og:image:alt" content="Draftr v1.20.1 preview"></head>')
                .replace(
                    "</body>",
                    '<a href="https://github.com/Sczitzo/Draftr/releases/tag/v1.21.0">old</a>'
                    '<a href="images/missing-preview.gif">Watch</a></body>',
                ),
                encoding="utf-8",
            )
            guide = pages_root / "guides" / "transcribe-mp3-offline.html"
            guide.write_text(
                guide.read_text(encoding="utf-8").replace(
                    "</body>",
                    '<a href="https://github.com/Sczitzo/Draftr/releases/tag/v1.21.0">old</a></body>',
                ),
                encoding="utf-8",
            )
            (pages_root / "faq.html").unlink()
            (pages_root / "about.html").unlink()

            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("README.md" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("README.md" in e and "v1.20.1" in e for e in errors), errors)
            self.assertTrue(any("README.md" in e and "18 signature themes" in e for e in errors), errors)
            self.assertTrue(any("README.md" in e and "18 curated signature color scheme jewels" in e for e in errors), errors)
            self.assertTrue(any("SECURITY.md" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("llms.txt" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "v1.20.1" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "missing-preview.gif" in e for e in errors), errors)
            self.assertTrue(any("transcribe-mp3-offline.html" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("gh-pages/faq.html: file missing" in e for e in errors), errors)
            self.assertTrue(any("gh-pages/about.html: file missing" in e for e in errors), errors)

            with self.assertRaises(ValueError):
                srs.validate_pages_images_dir(pages_root)
            self.assertEqual(srs.validate_pages_images_dir(pages_root / "images"), (pages_root / "images").resolve())

    def test_verify_catches_missing_macos_dmg_reference(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp))
            for rel in (
                main_root / "README.md",
                main_root / "llms.txt",
                pages_root / "index.html",
                pages_root / "faq.html",
            ):
                rel.write_text(
                    rel.read_text(encoding="utf-8").replace("Draftr-v1.22.0-macos-arm64.dmg", "REMOVED"),
                    encoding="utf-8",
                )
            (pages_root / "llms.txt").write_text((main_root / "llms.txt").read_text(encoding="utf-8"), encoding="utf-8")
            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("README.md" in e and "Draftr-v1.22.0-macos-arm64.dmg" in e for e in errors), errors)
            self.assertTrue(any("llms.txt" in e and "Draftr-v1.22.0-macos-arm64.dmg" in e for e in errors), errors)
            self.assertTrue(any("index.html" in e and "Draftr-v1.22.0-macos-arm64.dmg" in e for e in errors), errors)
            self.assertTrue(any("faq.html" in e and "Draftr-v1.22.0-macos-arm64.dmg" in e for e in errors), errors)

    def test_split_platform_tags_validate_both_downloads_and_checksums(self):
        with tempfile.TemporaryDirectory() as tmp:
            main, pages, dist = build_valid_fixture(pathlib.Path(tmp))
            metrics = srs.DistMetrics(729, 818, "818.3", 25, "731.4", "26.5", "3.7")
            for path in (main/"README.md", main/"llms.txt", pages/"llms.txt", pages/"index.html", pages/"faq.html"):
                data = path.read_text(encoding="utf-8").replace("v1.22.0-macos", "v1.21.0-macos")
                data = data.replace("download/v1.22.0/Draftr-v1.21.0", "download/v1.21.0/Draftr-v1.21.0")
                path.write_text(data, encoding="utf-8")
            self.assertTrue(srs.verify_surfaces(main, pages, dist, metrics))
            def check():
                return srs.verify_surfaces(main, pages, dist, metrics, mac_version="1.21.0")
            self.assertEqual(check(), [])
            (dist/"Draftr-v1.21.0-macos-arm64.dmg").write_bytes(b"bad digest")
            self.assertTrue(any("does not match dist DMG" in msg for msg in check()))

    def test_link_caption_must_match_actual_download(self):
        for link in ("[Download for Mac v1.21.0](https://example.org/releases/download/v1.22.0/Draftr-v1.22.0-windows-x64.zip)",
                     '<a href="https://example.org/releases/download/v1.21.0/Draftr-v1.21.0-macos-arm64.dmg" class="btn">Download for Windows</a>',
                     "[Mac v1.20.0](https://example.org/releases/tag/v1.21.0)"):
            errors = []
            srs._check_release_url_versions(link, "test", "v1.22.0", errors, "v1.21.0")
            self.assertTrue(errors, link)

    def test_split_tags_do_not_allow_cross_platform_links(self):
        for link in ("releases/download/v1.21.0/Draftr-v1.22.0-windows-x64.zip",
                     "releases/download/v1.22.0/Draftr-v1.21.0-macos-arm64.dmg",
                     "releases/tag/v1.21.0", 'releases/tag/v1.22.0">Mac checksums</a>',
                     "Draftr-v1.21.0-windows-x64.zip", "Draftr-v1.22.0-macos-arm64.dmg"):
            errors = []
            srs._check_release_url_versions(link, "test", "v1.22.0", errors, "v1.21.0")
            self.assertTrue(errors, link)

    def test_verify_catches_phase1_quickstart_hash_filename_and_issue_template_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, dist_root = build_valid_fixture(pathlib.Path(tmp))
            metrics = srs.DistMetrics(
                zip_mb=729,
                extracted_mb=818,
                extracted_mb_1dp="818.3",
                file_count=25,
                model_mb_1dp="731.4",
                exe_mb_1dp="26.5",
                cli_mb_1dp="3.7",
            )
            self.assertEqual(
                srs.verify_surfaces(main_root, pages_root=pages_root, dist_dir=dist_root, dist_metrics=metrics),
                [],
            )

            # 1. Standalone stale filename + mismatched Windows/macOS SHA-256 hashes
            dmg_bytes = b"fake-dmg-payload"
            (dist_root / "Draftr-v1.22.0-macos-arm64.dmg").write_bytes(dmg_bytes)
            readme = main_root / "README.md"
            orig_readme = readme.read_text(encoding="utf-8")
            readme.write_text(
                orig_readme
                .replace(hashlib.sha256(b"PK\x05\x06" + b"\x00" * 18).hexdigest().upper(), "A" * 64)
                .replace("1-Step Verify & Run (`v1.22.0`)", "1-Step Verify & Run (`v1.21.0`)")
                + '\n$stale = "$env:TEMP\\Draftr-v1.21.0-windows-x64.zip"\n'
                + '$badcase = "Draftr-V1.22.0-windows-x64.zip"\n',
                encoding="utf-8",
            )
            security = main_root / "SECURITY.md"
            security.write_text(
                security.read_text(encoding="utf-8")
                + "\n| `< 1.21.0` | Old |\nCheck Settings → System and `git checkout v1.21.0`.\n",
                encoding="utf-8",
            )
            tmpl = main_root / ".github" / "ISSUE_TEMPLATE"
            (tmpl / "bug_report.yml").write_text(
                "name: Bug Report\nplaceholder: v1.21.0\ndescription: Settings -> System\n",
                encoding="utf-8",
            )
            (tmpl / "feature_request.yml").write_text(
                "name: Feature Request\nplaceholder: v1.21.0\n",
                encoding="utf-8",
            )
            (tmpl / "config.yml").write_text("blank_issues_enabled: false\n", encoding="utf-8")

            errors = srs.verify_surfaces(main_root, pages_root=pages_root, dist_dir=dist_root, dist_metrics=metrics)
            self.assertTrue(any("README.md" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("README.md" in e and "V1.22.0" in e for e in errors), errors)
            self.assertTrue(any("stale quickstart heading" in e for e in errors), errors)
            self.assertTrue(any("Windows quickstart SHA-256" in e for e in errors), errors)
            self.assertTrue(any("macOS quickstart SHA-256" in e for e in errors), errors)
            self.assertTrue(any("SECURITY.md" in e and "Settings" in e for e in errors), errors)
            self.assertTrue(any("SECURITY.md" in e and "git checkout v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("SECURITY.md" in e and "< 1.22.0" in e for e in errors), errors)
            self.assertTrue(any("bug_report.yml" in e and "macOS" in e for e in errors), errors)
            self.assertTrue(any("bug_report.yml" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("bug_report.yml" in e and "Settings" in e for e in errors), errors)
            self.assertTrue(any("feature_request.yml" in e and "v1.21.0" in e for e in errors), errors)
            self.assertTrue(any("config.yml" in e and "security/advisories/new" in e for e in errors), errors)

            # 2. Missing quickstart SHA-256 commands or single-space shasum separator
            readme.write_text(
                orig_readme
                .replace("Get-FileHash", "NoHash")
                .replace(f'{"b" * 64}  $dmg', f'{"b" * 64} $dmg'),
                encoding="utf-8",
            )
            errors_missing = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("missing Windows SHA-256 quickstart" in e for e in errors_missing), errors_missing)
            self.assertTrue(any("missing macOS SHA-256 quickstart" in e for e in errors_missing), errors_missing)

    def test_verify_flags_windows_only_cargo_metadata_og_alt_and_corrupt_indexnow_key(self):
        with tempfile.TemporaryDirectory() as tmp:
            main_root, pages_root, _ = build_valid_fixture(pathlib.Path(tmp), version="1.23.0")

            # Catch substring false-pass ("Windows machine"), commented multiline keywords, [[bin]] section,
            # single-quoted og:image:alt, twitter:image:alt, and corrupt IndexNow key.
            (main_root / "Cargo.toml").write_text(
                '[package]\n'
                'name = "draftr"\n'
                'version = "1.23.0"\n'
                'description = "Draftr voice dictation for your Windows machine."\n'
                'keywords = [\n'
                '  "dictation",\n'
                '  "speech-to-text",\n'
                '  "whisper",\n'
                '  "parakeet",\n'
                '  "windows",\n'
                '  # "macos"\n'
                '  "extra",\n'
                ']\n'
                '[[bin]]\n'
                'name = "draftr"\n',
                encoding="utf-8",
            )
            index_path = pages_root / "index.html"
            orig_index = index_path.read_text(encoding="utf-8")
            index_path.write_text(
                orig_index.replace(
                    "<head>",
                    "<head>"
                    "<meta property='og:image:alt' content='Draftr v1.23.0 for your Windows machine'>"
                    '<meta name="twitter:image:alt" content="Draftr v1.23.0 for Windows">',
                ),
                encoding="utf-8",
            )
            key = "f69aeaf53b8ea761155d627d5152a260"
            (pages_root / f"{key}.txt").write_text("wrong-key-body", encoding="utf-8")

            errors = srs.verify_surfaces(main_root, pages_root=pages_root)
            self.assertTrue(any("Cargo.toml" in e and "description" in e for e in errors), errors)
            self.assertTrue(any("Cargo.toml" in e and "macos" in e for e in errors), errors)
            self.assertTrue(any("Cargo.toml" in e and "5" in e for e in errors), errors)
            self.assertTrue(any("og:image:alt" in e for e in errors), errors)
            self.assertTrue(any("twitter:image:alt" in e for e in errors), errors)
            self.assertTrue(any(f"{key}.txt" in e for e in errors), errors)

            # Fix all fields (using single-quoted TOML strings too) and confirm verify_surfaces passes.
            (main_root / "Cargo.toml").write_text(
                '[package]\n'
                'name = "draftr"\n'
                'version = "1.23.0"\n'
                'description = "Draftr voice dictation for Windows and Apple Silicon macOS."\n'
                "keywords = ['dictation', 'speech-to-text', 'whisper', 'windows', 'macos']\n"
                '[[bin]]\n'
                'name = "draftr"\n',
                encoding="utf-8",
            )
            index_path.write_text(
                orig_index.replace(
                    "<head>",
                    '<head>'
                    '<meta property="og:image:alt" content="Draftr v1.23.0 voice dictation for Windows and Mac">'
                    '<meta name="twitter:image:alt" content="Draftr v1.23.0 for Windows and Mac">',
                ),
                encoding="utf-8",
            )
            (pages_root / f"{key}.txt").write_bytes(key.encode("ascii"))
            self.assertEqual(srs.verify_surfaces(main_root, pages_root=pages_root), [])

    def test_indexnow_discovery_dry_run_and_single_shot_post(self):
        import contextlib
        import io
        import json
        import urllib.error
        import urllib.request
        from unittest import mock

        with tempfile.TemporaryDirectory() as tmp:
            _, pages_root, _ = build_valid_fixture(pathlib.Path(tmp), version="1.23.0")
            key = "f69aeaf53b8ea761155d627d5152a260"

            # Missing key fails discovery.
            with self.assertRaises(ValueError):
                srs.discover_indexnow_key(pages_root)

            # Directory matching <32-hex>.txt is ignored cleanly.
            (pages_root / "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.txt").mkdir()
            with self.assertRaises(ValueError):
                srs.discover_indexnow_key(pages_root)
            (pages_root / "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.txt").rmdir()

            (pages_root / f"{key}.txt").write_bytes(key.encode("ascii"))
            self.assertEqual(srs.discover_indexnow_key(pages_root), key)

            # Ambiguous second key fails discovery unless explicit key is provided.
            other_key = "0123456789abcdef0123456789abcdef"
            (pages_root / f"{other_key}.txt").write_bytes(other_key.encode("ascii"))
            with self.assertRaises(ValueError):
                srs.discover_indexnow_key(pages_root)
            self.assertEqual(srs.discover_indexnow_key(pages_root, explicit_key=key), key)
            (pages_root / f"{other_key}.txt").unlink()

            # Empty sitemap rejected; <image:loc> ignored; valid sitemap deduplicates in order.
            orig_sitemap = (pages_root / "sitemap.xml").read_text(encoding="utf-8")
            (pages_root / "sitemap.xml").write_text("<urlset/>\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                srs.collect_indexnow_urls(pages_root)

            (pages_root / "sitemap.xml").write_text(
                '<?xml version="1.0" encoding="UTF-8"?>\n'
                '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" '
                'xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">\n'
                '  <url><loc>https://sczitzo.github.io/Draftr/</loc>'
                '<image:image><image:loc>https://cdn.example.com/img.png</image:loc></image:image></url>\n'
                '</urlset>\n',
                encoding="utf-8",
            )
            urls = srs.collect_indexnow_urls(pages_root)
            self.assertEqual(
                urls,
                [
                    "https://sczitzo.github.io/Draftr/",
                    "https://sczitzo.github.io/Draftr/llms.txt",
                    "https://sczitzo.github.io/Draftr/sitemap.xml",
                ],
            )

            # Off-prefix URL in sitemap.xml is rejected.
            (pages_root / "sitemap.xml").write_text(
                "<urlset><url><loc>https://evil.example.com/phish</loc></url></urlset>\n",
                encoding="utf-8",
            )
            with self.assertRaises(ValueError):
                srs.collect_indexnow_urls(pages_root)
            (pages_root / "sitemap.xml").write_text(orig_sitemap, encoding="utf-8")

            # CLI --dry-run makes 0 network calls (proven by failing opener/urlopen) and outputs valid JSON.
            buf = io.StringIO()
            with mock.patch.object(urllib.request, "urlopen", side_effect=AssertionError("network called")), \
                 mock.patch.object(srs, "_no_redirect_opener", side_effect=AssertionError("network called")), \
                 contextlib.redirect_stdout(buf):
                rc = srs.main(["indexnow", "--pages-root", str(pages_root), "--dry-run"])
            self.assertEqual(rc, 0)
            dry_payload = json.loads(buf.getvalue())
            self.assertEqual(dry_payload["key"], key)
            self.assertEqual(dry_payload["urlList"], urls)

            # Live submission recovers from transient URLError + 404, verifies no_cache=True on URLs,
            # and sends exactly 1 POST.
            key_url = f"https://sczitzo.github.io/Draftr/{key}.txt"
            key_gets = {"n": 0}
            url_no_cache_flags: list[bool] = []
            post_calls: list[tuple[str, dict]] = []

            def fake_get(url: str, no_cache: bool = False) -> tuple[int, str]:
                if url == key_url:
                    key_gets["n"] += 1
                    if key_gets["n"] == 1:
                        raise urllib.error.URLError("transient dns blip")
                    return (404, "not yet") if key_gets["n"] == 2 else (200, key)
                url_no_cache_flags.append(no_cache)
                return (200, "ok")

            def fake_post_ok(url: str, payload: dict) -> tuple[int, str]:
                post_calls.append((url, payload))
                return (202, "")

            result = srs.submit_indexnow(
                pages_root,
                http_get=fake_get,
                http_post=fake_post_ok,
                sleep_fn=lambda _: None,
            )
            self.assertEqual(key_gets["n"], 3)
            self.assertTrue(all(url_no_cache_flags) and len(url_no_cache_flags) == len(urls))
            self.assertEqual(len(post_calls), 1)
            self.assertEqual(post_calls[0][0], "https://api.indexnow.org/indexnow")
            self.assertEqual(post_calls[0][1]["host"], "sczitzo.github.io")
            self.assertEqual(post_calls[0][1]["key"], key)
            self.assertEqual(post_calls[0][1]["keyLocation"], key_url)
            self.assertEqual(post_calls[0][1]["urlList"], urls)
            self.assertEqual(result["status"], 202)

            # HTTP 200 with mismatched key body fails with explicit "body mismatch" and 0 POSTs.
            mismatch_posts = {"n": 0}
            with self.assertRaises(ValueError) as ctx_mismatch:
                srs.submit_indexnow(
                    pages_root,
                    max_key_attempts=2,
                    http_get=lambda url, no_cache=False: (200, "wrong-body"),
                    http_post=lambda u, p: (mismatch_posts.__setitem__("n", mismatch_posts["n"] + 1) or (200, "")),
                    sleep_fn=lambda _: None,
                )
            self.assertIn("body mismatch", str(ctx_mismatch.exception))
            self.assertEqual(mismatch_posts["n"], 0)

            # Non-200 target URL aborts before POST (0 POSTs).
            bad_url_posts = {"n": 0}
            with self.assertRaises(ValueError):
                srs.submit_indexnow(
                    pages_root,
                    max_key_attempts=2,
                    http_get=lambda url, no_cache=False: (200, key) if url == key_url else (404, "missing"),
                    http_post=lambda u, p: (bad_url_posts.__setitem__("n", bad_url_posts["n"] + 1) or (200, "")),
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(bad_url_posts["n"], 0)

            # Non-2xx POST fails immediately with ZERO retries (post_calls == 1).
            fail_posts = {"n": 0}

            def fake_post_fail(url: str, payload: dict) -> tuple[int, str]:
                fail_posts["n"] += 1
                return (422, "invalid key")

            with self.assertRaises(ValueError):
                srs.submit_indexnow(
                    pages_root,
                    http_get=lambda url, no_cache=False: (200, key if url == key_url else "ok"),
                    http_post=fake_post_fail,
                    sleep_fn=lambda _: None,
                )
            self.assertEqual(fail_posts["n"], 1)

            # _NoRedirectHandler refuses 302/307 redirects instead of following or downgrading POST.
            handler = srs._NoRedirectHandler()
            req = urllib.request.Request("https://api.indexnow.org/indexnow", data=b"{}", method="POST")
            with self.assertRaises(urllib.error.HTTPError) as ctx_redir:
                handler.redirect_request(req, io.BytesIO(b""), 307, "Temporary Redirect", {}, "https://evil.example/x")
            self.assertEqual(ctx_redir.exception.code, 307)


if __name__ == "__main__":
    unittest.main()
