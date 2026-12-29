#!/usr/bin/env python3
"""Check local links and heading anchors in every Markdown documentation file."""
from __future__ import annotations

import re
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)\s]+)")
REFERENCE_RE = re.compile(r"^\s{0,3}\[[^\]]+\]:\s*<?([^\s>]+)>?")
HEADING_RE = re.compile(r"^\s{0,3}#{1,6}\s+(.+?)\s*#*\s*$")


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)


def heading_anchors(content: str) -> set[str]:
    anchors: set[str] = set()
    counts: dict[str, int] = {}
    in_fence = False
    for line in content.splitlines():
        if line.lstrip().startswith("```") or line.lstrip().startswith("~~~"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        match = HEADING_RE.match(line)
        if not match:
            continue
        heading = re.sub(r"`([^`]*)`", r"\1", match.group(1))
        heading = re.sub(r"<[^>]*>", "", heading).lower()
        slug = re.sub(r"[^\w\- ]", "", heading, flags=re.UNICODE)
        slug = re.sub(r"\s+", "-", slug.strip())
        count = counts.get(slug, 0)
        counts[slug] = count + 1
        anchors.add(slug if count == 0 else f"{slug}-{count}")
    return anchors


markdown_files = sorted(
    path for path in ROOT.rglob("*.md")
    if ".git" not in path.parts
)
if not markdown_files:
    fail("no Markdown documentation files were found")

contents = {path: path.read_text(encoding="utf-8") for path in markdown_files}
broken: list[str] = []

for source, content in contents.items():
    links = list(LINK_RE.finditer(content))
    links.extend(REFERENCE_RE.finditer(content))
    for match in links:
        target = unquote(match.group(1))
        parsed = urlsplit(target)
        if parsed.scheme or target.startswith("//"):
            continue
        resolved = (source.parent / parsed.path).resolve() if parsed.path else source
        if not resolved.exists():
            line = content.count("\n", 0, match.start()) + 1
            broken.append(f"{source.relative_to(ROOT)}:{line}: missing target {target}")
            continue
        if parsed.fragment and resolved.is_file() and resolved.suffix.lower() == ".md":
            target_content = contents.get(resolved)
            if target_content is None:
                target_content = resolved.read_text(encoding="utf-8")
            if parsed.fragment not in heading_anchors(target_content):
                line = content.count("\n", 0, match.start()) + 1
                broken.append(
                    f"{source.relative_to(ROOT)}:{line}: unresolved heading "
                    f"#{parsed.fragment} in {parsed.path or source.name}"
                )

if broken:
    fail("invalid Markdown documentation links:\n" + "\n".join(broken))

print(
    f"Documentation check PASS: {len(markdown_files)} Markdown files checked; "
    "all local file links and Markdown heading anchors resolve."
)
