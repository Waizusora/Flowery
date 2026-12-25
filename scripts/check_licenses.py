#!/usr/bin/env python3
"""Validate Open Source screen license asset references and bundled license contents."""
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
source = (ROOT / "app/src/main/java/com/waizusora/flowery/SettingsContent.kt").read_text(encoding="utf-8")
notices = (ROOT / "THIRD_PARTY_NOTICES.md").read_text(encoding="utf-8")
refs = sorted(set(re.findall(r'"licenses/(license-[a-z0-9-]+\\.txt)"', source)))
if not refs:
    raise SystemExit("No license assets referenced by SettingsContent.kt")
errors = []
for filename in refs:
    path = ROOT / "app/src/main/assets/licenses" / filename
    if not path.is_file():
        errors.append(f"Missing asset: {filename}")
        continue
    content = path.read_text(encoding="utf-8")
    if "UPSTREAM COPYRIGHT / ATTRIBUTION:" not in content or "SPDX LICENSE:" not in content:
        errors.append(f"Missing attribution/SPDX header: {filename}")
    if f"app/src/main/assets/licenses/{filename}" not in notices:
        errors.append(f"Not documented in THIRD_PARTY_NOTICES.md: {filename}")
for license_file, marker in (("license-MIT.txt", "MIT License"), ("license-Apache-2.0.txt", "Apache License"),
                             ("license-symphonia.txt", "Mozilla Public License Version 2.0"),
                             ("license-libusb.txt", "GNU LESSER GENERAL PUBLIC LICENSE"),
                             ("license-inter.txt", "SIL OPEN FONT LICENSE")):
    path = ROOT / "app/src/main/assets/licenses" / license_file
    if not path.is_file() or marker not in path.read_text(encoding="utf-8"):
        errors.append(f"Missing or incomplete common license text: {license_file}")
if errors:
    print("\\n".join(errors), file=sys.stderr)
    raise SystemExit(1)
print(f"Validated {len(refs)} component attribution files and common license texts.")
