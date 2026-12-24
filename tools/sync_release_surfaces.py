"""Capture native Draftr release screenshots and verify public release surfaces."""

from __future__ import annotations

import argparse
from collections.abc import Callable
from contextlib import contextmanager
import ctypes
from dataclasses import dataclass
import hashlib
import json
import pathlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import tomllib
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET


TACO_DONATION_ID = "7UZT2UBJ6E9XG"
PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
GIF_MAGICS = (b"GIF87a", b"GIF89a")
DEFAULT_FFMPEG = pathlib.Path(r"C:\Apps\FFmpeg\bin\ffmpeg.exe")
_RUST_STR_RE = r'"((?:[^"\\]|\\.)*)"'
INDEXNOW_HOST = "sczitzo.github.io"
INDEXNOW_SITE_PREFIX = "https://sczitzo.github.io/Draftr"
INDEXNOW_ENDPOINT = "https://api.indexnow.org/indexnow"
_INDEXNOW_KEY_RE = re.compile(r"^[0-9a-f]{32}$")
_INDEXNOW_USER_AGENT = "DraftrReleaseSync/1.0"
_INDEXNOW_MAX_BODY_BYTES = 65_536
_MAC_WORD_RE = re.compile(r"\bmac(?:os)?\b", re.IGNORECASE)
_SITEMAP_LOC_TAGS = frozenset({"loc", "{http://www.sitemaps.org/schemas/sitemap/0.9}loc"})

