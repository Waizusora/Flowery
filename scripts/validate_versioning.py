#!/usr/bin/env python3
"""Validate Flowery's manually selected SemVer and Keep a Changelog structure."""
import datetime as dt
import os
import re
import sys
from pathlib import Path

VERSION_RE = re.compile(
    r"^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-(alpha|beta|rc)\.([1-9]))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)
RELEASE_HEADING_RE = re.compile(
    r"^## \[((?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-(?:alpha|beta|rc)\.[1-9])?)\] - (\d{4}-\d{2}-\d{2})$",
    re.MULTILINE,
)
ALLOWED_CATEGORIES = {"Added", "Changed", "Deprecated", "Removed", "Fixed", "Security"}


def fail(message):
    print(f"Versioning validation failed: {message}", file=sys.stderr)
    raise SystemExit(1)


def main():
    version = os.environ.get("APP_VERSION", "0.1.0").strip() or "0.1.0"
    if not version:
        fail("APP_VERSION is empty. Set the repository Actions variable APP_VERSION.")
    match = VERSION_RE.fullmatch(version)
    if not match:
        fail(f"{version!r} is not an accepted Flowery SemVer version.")

    major, minor, patch = (int(match.group(i)) for i in (1, 2, 3))
    stage, sequence = match.group(4), match.group(5)
    if major > 20 or minor > 999 or patch > 999:
        fail("version components exceed the documented Android versionCode range.")
    core = major * 100_000_000 + minor * 100_000 + patch * 100
    version_code = core + ({"alpha": 0, "beta": 10, "rc": 20}[stage] + int(sequence) if stage else 99)
    if not 1 <= version_code <= 2_100_000_000:
        fail(f"{version} produces unsupported Android versionCode {version_code}.")

    path = Path("CHANGELOG.md")
    if not path.is_file():
        fail("CHANGELOG.md is missing.")
    content = path.read_text(encoding="utf-8")
    headings = re.findall(r"^## (.+)$", content, flags=re.MULTILINE)
    if not headings or headings[0] != "[Unreleased]":
        fail("CHANGELOG.md must begin its change sections with '## [Unreleased]'.")

    seen = set()
    for released_version, date_text in RELEASE_HEADING_RE.findall(content):
        if released_version in seen:
            fail(f"duplicate changelog version section: {released_version}")
        seen.add(released_version)
        try:
            dt.date.fromisoformat(date_text)
        except ValueError:
            fail(f"invalid release date for {released_version}: {date_text}")

    for heading in headings[1:]:
        if heading.startswith("[") and heading.endswith("]") and heading != "[YANKED]":
            fail(f"released heading must use '## [version] - YYYY-MM-DD': {heading}")
    for category in re.findall(r"^### (.+)$", content, flags=re.MULTILINE):
        if category not in ALLOWED_CATEGORIES:
            fail(f"unknown changelog category: {category}")

    print(f"Validated Flowery version {version}; Android versionCode {version_code}.")
    print("CHANGELOG.md has a leading Unreleased section and valid dated release headings.")


if __name__ == "__main__":
    main()
