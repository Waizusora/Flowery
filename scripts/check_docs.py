#!/usr/bin/env python3
"""Validate the maintained Markdown documentation structure and local links."""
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
    "docs/PHYSICAL_TEST.md",
    "docs/VALIDATION.md",
)
EXPECTED_DOCS_DIR = set(MAIN_DOCS[1:])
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
    "adb shell dumpsys audio",
    "adb shell dumpsys media_session",
    "adb shell dumpsys power",
    "adb shell dumpsys usb",
)
LINK_RE = re.compile(r"\]\(([^)\s]+)")
OLD_PHYSICAL_PATH = "PHYSICAL_DEVICE_TESTING.md"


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
        fail(f"missing maintained documentation file: {required}")

docs_files = {
    path.relative_to(ROOT).as_posix()
    for path in (ROOT / "docs").glob("*.md")
}
if docs_files != EXPECTED_DOCS_DIR:
    fail(
        "docs/ must contain exactly the four maintained technical guides; "
        f"found {sorted(docs_files)}"
    )

broken: list[str] = []
for rel_path in markdown_files:
    source = ROOT / rel_path
    content = source.read_text(encoding="utf-8")
    if OLD_PHYSICAL_PATH in content:
        fail(f"{rel_path} still references the retired {OLD_PHYSICAL_PATH} path")
    for match in LINK_RE.finditer(content):
        target = unquote(match.group(1))
        parsed = urlsplit(target)
        if parsed.scheme or target.startswith("#") or not parsed.path:
            continue
        resolved = (source.parent / parsed.path).resolve()
        if not resolved.exists():
            line = content.count("\\n", 0, match.start()) + 1
            broken.append(f"{rel_path}:{line}: {target}")
if broken:
    fail("broken local Markdown references:\\n" + "\\n".join(broken))

readme = (ROOT / "README.md").read_text(encoding="utf-8")
for doc in MAIN_DOCS[1:]:
    if f"]({doc})" not in readme:
        fail(f"README.md does not link to {doc}")

physical = (ROOT / "docs/PHYSICAL_TEST.md").read_text(encoding="utf-8").lower()
for term in REQUIRED_PHYSICAL_TERMS:
    if term not in physical:
        fail(f"physical testing coverage missing category: {term}")
for command in REQUIRED_ADB_COMMANDS:
    if command.lower() not in physical:
        fail(f"physical testing guide missing ADB capture command: {command}")

if re.search(r"^#{1,6} .*?(?:phase|mp-9)", physical, re.MULTILINE):
    fail("physical testing guide contains a phase/milestone heading")
if "actions/runs/" in physical or "github.com/waizusora/log" in physical:
    fail("physical testing guide must not contain CI run IDs or raw log links")

validation = (ROOT / "docs/VALIDATION.md").read_text(encoding="utf-8")
for term in ("Android CLI", "SQLite instrumentation", "SwiftShader", "Clippy"):
    if term.lower() not in validation.lower():
        fail(f"VALIDATION.md is missing required CI detail: {term}")

building = (ROOT / "docs/BUILDING.md").read_text(encoding="utf-8")
for term in ("30.0.16248370", "9.9.4", "37.2", "Android CLI"):
    if term.lower() not in building.lower():
        fail(f"BUILDING.md is missing pinned toolchain detail: {term}")

print(
    f"Documentation consistency PASS: {len(markdown_files)} Markdown files, "
    f"{len(docs_files)} technical guides, local links valid, physical categories "
    "and ADB commands present, no stale phase or raw-log references."
)
