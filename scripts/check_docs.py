#!/usr/bin/env python3
"""Validate the consolidated Markdown documentation structure and local links."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
MAIN_DOCS = (
    "README.md",
    "docs/ARCHITECTURE.md",
    "docs/BUILDING.md",
    "docs/PHYSICAL_DEVICE_TESTING.md",
)
EXPECTED_DOCS_DIR = {
    "docs/ARCHITECTURE.md",
    "docs/BUILDING.md",
    "docs/PHYSICAL_DEVICE_TESTING.md",
}
REQUIRED_PHYSICAL_TERMS = (
    "speaker",
    "wired audio",
    "aaudio",
    "lyrics",
    "usb direct",
    "uac1",
    "uac2",
    "usb dac",
)
REQUIRED_ADB_COMMANDS = (
    "adb devices -l",
    "adb logcat -c",
    "adb logcat -d -v threadtime",
    "dumpsys audio",
    "dumpsys media_session",
    "dumpsys power",
    "dumpsys usb",
)
LINK_RE = re.compile(r"\]\(([^)\s]+)")

def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)

markdown_files = sorted(
    path.relative_to(ROOT).as_posix()
    for path in ROOT.rglob("*.md")
    if ".git" not in path.parts
)
for required in MAIN_DOCS:
    if not (ROOT / required).is_file():
        fail(f"missing main documentation file: {required}")

docs_files = {
    path.relative_to(ROOT).as_posix()
    for path in (ROOT / "docs").glob("*.md")
}
if docs_files != EXPECTED_DOCS_DIR:
    fail(
        "docs/ must contain only the three consolidated references; "
        f"found {sorted(docs_files)}"
    )

broken: list[str] = []
for rel_path in markdown_files:
    source = ROOT / rel_path
    text = source.read_text(encoding="utf-8")
    for match in LINK_RE.finditer(text):
        target = unquote(match.group(1))
        parsed = urlsplit(target)
        if parsed.scheme or target.startswith("#") or not parsed.path:
            continue
        resolved = (source.parent / parsed.path).resolve()
        if not resolved.exists():
            line = text.count("\n", 0, match.start()) + 1
            broken.append(f"{rel_path}:{line}: {target}")
if broken:
    fail("broken local Markdown references:\n" + "\n".join(broken))

readme = (ROOT / "README.md").read_text(encoding="utf-8")
for doc in MAIN_DOCS[1:]:
    if f"]({doc})" not in readme:
        fail(f"README.md does not link to {doc}")

physical = (ROOT / "docs/PHYSICAL_DEVICE_TESTING.md").read_text(encoding="utf-8").lower()
for term in REQUIRED_PHYSICAL_TERMS:
    if term not in physical:
        fail(f"physical testing coverage missing category: {term}")
for command in REQUIRED_ADB_COMMANDS:
    if command.lower() not in physical:
        fail(f"physical testing guide missing ADB capture command: {command}")

building = (ROOT / "docs/BUILDING.md").read_text(encoding="utf-8")
if "51792149383" not in building:
    fail("BUILDING.md is missing the Phase 4 successful CI validation record")

print(
    f"Documentation consistency PASS: {len(markdown_files)} Markdown files, "
    f"{len(docs_files)} consolidated docs, local links valid, "
    "physical categories and ADB capture commands present."
)
