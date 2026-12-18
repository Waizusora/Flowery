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

## MP-4 and MP-5 SQLite lyric index

- Embedded tag lyrics are read through a dedicated Lofty/JNI path during a
  library scan; album-art payloads are not decoded as part of lyric indexing.
- Sidecar matching is case-insensitive and uses the same directory and stem.
  Preferred formats are LRC, ASS/SSA, WebVTT, SRT, TTML, SAMI/SMI, then TXT.
- `track_lyrics` stores one embedded and one sidecar record per stable queue
  identity, including format, synchronization flag, SHA-256 content hash,
  source URI, and sidecar modification time.
- Catalog rows and lyric rows are updated in one SQLite transaction. Existing
  lyric rows survive metadata-only saves; removed tracks cascade-delete their
  lyric records. Schema v4 upgrades add the lyric table without dropping tracks.
- Cached lyrics are loaded before playback falls back to reading the audio or
  sidecar document. Each lyric document remains bounded to 2 MiB.

## Automated validation

- `TrackLyricsRecordTest` verifies content hashing and input validation.
- `LibraryIndexStoreLyricsIntegrationTest` verifies source separation,
  persistence, metadata-only preservation, transactional rollback, cascade
  cleanup, and v4 schema migration.
- Native catalog tests verify sidecar format precedence and matching.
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