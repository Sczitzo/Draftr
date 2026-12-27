"""Temporary: give this copy a made-up version, so the trial can't touch a real release."""
import re
from pathlib import Path

for name in ("Cargo.toml", "Cargo.lock"):
    path = Path(name)
    text = path.read_text(encoding="utf-8")
    text, count = re.subn(r'(name = "draftr"\nversion = ")[^"]+', r"\g<1>0.0.1", text, count=1)
    assert count == 1, name
    path.write_text(text, encoding="utf-8", newline="\n")
path = Path("CHANGELOG.md")
path.write_text(path.read_text(encoding="utf-8").replace("## [1.30.0]", "## [0.0.1]", 1), encoding="utf-8", newline="\n")