# Deterministic full-window + Lantern captures actively referenced in README.md (Midnight beacon).
# Full-window captures are encoded to WebP (~20x smaller than textured PNGs) while lantern stays PNG.
README_CAPTURES: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("appearance.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "settings", "--settings-section", "appearance")),
    ("ask-screen.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "home")),
    ("command-mode.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "settings", "--settings-section", "general")),
    ("dictation.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "home", "--demo-recording")),
    ("dictionary.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "dictionary")),
    ("insights.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "insights")),
    ("integrations.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "settings", "--settings-section", "integrations")),
    ("lantern.png", ("--screenshot-lantern", "{out}", "--theme", "midnight-beacon")),
    ("prompt-lab.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "lab", "--demo-score-tooltip")),
    ("scratchpad.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "scratchpad")),
    ("style-command-deck.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "command_deck", "--shade", "night", "--layout", "sidebar", "--page", "home")),
    ("style-meetings.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "command_deck", "--shade", "night", "--layout", "sidebar", "--page", "meetings")),
    ("style-the-line.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "line", "--shade", "day", "--layout", "sidebar", "--page", "home")),
    ("tasks.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "tasks")),
    ("transforms.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "transforms")),
    ("writing-preferences.webp", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "style")),
)

# Proportional crop specs (w_frac, h_frac, x_frac, y_frac) scaled to actual PNG dimensions so
# capture-screens works across any Windows display DPI (100%-225%+).
README_CROPS: dict[str, tuple[float, float, float, float]] = {
    "ask-screen.webp": (1974 / 2565, 650 / 1710, 520 / 2565, 60 / 1710),
}

# Deterministic captures actively referenced on the gh-pages website (Midnight beacon).
# Full-window entries output both 2565x1710 WebP + 1280x854 PNG fallback, plus og-card.png.
PAGES_CAPTURES: tuple[tuple[str, tuple[str, ...]], ...] = (
    ("dictation.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "home", "--demo-recording")),
    ("integrations.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "settings", "--settings-section", "integrations")),
    ("lantern.png", ("--screenshot-lantern", "{out}", "--theme", "midnight-beacon")),
    ("prompt-lab.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "lab", "--demo-score-tooltip")),
    ("scratchpad.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "scratchpad")),
    ("style-command-deck.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "command_deck", "--shade", "night", "--layout", "sidebar", "--page", "home")),
    ("style-meetings.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "command_deck", "--shade", "night", "--layout", "sidebar", "--page", "meetings")),
    ("style-the-line.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--look", "line", "--shade", "day", "--layout", "sidebar", "--page", "home")),
    ("tasks.png", ("--screenshot", "{out}", "--theme", "midnight-beacon", "--layout", "sidebar", "--page", "tasks")),
)


@dataclass(frozen=True)
class DistMetrics:
    zip_mb: int
    extracted_mb: int
    extracted_mb_1dp: str
    file_count: int
    model_mb_1dp: str | None = None
    exe_mb_1dp: str | None = None
    cli_mb_1dp: str | None = None


def read_png_dimensions(path: pathlib.Path) -> tuple[int, int]:
    data = path.read_bytes()
    if len(data) < 24 or data[:8] != PNG_MAGIC or data[12:16] != b"IHDR":
        raise ValueError(f"{path} is not a valid PNG file")
    width, height = struct.unpack(">II", data[16:24])
    if width <= 0 or height <= 0:
        raise ValueError(f"{path} has non-positive PNG dimensions: {width}x{height}")
    return width, height


def validate_webp(path: pathlib.Path) -> int:
    data = path.read_bytes()
    if len(data) < 24 or data[:4] != b"RIFF" or data[8:12] != b"WEBP":
        raise ValueError(f"{path} is not a valid WebP file")
    riff_size = struct.unpack("<I", data[4:8])[0]
    if riff_size + 8 != len(data):
        raise ValueError(f"{path} has mismatched RIFF size ({riff_size + 8} != {len(data)})")
    chunk_tag = data[12:16]
    if chunk_tag not in (b"VP8 ", b"VP8L", b"VP8X"):
        raise ValueError(f"{path} has unrecognized WebP chunk tag {chunk_tag!r}")
    chunk_size = struct.unpack("<I", data[16:20])[0]
    if chunk_size <= 0 or chunk_size > len(data) - 20:
        raise ValueError(f"{path} has invalid WebP chunk size ({chunk_size})")
    return len(data)


def resolve_crop_pixels(fracs: tuple[float, float, float, float], width: int, height: int) -> str:
    w_frac, h_frac, x_frac, y_frac = fracs
    cx = max(0, min(width - 1, round(width * x_frac)))
    cy = max(0, min(height - 1, round(height * y_frac)))
    cw = max(1, min(width - cx, round(width * w_frac)))
    ch = max(1, min(height - cy, round(height * h_frac)))
    return f"{cw}:{ch}:{cx}:{cy}"


def validate_pages_images_dir(pages_dir: pathlib.Path) -> pathlib.Path:
    resolved = pages_dir.resolve()
    if resolved.parent == resolved or (resolved / "index.html").is_file():
        raise ValueError(
            "Pass <gh-pages>/images to --pages-dir, not the gh-pages root containing index.html"
        )
    return resolved


def read_gif_dimensions(path: pathlib.Path) -> tuple[int, int]:
    data = path.read_bytes()
    if len(data) < 10 or data[:6] not in GIF_MAGICS:
        raise ValueError(f"{path} is not a valid GIF file")
    width, height = struct.unpack("<HH", data[6:10])
    if width <= 0 or height <= 0:
        raise ValueError(f"{path} has non-positive GIF dimensions: {width}x{height}")
    return width, height


def parse_cargo_version(main_root: pathlib.Path) -> str:
    cargo_toml = (main_root / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^version\s*=\s*"(\d+\.\d+\.\d+)"', cargo_toml, re.MULTILINE)
    if not match:
        raise ValueError("Could not find package version in Cargo.toml")
    return match.group(1)


def parse_theme_count(main_root: pathlib.Path) -> int:
    theme_rs = (main_root / "src" / "theme.rs").read_text(encoding="utf-8")
    match = re.search(r"pub const CURATED:\s*\[ThemeId;\s*(\d+)\]", theme_rs)
    if not match:
        match = re.search(r"pub const ALL:\s*\[ThemeId;\s*(\d+)\]", theme_rs)
    if not match:
        raise ValueError("Could not find ThemeId::CURATED or ThemeId::ALL count in src/theme.rs")
    return int(match.group(1))


def _unescape_rust_str(raw: str) -> str:
    return re.sub(r'\\(["\\n])', lambda m: "\n" if m.group(1) == "n" else m.group(1), raw)


def parse_latest_release_entry(main_root: pathlib.Path) -> tuple[str, str, list[tuple[str, str]]]:
    text = (main_root / "src" / "release_notes.rs").read_text(encoding="utf-8")
    start = text.find("pub const RELEASES")
    if start == -1:
        raise ValueError("Could not find RELEASES in src/release_notes.rs")
    slice_text = text[start:]
    first_pos = slice_text.find("ReleaseEntry {")
    if first_pos == -1:
        raise ValueError("Could not find first ReleaseEntry in src/release_notes.rs")
    next_entry = slice_text.find("ReleaseEntry {", first_pos + 1)
    first_block = slice_text[first_pos:next_entry] if next_entry != -1 else slice_text[first_pos:]

    ver_m = re.search(r'version:\s*"(\d+\.\d+\.\d+)"', first_block)
    sum_m = re.search(rf"summary:\s*{_RUST_STR_RE}", first_block)
    if not ver_m or not sum_m:
        raise ValueError("Could not parse first ReleaseEntry in src/release_notes.rs")
    highlights = [
        (_unescape_rust_str(t), _unescape_rust_str(d))
        for t, d in re.findall(
            rf"title:\s*{_RUST_STR_RE},\s*detail:\s*{_RUST_STR_RE}",
            first_block,
            re.DOTALL,
        )
    ]
    return ver_m.group(1), _unescape_rust_str(sum_m.group(1)), highlights


def inspect_dist_metrics(dist_dir: pathlib.Path, version: str) -> DistMetrics:
    zip_path = dist_dir / f"Draftr-v{version}-windows-x64.zip"
    stage_dir = dist_dir / "Draftr"
    if not zip_path.is_file():
        raise ValueError(f"Missing release ZIP: {zip_path}")
    if not stage_dir.is_dir():
        raise ValueError(f"Missing staged folder: {stage_dir}")
    staged_files = [p for p in stage_dir.rglob("*") if p.is_file()]
    total_bytes = sum(p.stat().st_size for p in staged_files)
    zip_bytes = zip_path.stat().st_size

    def mb_1dp(path: pathlib.Path) -> str | None:
        return f"{path.stat().st_size / 1_000_000:.1f}" if path.is_file() else None

    model_files = [
        p
        for p in staged_files
        if p.suffix.lower() in (".gguf", ".onnx", ".bin") and p.stat().st_size > 100_000_000
    ]
    model_1dp = f"{sum(p.stat().st_size for p in model_files) / 1_000_000:.1f}" if model_files else None
    return DistMetrics(
        zip_mb=round(zip_bytes / 1_000_000),
        extracted_mb=round(total_bytes / 1_000_000),
        extracted_mb_1dp=f"{total_bytes / 1_000_000:.1f}",
        file_count=len(staged_files),
        model_mb_1dp=model_1dp,
        exe_mb_1dp=mb_1dp(stage_dir / "Draftr.exe"),
        cli_mb_1dp=mb_1dp(stage_dir / "draftr-cli.exe"),
    )


def _strip_query_fragment(ref: str) -> str:
    return re.split(r"[?#]", ref, maxsplit=1)[0]


def _is_external_ref(ref: str) -> bool:
    return bool(re.match(r"^(?:https?:|data:|mailto:|#)", ref, re.IGNORECASE))


def _find_relative_refs_markdown(text: str) -> list[str]:
    refs: list[str] = []
    for match in re.finditer(r"!\[[^\]]*\]\(([^)\s]+)\)", text):
        refs.append(match.group(1))
    for match in re.finditer(r'<img\b[^>]*\bsrc="([^"]+)"', text, re.IGNORECASE):
        refs.append(match.group(1))
    return [_strip_query_fragment(r) for r in refs if not _is_external_ref(r)]


def _find_relative_media_html(text: str) -> list[str]:
    refs: list[str] = []
    for match in re.finditer(r'\bsrc="([^"]+)"', text, re.IGNORECASE):
        val = _strip_query_fragment(match.group(1).strip())
        if val and not _is_external_ref(val):
            refs.append(val)
    for match in re.finditer(r'\bsrcset="([^"]+)"', text, re.IGNORECASE):
        for candidate in match.group(1).split(","):
            parts = candidate.strip().split()
            if not parts:
                continue
            val = _strip_query_fragment(parts[0])
            if val and not _is_external_ref(val):
                refs.append(val)
    for match in re.finditer(r'<a\b[^>]*\bhref="([^"]+)"', text, re.IGNORECASE):
        val = _strip_query_fragment(match.group(1).strip())
        if val and not _is_external_ref(val) and pathlib.Path(val).suffix.lower() in (".png", ".webp", ".gif", ".svg"):
            refs.append(val)
    return refs


def _check_local_media_files(
    base_dir: pathlib.Path,
    root_dir: pathlib.Path,
    label: str,
    refs: list[str],
    errors: list[str],
) -> None:
    resolved_root = root_dir.resolve()
    for rel in sorted(set(refs)):
        if rel.startswith("/") or rel.startswith("\\"):
            errors.append(f"{label}: root-relative media path '{rel}' is unsafe for GitHub Pages /Draftr/")
            continue
        target = (base_dir / rel).resolve()
        if not target.is_relative_to(resolved_root):
            errors.append(f"{label}: referenced media path '{rel}' escapes repository root")
            continue
        if not target.is_file():
            errors.append(f"{label}: missing referenced media file '{rel}'")
            continue
        if target.stat().st_size == 0:
            errors.append(f"{label}: referenced media file '{rel}' is empty")
            continue
        suffix = target.suffix.lower()
        try:
            if suffix == ".png":
                read_png_dimensions(target)
            elif suffix == ".webp":
                validate_webp(target)
            elif suffix == ".gif":
                read_gif_dimensions(target)
        except ValueError as exc:
            errors.append(f"{label}: invalid media file '{rel}' ({exc})")


def _check_theme_counts(path: pathlib.Path, label: str, expected_themes: int, errors: list[str]) -> None:
    text = path.read_text(encoding="utf-8")
    pattern = r"\b(\d+)\s+(?:curated\s+)?(?:signature\s+)?(?:WCAG\s+AA(?:-verified)?\s+)?(?:themes|color\s+scheme\s+jewels)\b"
    for match in re.finditer(pattern, text, re.IGNORECASE):
        found = int(match.group(1))
        if found != expected_themes:
            errors.append(f"{label}: mentions '{match.group(0)}' but src/theme.rs defines {expected_themes} themes")


def _check_alt_versions(text: str, label: str, tag: str, errors: list[str]) -> None:
    patterns = (
        r'alt="([^"]*\bv\d+\.\d+\.\d+\b[^"]*)"',
        r'<meta\b[^>]*\b(?:property|name)="(?:og|twitter):image:alt"[^>]*\bcontent="([^"]*\bv\d+\.\d+\.\d+\b[^"]*)"',
        r'<meta\b[^>]*\bcontent="([^"]*\bv\d+\.\d+\.\d+\b[^"]*)"[^>]*\b(?:property|name)="(?:og|twitter):image:alt"',
        r"!\[([^\]]*\bv\d+\.\d+\.\d+\b[^\]]*)\]",
    )
    for pat in patterns:
        for m in re.finditer(pat, text, re.IGNORECASE):
            alt_text = m.group(1)
            for ver_hit in re.findall(r"v\d+\.\d+\.\d+", alt_text):
                if ver_hit != tag:
                    errors.append(f"{label}: stale UI screenshot alt version '{ver_hit}' in alt=\"{alt_text}\"")


def _sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        while chunk := fh.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def _check_release_url_versions(
    text: str, label: str, tag: str, errors: list[str], mac_tag: str | None = None,
) -> None:
    mac_tag = mac_tag or tag
    for m in re.finditer(r"releases/(tag|download)/(v\d+\.\d+\.\d+)", text, re.IGNORECASE):
        # Classify each link independently, even when both downloads share a line.
        suffix = text[m.end():]
        md = re.search(r"\[([^\]\n]+)\]\([^\s()]*$", text[:m.start()])
        html = re.match(r"""[^"'\s]*["'][^>]*>(.*?)</a>""", suffix, re.I | re.S)
        caption = md.group(1) if md else re.sub(r"<[^>]+>", "", html.group(1)) if html else ""
        mac_label = bool(re.search(r"\bmac(?:OS)?\b", caption, re.I))
        win_label = bool(re.search(r"\bWindows\b", caption, re.I))
        mac = mac_label
        if m.group(1).lower() == "download":
            mac = bool(re.match(r"/Draftr-v\d+\.\d+\.\d+-macos-arm64\.dmg\b", suffix, re.I))
            if (mac and win_label) or (not mac and mac_label):
                errors.append(f"{label}: wrong platform for download '{caption}'")
        expected = mac_tag if mac else tag
        if any(v != expected for v in re.findall(r"\bv\d+\.\d+\.\d+\b", caption)):
            errors.append(f"{label}: stale release link text '{caption}' (expected {expected})")
        if m.group(2) != expected:
            errors.append(f"{label}: stale release URL tag '{m.group(2)}' (expected {expected})")
    for m in re.finditer(r"\bDraftr-(v\d+\.\d+\.\d+)-(windows-x64\.zip|macos-arm64\.dmg)\b", text, re.I):
        expected = mac_tag if m.group(2).lower().endswith(".dmg") else tag
        if m.group(1) != expected:
            errors.append(f"{label}: stale release artifact filename tag '{m.group(1)}' (expected {expected})")
    for m in re.finditer(r"Draftr\s*\(`?(v\d+\.\d+\.\d+)`?\)", text):
        found = m.group(1)
        if found != tag:
            errors.append(f"{label}: stale comparison header version '{found}' (expected {tag})")


def _check_component_sizes(text: str, label: str, dist_metrics: DistMetrics, errors: list[str]) -> None:
    for field_name, val in (
        ("speech model size", dist_metrics.model_mb_1dp),
        ("desktop app size", dist_metrics.exe_mb_1dp),
        ("CLI size", dist_metrics.cli_mb_1dp),
    ):
        if val is not None and f"{val} MB" not in text:
            errors.append(f"{label}: missing {field_name} '{val} MB'")


def _check_cargo_metadata(cargo_path: pathlib.Path, errors: list[str]) -> None:
    try:
        parsed = tomllib.loads(cargo_path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as exc:
        errors.append(f"Cargo.toml: invalid TOML ({exc})")
        return
    pkg = parsed.get("package")
    if not isinstance(pkg, dict):
        return

    desc = pkg.get("description")
    if isinstance(desc, str):
        if not re.search(r"\bwindows\b", desc, re.IGNORECASE) or not _MAC_WORD_RE.search(desc):
            errors.append("Cargo.toml: description must mention both Windows and macOS")

    keywords = pkg.get("keywords")
    if isinstance(keywords, list):
        items = [item for item in keywords if isinstance(item, str)]
        if len(items) > 5:
            errors.append(f"Cargo.toml: keywords has {len(items)} entries (Cargo maximum is 5)")
        lower_items = {item.lower() for item in items}
        if "windows" not in lower_items or "macos" not in lower_items:
            errors.append("Cargo.toml: keywords must include both 'windows' and 'macos'")


def _check_og_image_alt(index_html: str, errors: list[str]) -> None:
    for meta_m in re.finditer(r"<meta\b[^>]*>", index_html, re.IGNORECASE):
        tag_html = meta_m.group(0)
        is_og = re.search(r"""\bproperty\s*=\s*(?:"og:image:alt"|'og:image:alt')""", tag_html, re.IGNORECASE)
        is_tw = re.search(r"""\bname\s*=\s*(?:"twitter:image:alt"|'twitter:image:alt')""", tag_html, re.IGNORECASE)
        if not is_og and not is_tw:
            continue
        content_m = re.search(r"""\bcontent\s*=\s*(?:"([^"]*)"|'([^']*)')""", tag_html, re.IGNORECASE)
        if content_m:
            alt = content_m.group(1) if content_m.group(1) is not None else (content_m.group(2) or "")
            if re.search(r"\bwindows\b", alt, re.IGNORECASE) and not _MAC_WORD_RE.search(alt):
                attr_name = "og:image:alt" if is_og else "twitter:image:alt"
                errors.append(f"gh-pages/index.html: {attr_name} mentions Windows without Mac/macOS")


def _check_indexnow_key_files(pages_root: pathlib.Path, errors: list[str]) -> None:
    for path in sorted(pages_root.glob("*.txt")):
        if not path.is_file() or not _INDEXNOW_KEY_RE.fullmatch(path.stem):
            continue
        body = path.read_text(encoding="utf-8", errors="replace").strip()
        if body != path.stem:
            errors.append(f"gh-pages/{path.name}: IndexNow key file contents do not match filename")


def verify_surfaces(
    main_root: pathlib.Path,
    pages_root: pathlib.Path | None = None,
    dist_dir: pathlib.Path | None = None,
    dist_metrics: DistMetrics | None = None,
    *, mac_version: str | None = None,
) -> list[str]:
    errors: list[str] = []
    version = parse_cargo_version(main_root)
    _check_cargo_metadata(main_root / "Cargo.toml", errors)
    tag = f"v{version}"
    if mac_version is not None and not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", mac_version):
        return ["Invalid macOS version. Use major.minor.patch."]
    mac_tag = f"v{mac_version}" if mac_version else tag
    expected_themes = parse_theme_count(main_root)
    rn_version, _, _ = parse_latest_release_entry(main_root)
    if rn_version != version:
        errors.append(f"src/release_notes.rs: first RELEASES entry is {rn_version}, expected {version}")

    if dist_metrics is None and dist_dir is not None:
        dist_metrics = inspect_dist_metrics(dist_dir, version)

    # 1. README.md
    readme_path = main_root / "README.md"
    readme = readme_path.read_text(encoding="utf-8")
    if f"[{tag}](https://github.com/Sczitzo/Draftr/releases/tag/{tag})" not in readme:
        errors.append(f"README.md: missing current release link for {tag}")
    if f"Draftr-{mac_tag}-macos-arm64.dmg" not in readme:
        errors.append(f"README.md: missing current macOS DMG reference 'Draftr-{mac_tag}-macos-arm64.dmg'")
    _check_release_url_versions(readme, "README.md", tag, errors, mac_tag)
    if f"Inside the {tag} Windows ZIP" not in readme:
        errors.append(f"README.md: download table header does not reference {tag}")
    for m in re.finditer(r"(?:Refreshed\s+|screenshots from Draftr\s+`?)(v\d+\.\d+\.\d+)`?", readme):
        if m.group(1) != tag:
            errors.append(f"README.md: stale screenshot label '{m.group(0)}' (expected {tag})")
    _check_alt_versions(readme, "README.md", tag, errors)
    if "assets/whats-new/drag-only.png" in readme:
        errors.append("README.md: still references legacy v1.20.1 Lantern asset 'assets/whats-new/drag-only.png'")
    if TACO_DONATION_ID not in readme:
        errors.append(f"README.md: missing voluntary support link ({TACO_DONATION_ID})")
    _check_theme_counts(readme_path, "README.md", expected_themes, errors)
    _check_local_media_files(main_root, main_root, "README.md", _find_relative_refs_markdown(readme), errors)
    for m in re.finditer(r"1-Step Verify & Run\s*\(`?(v\d+\.\d+\.\d+)`?\)", readme):
        if m.group(1) != tag:
            errors.append(f"README.md: stale quickstart heading version '{m.group(0)}' (expected {tag})")
    win_qs = re.search(
        r"""Get-FileHash\b[^\r\n]*-Algorithm\s+SHA256[^\r\n]*-ne\s+["']([0-9a-fA-F]{64})["']""",
        readme,
    )
    if not win_qs:
        errors.append("README.md: missing Windows SHA-256 quickstart verification command")
    mac_qs = re.search(
        rf"""["']([0-9a-fA-F]{{64}})(?:  | \*)(?:\$dmg|[^\r\n"']*Draftr-{re.escape(mac_tag)}-macos-arm64\.dmg)["']\s*\|\s*shasum\s+-a\s+256""",
        readme,
    )
    if not mac_qs:
        errors.append(f"README.md: missing macOS SHA-256 quickstart verification command for {mac_tag}")
    if dist_dir is not None:
        win_zip_file = dist_dir / f"Draftr-{tag}-windows-x64.zip"
        if win_qs and win_zip_file.is_file():
            actual_win_sha = _sha256_file(win_zip_file)
            if win_qs.group(1).lower() != actual_win_sha.lower():
                errors.append(
                    f"README.md: Windows quickstart SHA-256 '{win_qs.group(1)}' does not match dist ZIP '{actual_win_sha}'"
                )
        mac_dmg_file = dist_dir / f"Draftr-{mac_tag}-macos-arm64.dmg"
        if mac_qs and mac_dmg_file.is_file():
            actual_mac_sha = _sha256_file(mac_dmg_file)
            if mac_qs.group(1).lower() != actual_mac_sha.lower():
                errors.append(
                    f"README.md: macOS quickstart SHA-256 '{mac_qs.group(1)}' does not match dist DMG '{actual_mac_sha}'"
                )

    # 2. CHANGELOG.md
    changelog = (main_root / "CHANGELOG.md").read_text(encoding="utf-8")
    if f"## [{version}]" not in changelog:
        errors.append(f"CHANGELOG.md: missing section heading '## [{version}]'")

    # 3. SECURITY.md
    security = (main_root / "SECURITY.md").read_text(encoding="utf-8")
    if f"[{tag}]" not in security or f"| `{version}` |" not in security:
        errors.append(f"SECURITY.md: current supported version does not match {version}")
    if f"| `< {version}` |" not in security and "| `< " in security:
        errors.append(f"SECURITY.md: unsupported version table row does not match '< {version}'")
    for m in re.finditer(r"git checkout\s+(v\d+\.\d+\.\d+)", security):
        expected = mac_tag if security[:m.start()].endswith("Mac `") else tag
        if m.group(1) != expected:
            errors.append(f"SECURITY.md: stale build-from-source tag '{m.group(0)}' (expected {expected})")
    if re.search(r"Settings\s*(?:→|->)\s*System\b", security):
        errors.append(
            "SECURITY.md: references retired 'Settings -> System' menu path (use 'App Preferences -> System & Connections')"
        )
    _check_release_url_versions(security, "SECURITY.md", tag, errors, mac_tag)

    # 3b. GitHub Issue Templates (when present)
    tmpl_dir = main_root / ".github" / "ISSUE_TEMPLATE"
    if tmpl_dir.is_dir():
        bug_path = tmpl_dir / "bug_report.yml"
        if not bug_path.is_file():
            errors.append(".github/ISSUE_TEMPLATE/bug_report.yml: file missing")
        else:
            bug_text = bug_path.read_text(encoding="utf-8")
            if "macOS" not in bug_text:
                errors.append(".github/ISSUE_TEMPLATE/bug_report.yml: missing macOS platform guidance")
            if re.search(r"Settings\s*(?:→|->)\s*System\b", bug_text):
                errors.append(".github/ISSUE_TEMPLATE/bug_report.yml: references retired 'Settings -> System' menu path")
            bug_placeholders = re.findall(r"^\s*placeholder:\s*['\"]?(v\d+\.\d+\.\d+)['\"]?\s*$", bug_text, re.MULTILINE)
            if not bug_placeholders:
                errors.append(".github/ISSUE_TEMPLATE/bug_report.yml: missing version placeholder")
            for ph in bug_placeholders:
                if ph != tag:
                    errors.append(f".github/ISSUE_TEMPLATE/bug_report.yml: stale version placeholder '{ph}' (expected {tag})")
        feat_path = tmpl_dir / "feature_request.yml"
        if not feat_path.is_file():
            errors.append(".github/ISSUE_TEMPLATE/feature_request.yml: file missing")
        else:
            feat_text = feat_path.read_text(encoding="utf-8")
            feat_placeholders = re.findall(r"^\s*placeholder:\s*['\"]?(v\d+\.\d+\.\d+)['\"]?\s*$", feat_text, re.MULTILINE)
            if not feat_placeholders:
                errors.append(".github/ISSUE_TEMPLATE/feature_request.yml: missing version placeholder")
            for ph in feat_placeholders:
                if ph != tag:
                    errors.append(f".github/ISSUE_TEMPLATE/feature_request.yml: stale version placeholder '{ph}' (expected {tag})")
        cfg_path = tmpl_dir / "config.yml"
        if not cfg_path.is_file():
            errors.append(".github/ISSUE_TEMPLATE/config.yml: file missing")
        else:
            cfg_text = cfg_path.read_text(encoding="utf-8")
            if "https://github.com/Sczitzo/draftr/security/advisories/new" not in cfg_text:
                errors.append(
                    ".github/ISSUE_TEMPLATE/config.yml: missing private security advisory link 'https://github.com/Sczitzo/draftr/security/advisories/new'"
                )

    # 4. llms.txt
    llms_path = main_root / "llms.txt"
    llms = llms_path.read_text(encoding="utf-8")
    if f"Draftr {tag}" not in llms or f"Draftr-{tag}-windows-x64.zip" not in llms:
        errors.append(f"llms.txt: missing current release {tag} references")
    if f"Draftr-{mac_tag}-macos-arm64.dmg" not in llms:
        errors.append(f"llms.txt: missing current macOS DMG reference 'Draftr-{mac_tag}-macos-arm64.dmg'")
    _check_release_url_versions(llms, "llms.txt", tag, errors, mac_tag)
    _check_theme_counts(llms_path, "llms.txt", expected_themes, errors)

    # 5. AGENTS.md
    agents_path = main_root / "AGENTS.md"
    if agents_path.is_file():
        _check_theme_counts(agents_path, "AGENTS.md", expected_themes, errors)

    # 6. Dist size & count parity on main docs
    if dist_metrics is not None:
        zip_str = f"{dist_metrics.zip_mb} MB"
        ext_str = f"{dist_metrics.extracted_mb} MB"
        ext_1dp = f"{dist_metrics.extracted_mb_1dp} MB"
        files_str = f"{dist_metrics.file_count} files"
        for label, text in (("README.md", readme), ("llms.txt", llms)):
            if zip_str not in text:
                errors.append(f"{label}: missing ZIP size '{zip_str}'")
            if ext_str not in text and ext_1dp not in text:
                errors.append(f"{label}: missing extracted size '{ext_str}' / '{ext_1dp}'")
            if files_str not in text:
                errors.append(f"{label}: missing extracted file count '{files_str}'")
            _check_component_sizes(text, label, dist_metrics, errors)

    # 7. Optional gh-pages verification
    if pages_root is not None:
        index_path = pages_root / "index.html"
        index_html = index_path.read_text(encoding="utf-8")
        if f'"softwareVersion": "{version}"' not in index_html:
            errors.append(f"gh-pages/index.html: JSON-LD softwareVersion is not {version}")
        if f"Draftr-{tag}-windows-x64.zip" not in index_html:
            errors.append(f"gh-pages/index.html: downloadUrl does not reference {tag}")
        if f"Draftr-{mac_tag}-macos-arm64.dmg" not in index_html:
            errors.append(f"gh-pages/index.html: missing current macOS DMG reference 'Draftr-{mac_tag}-macos-arm64.dmg'")
        if f"releases/tag/{tag}" not in index_html:
            errors.append(f"gh-pages/index.html: missing release tag link for {tag}")
        _check_release_url_versions(index_html, "gh-pages/index.html", tag, errors, mac_tag)
        if "The review did not cover" in index_html and f"The review did not cover {tag}." not in index_html:
            errors.append(f"gh-pages/index.html: Defender review caveat does not reference {tag}")
        if TACO_DONATION_ID not in index_html:
            errors.append(f"gh-pages/index.html: missing voluntary support link ({TACO_DONATION_ID})")
        if "lantern-v1.20.1.png" in index_html or "earlier v1.20.1 recording Lantern" in index_html:
            errors.append("gh-pages/index.html: still references stale lantern-v1.20.1.png")
        _check_alt_versions(index_html, "gh-pages/index.html", tag, errors)
        _check_og_image_alt(index_html, errors)
        _check_indexnow_key_files(pages_root, errors)
        _check_theme_counts(index_path, "gh-pages/index.html", expected_themes, errors)
        if dist_metrics is not None:
            zip_str = f"{dist_metrics.zip_mb} MB"
            ext_str = f"{dist_metrics.extracted_mb} MB"
            files_str = f"{dist_metrics.file_count} files"
            if zip_str not in index_html:
                errors.append(f"gh-pages/index.html: missing ZIP size '{zip_str}'")
            if ext_str not in index_html:
                errors.append(f"gh-pages/index.html: missing extracted size '{ext_str}'")
            if files_str not in index_html:
                errors.append(f"gh-pages/index.html: missing extracted file count '{files_str}'")
            _check_component_sizes(index_html, "gh-pages/index.html", dist_metrics, errors)
        _check_local_media_files(pages_root, pages_root, "gh-pages/index.html", _find_relative_media_html(index_html), errors)

        og_card_path = pages_root / "og-card.png"
        if not og_card_path.is_file():
            errors.append("gh-pages/og-card.png: file missing")
        else:
            try:
                og_dims = read_png_dimensions(og_card_path)
                if og_dims != (1280, 640):
                    errors.append(f"gh-pages/og-card.png: expected 1280x640, found {og_dims[0]}x{og_dims[1]}")
            except ValueError as exc:
                errors.append(f"gh-pages/og-card.png: invalid PNG ({exc})")

        faq_path = pages_root / "faq.html"
        if not faq_path.is_file():
            errors.append("gh-pages/faq.html: file missing")
        else:
            faq_html = faq_path.read_text(encoding="utf-8")
            if f'"softwareVersion": "{version}"' not in faq_html:
                errors.append(f"gh-pages/faq.html: JSON-LD softwareVersion is not {version}")
            if f"Draftr-{tag}-windows-x64.zip" not in faq_html:
                errors.append(f"gh-pages/faq.html: downloadUrl does not reference {tag}")
            if f"Draftr-{mac_tag}-macos-arm64.dmg" not in faq_html:
                errors.append(f"gh-pages/faq.html: missing current macOS DMG reference 'Draftr-{mac_tag}-macos-arm64.dmg'")
            if f"releases/tag/{tag}" not in faq_html:
                errors.append(f"gh-pages/faq.html: missing release tag link for {tag}")
            _check_release_url_versions(faq_html, "gh-pages/faq.html", tag, errors, mac_tag)
            _check_alt_versions(faq_html, "gh-pages/faq.html", tag, errors)
            _check_theme_counts(faq_path, "gh-pages/faq.html", expected_themes, errors)
            if dist_metrics is not None:
                zip_str = f"{dist_metrics.zip_mb} MB"
                ext_str = f"{dist_metrics.extracted_mb} MB"
                ext_1dp = f"{dist_metrics.extracted_mb_1dp} MB"
                files_str = f"{dist_metrics.file_count} files"
                if zip_str not in faq_html:
                    errors.append(f"gh-pages/faq.html: missing ZIP size '{zip_str}'")
                if ext_str not in faq_html and ext_1dp not in faq_html:
                    errors.append(f"gh-pages/faq.html: missing extracted size '{ext_str}' / '{ext_1dp}'")
                if files_str not in faq_html:
                    errors.append(f"gh-pages/faq.html: missing extracted file count '{files_str}'")
                _check_component_sizes(faq_html, "gh-pages/faq.html", dist_metrics, errors)
            _check_local_media_files(pages_root, pages_root, "gh-pages/faq.html", _find_relative_media_html(faq_html), errors)

        about_path = pages_root / "about.html"
        if not about_path.is_file():
            errors.append("gh-pages/about.html: file missing")
        else:
            about_html = about_path.read_text(encoding="utf-8")
            if f"Draftr {tag}" not in about_html:
                errors.append(f"gh-pages/about.html: missing current release reference 'Draftr {tag}'")
            if f"releases/tag/{tag}" not in about_html:
                errors.append(f"gh-pages/about.html: missing release tag link for {tag}")
            _check_release_url_versions(about_html, "gh-pages/about.html", tag, errors, mac_tag)
            _check_alt_versions(about_html, "gh-pages/about.html", tag, errors)
            _check_local_media_files(pages_root, pages_root, "gh-pages/about.html", _find_relative_media_html(about_html), errors)

        pages_llms_path = pages_root / "llms.txt"
        if not pages_llms_path.is_file():
            errors.append("gh-pages/llms.txt: file missing")
        elif pages_llms_path.read_text(encoding="utf-8") != llms:
            errors.append("gh-pages/llms.txt: differs from main/llms.txt")

        guides_dir = pages_root / "guides"
        if guides_dir.is_dir():
            for guide_file in sorted(guides_dir.glob("*.html")):
                g_text = guide_file.read_text(encoding="utf-8")
                g_label = f"gh-pages/guides/{guide_file.name}"
                if f"releases/tag/{tag}" not in g_text or f"Draftr {tag}" not in g_text:
                    errors.append(f"{g_label}: missing current release notice for {tag}")
                _check_release_url_versions(g_text, g_label, tag, errors, mac_tag)
                _check_alt_versions(g_text, g_label, tag, errors)
                if dist_metrics is not None:
                    if f"{dist_metrics.zip_mb} MB" not in g_text:
                        errors.append(f"{g_label}: missing current ZIP size '{dist_metrics.zip_mb} MB'")
                    if f"{dist_metrics.extracted_mb} MB" not in g_text:
                        errors.append(f"{g_label}: missing current extracted size '{dist_metrics.extracted_mb} MB'")
                _check_local_media_files(guide_file.parent, pages_root, g_label, _find_relative_media_html(g_text), errors)

        sitemap_path = pages_root / "sitemap.xml"
        if not sitemap_path.is_file():
            errors.append("gh-pages/sitemap.xml: file missing")
        else:
            sm_text = sitemap_path.read_text(encoding="utf-8")
            if not re.search(r"<lastmod>\d{4}-\d{2}-\d{2}</lastmod>", sm_text):
                errors.append("gh-pages/sitemap.xml: missing valid <lastmod> date")

    return errors


def _resolve_ffmpeg(explicit: pathlib.Path | None) -> pathlib.Path:
    if explicit is not None:
        return explicit.resolve(strict=True)
    found = shutil.which("ffmpeg")
    if found:
        return pathlib.Path(found)
    if DEFAULT_FFMPEG.is_file():
        return DEFAULT_FFMPEG
    raise FileNotFoundError("ffmpeg not found on PATH or at C:\\Apps\\FFmpeg\\bin\\ffmpeg.exe")


@contextmanager
def _park_windows_cursor():
    """Temporarily move cursor to (0, 0) on Windows so captures have no stray hover tooltips."""
    if sys.platform != "win32":
        yield
        return

    class _Point(ctypes.Structure):
        _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]

    user32 = ctypes.windll.user32
    orig = _Point()
    saved = bool(user32.GetCursorPos(ctypes.byref(orig)))
    try:
        user32.SetCursorPos(0, 0)
        yield
    finally:
        if saved:
            user32.SetCursorPos(orig.x, orig.y)


def _encode_webp(
    ffmpeg: pathlib.Path,
    src_png: pathlib.Path,
    dst_webp: pathlib.Path,
    crop: str | None = None,
) -> int:
    cmd = [str(ffmpeg), "-hide_banner", "-loglevel", "error", "-y", "-i", str(src_png)]
    if crop:
        cmd.extend(["-vf", f"crop={crop}"])
    cmd.extend(["-c:v", "libwebp", "-lossless", "0", "-q:v", "85", str(dst_webp)])
    subprocess.run(cmd, check=True, timeout=30)
    return validate_webp(dst_webp)


def _scale_png(ffmpeg: pathlib.Path, src_png: pathlib.Path, dst_png: pathlib.Path, width: int = 1280) -> tuple[int, int]:
    subprocess.run(
        [
            str(ffmpeg),
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-i",
            str(src_png),
            "-vf",
            f"scale={width}:-2",
            str(dst_png),
        ],
        check=True,
        timeout=30,
    )
    return read_png_dimensions(dst_png)


def _render_og_card(repo_root: pathlib.Path, dictation_png: pathlib.Path, output_path: pathlib.Path) -> tuple[int, int]:
    ps_script = repo_root / "tools" / "render_og_card.ps1"
    icon_path = repo_root / "assets" / "draftr-icon.png"
    font_path = repo_root / "assets" / "fonts" / "Sora-SemiBold.ttf"
    subprocess.run(
        [
            "powershell",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            str(ps_script),
            "-OutputPath",
            str(output_path),
            "-IconPath",
            str(icon_path),
            "-FontPath",
            str(font_path),
            "-ScreenshotPath",
            str(dictation_png),
        ],
        check=True,
        timeout=45,
    )
    return read_png_dimensions(output_path)


def _run_capture_batch(
    exe: pathlib.Path,
    captures: tuple[tuple[str, tuple[str, ...]], ...],
    dest_dir: pathlib.Path,
    crops: dict[str, tuple[float, float, float, float]] | None = None,
    make_pages_variants: bool = False,
    repo_root: pathlib.Path | None = None,
    ffmpeg_path: pathlib.Path | None = None,
) -> list[tuple[str, str]]:
    dest_dir.mkdir(parents=True, exist_ok=True)
    results: list[tuple[str, str]] = []
    needs_ffmpeg = make_pages_variants or any(name.endswith(".webp") for name, _ in captures)
    ffmpeg = _resolve_ffmpeg(ffmpeg_path) if needs_ffmpeg else None
    crop_map = crops or {}

    with _park_windows_cursor(), tempfile.TemporaryDirectory(prefix="draftr-screens-") as tmp:
        tmp_dir = pathlib.Path(tmp)
        for filename, arg_template in captures:
            stem = pathlib.Path(filename).stem
            raw_png = tmp_dir / f"{stem}.raw.png"
            cmd = [str(exe), *(a.format(out=str(raw_png)) for a in arg_template)]
            subprocess.run(cmd, check=True, timeout=45)
            w, h = read_png_dimensions(raw_png)

            if filename.endswith(".webp"):
                assert ffmpeg is not None
                webp_tmp = tmp_dir / filename
                crop_str = resolve_crop_pixels(crop_map[filename], w, h) if filename in crop_map else None
                size = _encode_webp(ffmpeg, raw_png, webp_tmp, crop=crop_str)
                shutil.copy2(webp_tmp, dest_dir / filename)
                results.append((filename, f"{size} bytes"))
            elif make_pages_variants and filename != "lantern.png":
                assert ffmpeg is not None
                webp_name = f"{stem}.webp"
                webp_tmp = tmp_dir / webp_name
                size = _encode_webp(ffmpeg, raw_png, webp_tmp)
                shutil.copy2(webp_tmp, dest_dir / webp_name)
                results.append((webp_name, f"{size} bytes"))

                scaled_tmp = tmp_dir / filename
                sw, sh = _scale_png(ffmpeg, raw_png, scaled_tmp, width=1280)
                shutil.copy2(scaled_tmp, dest_dir / filename)
                results.append((filename, f"{sw}x{sh}"))
            else:
                shutil.copy2(raw_png, dest_dir / filename)
                results.append((filename, f"{w}x{h}"))

        if make_pages_variants and repo_root is not None:
            dictation_raw = tmp_dir / "dictation.raw.png"
            if dictation_raw.is_file():
                og_out = dest_dir.parent / "og-card.png"
                ow, oh = _render_og_card(repo_root, dictation_raw, og_out)
                results.append(("../og-card.png", f"{ow}x{oh}"))
    return results


def build_reddit_brief(
    main_root: pathlib.Path,
    dist_dir: pathlib.Path | None = None,
    dist_metrics: DistMetrics | None = None,
) -> str:
    version = parse_cargo_version(main_root)
    _, summary, highlights = parse_latest_release_entry(main_root)
    if dist_metrics is None and dist_dir is not None:
        dist_metrics = inspect_dist_metrics(dist_dir, version)

    update_mb = 30
    if dist_metrics and dist_metrics.exe_mb_1dp and dist_metrics.cli_mb_1dp:
        update_mb = round(float(dist_metrics.exe_mb_1dp) + float(dist_metrics.cli_mb_1dp))

    lines = [
        f"# Draftr v{version} Reddit Update Brief (Draft Only — Require Owner Approval)",
        "",
        "## Verified Current Specs",
        f"- Release: `v{version}` (`https://github.com/Sczitzo/Draftr/releases/tag/v{version}`)",
        "- Website: `https://sczitzo.github.io/Draftr/`",
    ]
    if dist_metrics is not None:
        lines.append(
            f"- Download: **{dist_metrics.zip_mb} MB** Windows x64 ZIP · **{dist_metrics.extracted_mb} MB** extracted "
            f"({dist_metrics.file_count} files)"
        )
        if dist_metrics.model_mb_1dp:
            lines.append(f"- Bundled offline CPU English speech model: **{dist_metrics.model_mb_1dp} MB** (no dedicated GPU needed)")
    lines.append(f"- In-app updates: **~{update_mb} MB** executables only (reuses your local English speech model)")
    lines.extend(["", "## Latest Release Highlights", f"- Summary: {summary}"])
    for title, detail in highlights:
        lines.append(f"- **{title}:** {detail}")

    feedback_path = main_root / ".ai-context" / "REDDIT-FEEDBACK.md"
    if feedback_path.is_file():
        fb = feedback_path.read_text(encoding="utf-8")
        watched = re.findall(r"-\s+\[(r/[^\]]+)\]\((https://www\.reddit\.com/[^)]+)\)\s+·\s+`([^`]+)`", fb)
        if watched:
            lines.extend(["", "## Watched Reddit Posts (Show Verbatim Before + After & Wait for Owner 'yes')"])
            for sub, url, pid in watched:
                lines.append(f"- {sub} (`{pid}`): {url}")
    return "\n".join(lines) + "\n"


def discover_indexnow_key(pages_root: pathlib.Path, explicit_key: str | None = None) -> str:
    if explicit_key is not None:
        key = explicit_key.strip()
        if not _INDEXNOW_KEY_RE.fullmatch(key):
            raise ValueError(f"Invalid IndexNow key '{key}': expected 32 lowercase hex characters")
        key_file = pages_root / f"{key}.txt"
        if not key_file.is_file():
            raise ValueError(f"IndexNow key file missing: {key_file}")
        if key_file.read_text(encoding="utf-8", errors="replace").strip() != key:
            raise ValueError(f"IndexNow key file contents do not match key: {key_file}")
        return key

    matches = [
        p for p in sorted(pages_root.glob("*.txt"))
        if p.is_file() and _INDEXNOW_KEY_RE.fullmatch(p.stem)
    ]
    if not matches:
        raise ValueError(f"No 32-hex IndexNow key .txt file found in {pages_root}")
    if len(matches) > 1:
        names = ", ".join(p.name for p in matches)
        raise ValueError(f"Multiple IndexNow key files found in {pages_root} ({names}); pass --key")
    key_file = matches[0]
    key = key_file.stem
    if key_file.read_text(encoding="utf-8", errors="replace").strip() != key:
        raise ValueError(f"IndexNow key file contents do not match filename: {key_file}")
    return key


def collect_indexnow_urls(pages_root: pathlib.Path) -> list[str]:
    sitemap_path = pages_root / "sitemap.xml"
    if not sitemap_path.is_file():
        raise ValueError(f"Missing sitemap.xml in {pages_root}")
    try:
        root = ET.fromstring(sitemap_path.read_text(encoding="utf-8"))
    except ET.ParseError as exc:
        raise ValueError(f"Invalid sitemap.xml in {pages_root}: {exc}") from exc

    prefix_slash = f"{INDEXNOW_SITE_PREFIX}/"
    raw_urls: list[str] = []
    for elem in root.iter():
        if elem.tag in _SITEMAP_LOC_TAGS:
            text = (elem.text or "").strip()
            if text:
                raw_urls.append(text)
    if not raw_urls:
        raise ValueError(f"sitemap.xml in {pages_root} contains no <loc> URLs")
    raw_urls.append(f"{INDEXNOW_SITE_PREFIX}/llms.txt")
    raw_urls.append(f"{INDEXNOW_SITE_PREFIX}/sitemap.xml")

    urls: list[str] = []
    seen: set[str] = set()
    for url in raw_urls:
        if (
            not url.startswith(prefix_slash)
            or any(ch.isspace() for ch in url)
            or "\\" in url
            or ".." in url
        ):
            raise ValueError(f"Refusing IndexNow URL outside '{prefix_slash}': {url}")
        if url not in seen:
            seen.add(url)
            urls.append(url)
    return urls


class _NoRedirectHandler(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise urllib.error.HTTPError(req.full_url, code, f"Refused redirect to {newurl}", headers, fp)


def _no_redirect_opener() -> urllib.request.OpenerDirector:
    return urllib.request.build_opener(_NoRedirectHandler())


def _default_http_get(url: str, no_cache: bool = False) -> tuple[int, str]:
    headers = {"User-Agent": _INDEXNOW_USER_AGENT}
    if no_cache:
        headers["Cache-Control"] = "no-cache"
        headers["Pragma"] = "no-cache"
    req = urllib.request.Request(url, headers=headers, method="GET")
    opener = _no_redirect_opener()
    try:
        with opener.open(req, timeout=10) as resp:
            return resp.getcode(), resp.read(_INDEXNOW_MAX_BODY_BYTES).decode("utf-8", errors="replace")
    except urllib.error.HTTPError as err:
        with err:
            return err.code, err.read(_INDEXNOW_MAX_BODY_BYTES).decode("utf-8", errors="replace")


def _default_http_post(url: str, payload: dict[str, object]) -> tuple[int, str]:
    raw = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=raw,
        headers={
            "Content-Type": "application/json; charset=utf-8",
            "User-Agent": _INDEXNOW_USER_AGENT,
        },
        method="POST",
    )
    opener = _no_redirect_opener()
    try:
        with opener.open(req, timeout=15) as resp:
            return resp.getcode(), resp.read(_INDEXNOW_MAX_BODY_BYTES).decode("utf-8", errors="replace")
    except urllib.error.HTTPError as err:
        with err:
            return err.code, err.read(_INDEXNOW_MAX_BODY_BYTES).decode("utf-8", errors="replace")


def submit_indexnow(
    pages_root: pathlib.Path,
    *,
    key: str | None = None,
    dry_run: bool = False,
    max_key_attempts: int = 30,
    poll_interval_s: float = 5.0,
    http_get: Callable[[str, bool], tuple[int, str]] = _default_http_get,
    http_post: Callable[[str, dict[str, object]], tuple[int, str]] = _default_http_post,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> dict[str, object]:
    resolved_key = discover_indexnow_key(pages_root, explicit_key=key)
    urls = collect_indexnow_urls(pages_root)
    key_url = f"{INDEXNOW_SITE_PREFIX}/{resolved_key}.txt"
    payload: dict[str, object] = {
        "host": INDEXNOW_HOST,
        "key": resolved_key,
        "keyLocation": key_url,
        "urlList": urls,
    }
    if dry_run:
        return {"dry_run": True, "payload": payload}

    attempts = max(1, max_key_attempts)
    key_live = False
    last_key_detail = "no response"
    for attempt in range(1, attempts + 1):
        try:
            status, body = http_get(key_url, True)
            if status == 200 and body.strip() == resolved_key:
                key_live = True
                break
            if status == 200:
                last_key_detail = "HTTP 200 body mismatch"
            else:
                last_key_detail = f"HTTP {status}"
        except (urllib.error.URLError, TimeoutError, OSError) as exc:
            last_key_detail = str(exc)
        if attempt < attempts:
            sleep_fn(poll_interval_s)
    if not key_live:
        raise ValueError(f"Live IndexNow key check failed for {key_url} (last: {last_key_detail})")

    for url in urls:
        url_ok = False
        last_url_detail = "no response"
        for attempt in range(1, attempts + 1):
            try:
                status, _ = http_get(url, True)
                if status == 200:
                    url_ok = True
                    break
                last_url_detail = f"HTTP {status}"
            except (urllib.error.URLError, TimeoutError, OSError) as exc:
                last_url_detail = str(exc)
            if attempt < attempts:
                sleep_fn(poll_interval_s)
        if not url_ok:
            raise ValueError(f"IndexNow target URL check failed for {url} (last: {last_url_detail})")

    # Single-shot POST only — never auto-retry external POST submissions.
    post_status, post_body = http_post(INDEXNOW_ENDPOINT, payload)
    if post_status not in (200, 202):
        raise ValueError(f"IndexNow submission failed with HTTP {post_status}: {post_body!r}")
    return {"dry_run": False, "status": post_status, "body": post_body, "payload": payload}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_cap = sub.add_parser("capture-screens", help="Regenerate native Draftr screenshots without .profile sidecars")
    p_cap.add_argument("--exe", type=pathlib.Path, default=pathlib.Path("dist/Draftr/Draftr.exe"))
    p_cap.add_argument("--readme-dir", type=pathlib.Path, help="Output folder for README Midnight beacon WebP/PNG captures")
    p_cap.add_argument(
        "--pages-dir",
        type=pathlib.Path,
        help="Output <gh-pages>/images folder for website WebP+PNG captures (writes og-card.png to parent)",
    )
    p_cap.add_argument(
        "--only",
        nargs="+",
        metavar="FILENAME",
        help="Optional subset of capture filenames to regenerate",
    )
    p_cap.add_argument("--ffmpeg", type=pathlib.Path, help="Optional explicit path to ffmpeg.exe")

    p_ver = sub.add_parser("verify", help="Verify release specs, versions, themes, and media across GitHub and gh-pages")
    p_ver.add_argument("--main-root", type=pathlib.Path, default=pathlib.Path("."))
    p_ver.add_argument("--mac-version", help="Separate published Mac version (major.minor.patch). Defaults to Cargo version.")
    p_ver.add_argument("--pages-root", type=pathlib.Path, help="Optional gh-pages worktree path")
    p_ver.add_argument("--dist", type=pathlib.Path, help="Optional dist/ folder containing the packaged ZIP and Draftr/")

    p_red = sub.add_parser("reddit-brief", help="Print verified release facts and watched Reddit posts for owner-approved drafts")
    p_red.add_argument("--main-root", type=pathlib.Path, default=pathlib.Path("."))
    p_red.add_argument("--dist", type=pathlib.Path, help="Optional dist/ folder containing the packaged ZIP and Draftr/")

    p_idx = sub.add_parser("indexnow", help="Verify the live gh-pages IndexNow key and submit sitemap URLs + llms.txt")
    p_idx.add_argument("--pages-root", type=pathlib.Path, required=True, help="gh-pages worktree path")
    p_idx.add_argument("--key", help="Optional explicit 32-hex IndexNow key (auto-discovered by default)")
    p_idx.add_argument("--dry-run", action="store_true", help="Print the IndexNow JSON payload without making network calls")

    args = parser.parse_args(argv)

    if args.command == "capture-screens":
        if not args.readme_dir and not args.pages_dir:
            parser.error("capture-screens requires at least one of --readme-dir or --pages-dir")
        exe = args.exe.resolve(strict=True)
        repo_root = pathlib.Path(__file__).resolve().parent.parent
        only_set = set(args.only) if args.only else None
        if only_set is not None:
            valid_names = set()
            if args.readme_dir:
                valid_names.update(name for name, _ in README_CAPTURES)
            if args.pages_dir:
                valid_names.update(name for name, _ in PAGES_CAPTURES)
            unknown = sorted(only_set - valid_names)
            if unknown:
                raise ValueError(f"Unknown --only capture filename(s): {', '.join(unknown)}")
        if args.readme_dir:
            readme_dir = args.readme_dir.resolve()
            readme_batch = (
                tuple(item for item in README_CAPTURES if item[0] in only_set)
                if only_set is not None
                else README_CAPTURES
            )
            if readme_batch:
                captured = _run_capture_batch(
                    exe,
                    readme_batch,
                    readme_dir,
                    crops=README_CROPS,
                    ffmpeg_path=args.ffmpeg,
                )
                print(f"OK: captured {len(captured)} README screenshots into {readme_dir}")
                for name, info in captured:
                    print(f"  {name}: {info}")
        if args.pages_dir:
            pages_dir = validate_pages_images_dir(args.pages_dir)
            pages_batch = (
                tuple(item for item in PAGES_CAPTURES if item[0] in only_set)
                if only_set is not None
                else PAGES_CAPTURES
            )
            if pages_batch:
                captured = _run_capture_batch(
                    exe,
                    pages_batch,
                    pages_dir,
                    make_pages_variants=True,
                    repo_root=repo_root,
                    ffmpeg_path=args.ffmpeg,
                )
                print(f"OK: captured {len(captured)} website images into {pages_dir}")
                for name, info in captured:
                    print(f"  {name}: {info}")
        return 0

    if args.command == "verify":
        main_root = args.main_root.resolve(strict=True)
        pages_root = args.pages_root.resolve(strict=True) if args.pages_root else None
        dist_dir = args.dist.resolve(strict=True) if args.dist else None
        version = parse_cargo_version(main_root)
        errors = verify_surfaces(main_root, pages_root=pages_root, dist_dir=dist_dir, mac_version=args.mac_version)
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
            return 1
        print(f"OK: verified release surfaces for v{version}")
        return 0

    if args.command == "reddit-brief":
        main_root = args.main_root.resolve(strict=True)
        dist_dir = args.dist.resolve(strict=True) if args.dist else None
        print(build_reddit_brief(main_root, dist_dir=dist_dir), end="")
        return 0

    if args.command == "indexnow":
        pages_root = args.pages_root.resolve(strict=True)
        try:
            result = submit_indexnow(pages_root, key=args.key, dry_run=args.dry_run)
        except (ValueError, urllib.error.URLError, TimeoutError, OSError) as exc:
            print(f"FAIL: {exc}", file=sys.stderr)
            return 1
        if result["dry_run"]:
            print(json.dumps(result["payload"], indent=2))
        else:
            print(f"OK: IndexNow accepted {len(result['payload']['urlList'])} URLs (HTTP {result['status']})")
        return 0

    return 2


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        sys.exit(f"ERROR: {exc}")
