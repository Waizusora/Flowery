#!/usr/bin/env python3
"""Validate Android string resources, locale parity, placeholders, and language picker data."""
from __future__ import annotations

import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RES = ROOT / "app" / "src" / "main" / "res"
PLACEHOLDER_RE = re.compile(r"%(?:[0-9]+\$)?[sdif]")


def fail(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)


def placeholders(value: str) -> tuple[str, ...]:
    return tuple(sorted(PLACEHOLDER_RE.findall(value)))


def read_strings(path: Path) -> dict[str, tuple[str, tuple]]:
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, OSError) as error:
        fail(f"{path.relative_to(ROOT)}: invalid XML: {error}")
    if root.tag != "resources":
        fail(f"{path.relative_to(ROOT)}: root element must be <resources>")

    result: dict[str, tuple[str, tuple]] = {}
    for element in root:
        if element.tag not in {"string", "plurals"}:
            continue
        name = element.attrib.get("name")
        if not name:
            fail(f"{path.relative_to(ROOT)}: unnamed <{element.tag}> resource")
        if name in result:
            fail(f"{path.relative_to(ROOT)}: duplicate resource name {name!r}")

        if element.tag == "string":
            signature = placeholders("".join(element.itertext()))
        else:
            items = []
            for item in element.findall("item"):
                quantity = item.attrib.get("quantity", "")
                items.append((quantity, placeholders("".join(item.itertext()))))
            signature = tuple(sorted(items))
        result[name] = (element.tag, signature)
    return result


source_path = RES / "values" / "strings.xml"
source = read_strings(source_path)
if not source:
    fail("English source strings.xml is empty")

locale_files = sorted(
    path for directory in RES.glob("values-*")
    if directory.is_dir()
    for path in [directory / "strings.xml"]
    if path.is_file()
)
if not locale_files:
    fail("no translated values-*/strings.xml files were found")

for path in locale_files:
    translated = read_strings(path)
    missing = sorted(set(source) - set(translated))
    extra = sorted(set(translated) - set(source))
    if missing or extra:
        details = []
        if missing:
            details.append("missing: " + ", ".join(missing))
        if extra:
            details.append("unknown: " + ", ".join(extra))
        fail(f"{path.parent.name}: resource key mismatch ({'; '.join(details)})")

    for name, expected in source.items():
        actual = translated[name]
        if actual[0] != expected[0]:
            fail(f"{path.parent.name}: resource {name!r} changes type")
        if actual[1] != expected[1]:
            fail(
                f"{path.parent.name}: placeholder mismatch for {name!r}; "
                f"expected {expected[1]!r}, found {actual[1]!r}"
            )

languages_path = RES / "values" / "languages.xml"
try:
    language_root = ET.parse(languages_path).getroot()
except (ET.ParseError, OSError) as error:
    fail(f"{languages_path.relative_to(ROOT)}: invalid XML: {error}")

arrays = {
    element.attrib.get("name"): [item.text or "" for item in element.findall("item")]
    for element in language_root.findall("string-array")
}
codes = arrays.get("app_language_codes", [])
labels = arrays.get("app_language_labels", [])
if not codes or len(codes) != len(labels):
    fail("language code and label arrays must both exist and have equal lengths")
if len(codes) != len(set(codes)):
    fail("language code registry contains duplicate entries")
if not {"system", "en"}.issubset(codes):
    fail("language code registry must include system and en")
if "id" in codes:
    if not (RES / "values-in" / "strings.xml").is_file():
        fail("Indonesian language code id requires Android resource directory values-in")
    if (RES / "values-id" / "strings.xml").exists():
        fail("use values-in for Indonesian Android resources; keep id in the language picker registry")
for label in labels:
    match = re.fullmatch(r"@string/([A-Za-z0-9_]+)", label)
    if match and match.group(1) not in source:
        fail(f"language label references missing source string {match.group(1)!r}")

print(
    f"Localization check PASS: {len(source)} English resources, "
    f"{len(locale_files)} translated locale files, placeholders and language registry validated."
)
