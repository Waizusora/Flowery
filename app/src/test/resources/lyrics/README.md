# Lyrics test fixtures

These files contain the lyrics for **ヒトリゴト**. They are included in this directory
solely as test fixtures for Flowery's lyric parsers and format-conversion tests.
They are not bundled as application content and are not provided for general
redistribution or display.

## Source and conversions

- `ヒトリゴト.lrc` is the source fixture from LRCLIB in Enhanced LRC format.
  It preserves the supplied line timestamps and word-level timestamps.
- `ヒトリゴト.expected.tsv` records the expected line timestamp (milliseconds)
  and parsed lyric text used by regression tests.
- `ヒトリゴト.txt` is the plain-text conversion; timing is intentionally absent.
- `ヒトリゴト.srt`, `.vtt`, `.ass`, `.ssa`, `.ttml`, `.sami`, and
  `.smi` are line-synchronized conversions generated from the source LRC.
  These subtitle formats preserve the line timing and text, but do not carry
  the source's word-level karaoke timestamps.

The fixture conversions can be regenerated or checked with
`python3 scripts/generate_lyrics_fixtures.py --write` and
`python3 scripts/generate_lyrics_fixtures.py --check`.

## Lyrics and copyright

The lyrics are third-party content sourced from LRCLIB. Flowery does not claim
ownership of these lyrics. They are present here only to test parsing and
conversion behavior.

> Lyrics and other content may come from third parties and may be inaccurate,
> incomplete, or protected by copyright. LRCLIB does not claim ownership of
> third-party lyrics. You are responsible for ensuring that your use of lyrics
> complies with applicable law and any rights held by others.
>
> If you believe content on LRCLIB infringes your rights, contact us through
> the project's source-code repository so we can review it.

The quoted notice reflects LRCLIB's terms. Inclusion in this test directory
does not grant any additional license or rights to the lyrics.
