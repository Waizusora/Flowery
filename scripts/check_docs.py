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
HEADING_RE = re.compile(r"^\s{0,3}(#{1,6})\s+(.+?)\s*#*\s*$")
OLD_PHYSICAL_PATH = "PHYSICAL_DEVICE_TESTING.md"


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)



def heading_anchors(content: str) -> set[str]:
    """Return GitHub-style heading anchors, including duplicate suffixes."""
    anchors: set[str] = set()
    counts: dict[str, int] = {}
    in_fence = False
    for line in content.splitlines():
        if line.lstrip().startswith(chr(96) * 3) or line.lstrip().startswith("~~~"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        match = HEADING_RE.match(line)
        if not match:
            continue
        heading = match.group(2)
        tick = chr(96)
        heading = re.sub(tick + r"([^" + tick + r"]*)" + tick, r"\1", heading)
        heading = re.sub(r"<[^>]*>", "", heading)
        slug = heading.lower()
        slug = re.sub(r"[^\w\- ]", "", slug, flags=re.UNICODE)
        slug = re.sub(r"\s+", "-", slug.strip())
        count = counts.get(slug, 0)
        counts[slug] = count + 1
        anchors.add(slug if count == 0 else f"{slug}-{count}")
    return anchors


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
        if parsed.scheme:
            continue
        resolved = (source.parent / parsed.path).resolve() if parsed.path else source
        if not resolved.exists():
            line = content.count("\n", 0, match.start()) + 1
            broken.append(f"{rel_path}:{line}: {target}")
            continue
        if parsed.fragment:
            target_content = resolved.read_text(encoding="utf-8") if resolved.is_file() else ""
            if parsed.fragment not in heading_anchors(target_content):
                line = content.count("\n", 0, match.start()) + 1
                broken.append(f"{rel_path}:{line}: unresolved heading #{parsed.fragment} in {parsed.path or rel_path}")
if broken:
    fail("broken local Markdown references:\n" + "\n".join(broken))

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

if re.search(r"^#{1,6} .*?(?:phase|stage\s+\d|mp-9|milestone)", physical, re.MULTILINE):
    fail("physical testing guide contains a phase/stage/milestone heading")
architecture = (ROOT / "docs/ARCHITECTURE.md").read_text(encoding="utf-8").lower()
if re.search(r"^#{1,6} .*?(?:phase|stage\s+\d|mp-9|milestone)", architecture, re.MULTILINE):
    fail("architecture guide contains a phase/stage/milestone heading")
if re.search(r"github actions run\s+\d{6,}", architecture):
    fail("architecture guide must not contain historical CI run identifiers")
if "actions/runs/" in physical or "github.com/waizusora/log" in physical or re.search(r"github actions run\s+\d{6,}", physical):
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
