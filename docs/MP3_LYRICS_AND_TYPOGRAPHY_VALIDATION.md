# MP-3 Lyrics and Typography Validation

## Lyrics loading

- Track selection clears the previous lyric list immediately.
- Every asynchronous lyric result is accepted only when its playback metadata
  generation and selected queue entry still match. Results from superseded
  tracks are discarded.
- Embedded and sidecar lyrics are parsed off the UI and audio-rendering paths.
- Sidecar input is bounded to 2 MiB before decoding and parsing. Embedded lyric
  text is subject to the same character-count ceiling.
- Existing parsers continue to support LRC, plain text, SRT, WebVTT, ASS/SSA,
  TTML, and SAMI/SMI.

## Automated validation

- `LyricsInputLimitsTest` verifies empty input, the exact 2 MiB boundary, and
  rejection above the limit.
- Existing parser golden fixtures and format-specific tests remain part of CI.
- `InterFontResourceTest` verifies the generated Inter font resource is bundled
  and non-empty in the Android test APK.

## Physical-device validation

1. Rapidly skip between tracks with different embedded lyrics and sidecar files.
2. Confirm the previous track's lyrics disappear immediately and never reappear
   after a slower file read completes.
3. Test CUE segments and playlist entries that share a source URI but have
   different queue identities.
4. Test tracks with no lyrics, malformed sidecars, and sidecars larger than 2 MiB.
5. Verify lyric scrolling and active-line highlighting remain responsive.
6. Inspect Latin, Greek, Cyrillic, Arabic, Indic, Japanese, and CJK text. Inter
   should render supported glyphs; Android fallback should render other scripts.
7. Verify font weight and layout in light/dark themes, dialogs, settings, and
   Now Playing.

Physical-device checks remain necessary for OEM font fallback and rapid SAF
provider transitions.