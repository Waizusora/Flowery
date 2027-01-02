#!/usr/bin/env python3
"""Generate/check Flowery lyric-format golden fixtures from the authoritative enhanced LRC."""
from __future__ import annotations
import argparse
import re
from pathlib import Path

FIXTURES = Path(__file__).resolve().parents[1] / "app/src/test/resources/lyrics"
SOURCE = FIXTURES / "ヒトリゴト.lrc"
STAMP = re.compile(r"^\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]")
WORD_STAMP = re.compile(r"<\d{1,3}:\d{2}(?:\.\d{1,3})?>")

def parse_lrc(text: str):
    result = []
    for number, raw in enumerate(text.split("\n"), 1):
        raw = raw.removesuffix("\r")
        if not raw.strip():
            continue
        match = STAMP.match(raw)
        if not match:
            raise ValueError(f"ヒトリゴト.lrc:{number}: invalid line timestamp")
        minutes, seconds, fraction = match.groups()
        if int(seconds) > 59:
            raise ValueError(f"ヒトリゴト.lrc:{number}: seconds out of range")
        ms = int(minutes) * 60_000 + int(seconds) * 1_000
        ms += int((fraction or "").ljust(3, "0") or "0")
        lyric = WORD_STAMP.sub("", raw[match.end():]).strip()
        if not lyric:
            raise ValueError(f"ヒトリゴト.lrc:{number}: empty lyric")
        result.append((ms, lyric))
    if len(result) != 41:
        raise ValueError(f"Expected 41 golden LRC lines, found {len(result)}")
    return sorted(result, key=lambda item: item[0])

def clock(ms: int, sep: str = ".") -> str:
    h, r = divmod(ms, 3_600_000)
    m, r = divmod(r, 60_000)
    s, milli = divmod(r, 1_000)
    return f"{h:02d}:{m:02d}:{s:02d}{sep}{milli:03d}"

def ass_clock(ms: int) -> str:
    if ms % 10:
        raise ValueError("ASS/SSA cannot represent source timing more accurately than centiseconds")
    h, r = divmod(ms, 3_600_000)
    m, r = divmod(r, 60_000)
    s, milli = divmod(r, 1_000)
    return f"{h}:{m:02d}:{s:02d}.{milli // 10:02d}"

def xml_escape(s: str) -> str:
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")

def ass_escape(s: str) -> str:
    return s.replace("{", r"\{").replace("}", r"\}")

def generate():
    lines = parse_lrc(SOURCE.read_text(encoding="utf-8"))
    if len(WORD_STAMP.findall(SOURCE.read_text(encoding="utf-8"))) != 93:
        raise ValueError("Expected all 93 enhanced-LRC word markers")
    timed = [(start, max(start + 1, lines[i + 1][0] if i + 1 < len(lines) else start + 3_000), lyric)
             for i, (start, lyric) in enumerate(lines)]
    expected = "".join(f"{start}\t{lyric}\n" for start, lyric in lines)
    srt = "\n\n".join(f"{i}\n{clock(a, ',')} --> {clock(b, ',')}\n{lyric}"
                      for i, (a, b, lyric) in enumerate(timed, 1)) + "\n"
    vtt = "WEBVTT\n\n" + "\n\n".join(f"{clock(a)} --> {clock(b)}\n{lyric}"
                                      for a, b, lyric in timed) + "\n"
    ass_header = [
        "[Script Info]", "Title: ヒトリゴト lyrics", "ScriptType: v4.00+", "WrapStyle: 2", "",
        "[V4+ Styles]",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding",
        "Style: Default,Arial,48,&H00FFFFFF,&H0000FFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1", "",
        "[Events]", "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text",
    ]
    ass = "\n".join(ass_header + [
        f"Dialogue: 0,{ass_clock(a)},{ass_clock(b)},Default,,0,0,0,,{ass_escape(lyric)}"
        for a, b, lyric in timed]) + "\n"
    ssa_header = [
        "[Script Info]", "Title: ヒトリゴト lyrics", "ScriptType: v4.00", "WrapStyle: 2", "",
        "[V4 Styles]",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding",
        "Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,1,2,0,2,10,10,10,0,1", "",
        "[Events]", "Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text",
    ]
    ssa = "\n".join(ssa_header + [
        f"Dialogue: Marked=0,{ass_clock(a)},{ass_clock(b)},Default,,0,0,0,,{ass_escape(lyric)}"
        for a, b, lyric in timed]) + "\n"
    ttml = ('<?xml version="1.0" encoding="UTF-8"?>\n'
            '<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttp="http://www.w3.org/ns/ttml#parameter" ttp:timeBase="media">\n'
            '  <head><metadata><title>ヒトリゴト lyrics</title></metadata></head>\n  <body><div>\n'
            + "".join(f'    <p begin="{a}ms" end="{b}ms">{xml_escape(lyric)}</p>\n'
                      for a, b, lyric in timed)
            + '  </div></body>\n</tt>\n')
    sami = ('<SAMI>\n<HEAD><TITLE>ヒトリゴト lyrics</TITLE><STYLE TYPE="text/css"><!-- P { margin-left: 0; } --></STYLE></HEAD>\n<BODY>\n'
            + "".join(f'  <SYNC Start={a}><P Class=ENCC>{xml_escape(lyric)}</P>\n'
                      for a, b, lyric in timed)
            + f'  <SYNC Start={timed[-1][1]}><P Class=ENCC>&nbsp;</P>\n</BODY>\n</SAMI>\n')
    return {
        "ヒトリゴト.expected.tsv": expected, "ヒトリゴト.srt": srt, "ヒトリゴト.vtt": vtt,
        "ヒトリゴト.ass": ass, "ヒトリゴト.ssa": ssa, "ヒトリゴト.ttml": ttml,
        "ヒトリゴト.sami": sami, "ヒトリゴト.smi": sami,
        "ヒトリゴト.txt": "".join(lyric + "\n" for _, lyric in lines),
    }

def main():
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--write", action="store_true", help="rewrite generated fixtures")
    mode.add_argument("--check", action="store_true", help="verify generated fixtures without modifying files")
    args = parser.parse_args()
    failed = []
    generated = generate()
    for name, expected in generated.items():
        path = FIXTURES / name
        if args.write:
            path.write_text(expected, encoding="utf-8", newline="\n")
        elif not path.is_file() or path.read_text(encoding="utf-8") != expected:
            failed.append(name)
    if failed:
        raise SystemExit("Stale lyric fixtures: " + ", ".join(failed) +
                         ". Run scripts/generate_lyrics_fixtures.py --write.")
    print(f"Verified {len(generated)} generated lyric fixtures from 41 authoritative LRC lines.")

if __name__ == "__main__":
    main()
