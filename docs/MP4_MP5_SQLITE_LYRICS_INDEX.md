# MP-4 / MP-5 SQLite Lyrics Index Validation

## Data model

The `track_lyrics` table is keyed by `(stable_key, source)` and stores:
- `source`: `embedded` or `sidecar`.
- `format`: normalized format extension or `text`.
- `content`: decoded UTF-8 lyric content, bounded to 2 MiB.
- `synchronized`: whether the content uses timed lyric/subtitle cues.
- `content_hash`: SHA-256 of the stored UTF-8 content.
- `source_uri`, `last_modified_ms`, and `source_size_bytes`: source identity and freshness fingerprint. The v6 schema adds `source_size_bytes`; the v5→v6 migration preserves existing tracks and lyric rows, leaving the new field NULL until the next successful source read.

The foreign key references `tracks(stable_key)` with `ON DELETE CASCADE`.
Catalog and lyric updates share one transaction. A metadata-only catalog save
preserves lyric rows; a scan explicitly replaces indexed lyric sources.

## MP-4 — embedded lyrics

- Lyrics are extracted through a dedicated Lofty JNI entry point.
- The extraction path does not serialize or base64-encode album artwork.
- Unchanged tracks reuse their indexed embedded lyric record. An empty
  embedded record marks a successful scan of a file with no embedded lyrics,
  avoiding repeated tag reads on every later scan.
- Changed audio files trigger a fresh embedded lyric extraction.
- Unsupported or malformed tags do not abort the library scan.

## MP-5 — sidecar lyrics

- Matching is case-insensitive and constrained to the audio file's directory
  and normalized filename stem.
- Preferred formats: LRC, ASS, SSA, WebVTT, SRT, TTML, SAMI, SMI, TXT.
- Sidecar content is read with the existing 2 MiB bounded input reader and
  decoded using BOM/UTF-16/legacy Windows code-page handling.
- The chosen sidecar URI, format, content hash, and modification time are
  indexed. Changed or replaced sidecars are refreshed; removed sidecars are
  removed from the next scan's index.

## Regression coverage

- Database v4→v5 migration retains catalog rows and creates `track_lyrics`; v5→v6 adds `source_size_bytes` without dropping existing lyric rows.
- Source freshness compares URI, modification time, and byte size. A known source change followed by an unsuccessful read invalidates that source's stale lyric row; an unchanged or unverifiable source is preserved after transient read failures.
- Source-scoped invalidation removes only the requested source and leaves the other lyric source intact.
- Embedded and sidecar records coexist for one track identity.
- Metadata-only saves preserve indexed lyrics.
- A forced lyric insert failure rolls back both track and lyric updates.
- Source-scoped invalidation removes stale sidecar rows without deleting embedded lyrics.
- v5→v6 migration preserves existing lyric content and adds the source-size column.
- Removing a track cascades its lyric records.
- Native catalog tests cover LRC precedence and fallback to a supported
  subtitle sidecar.
- Playback reads indexed lyrics first, then retains the MP-3 live-read fallback.

## Physical-device checks

1. Scan a library containing ID3/FLAC embedded lyrics and verify lyrics appear.
2. Scan same-stem LRC, ASS, SSA, VTT, SRT, TTML, SAMI/SMI, and TXT sidecars.
3. Verify LRC wins when multiple matching sidecar formats coexist.
4. Modify a sidecar, refresh its folder, and verify the new content is used.
5. Remove a sidecar and refresh; verify stale sidecar lyrics disappear.
6. Edit metadata without rescanning and verify indexed lyric rows remain.
7. Rapidly switch CUE and playlist entries sharing an audio URI; verify each
   queue identity resolves its own lyric row.
8. Test malformed, unreadable, and over-limit lyric documents.

Physical SAF-provider behavior and OEM-specific storage permissions still
require validation on actual Android devices.
