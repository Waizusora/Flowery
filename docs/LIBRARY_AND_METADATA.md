# Library, Metadata, and Lyrics

## Folder access and scanning

Flowery uses the Android Storage Access Framework (SAF), not MediaStore. Users select folder trees through the system document picker. Configured roots can be enabled, disabled, or removed; only enabled roots are scanned. `LibraryScanner` recursively traverses trees through `DocumentFile` and passes a flat document snapshot to the Rust catalog builder, which deduplicates catalog identities.

Rust owns audio classification, same-directory sidecar matching, playlist parsing and association, root-confined path resolution, virtual-track construction, CUE time-range calculation, and catalog deduplication. Kotlin traverses SAF trees, reads playlist text using the selected charset, and maps Rust catalog URI values back to Android `Uri` models. Rust parses CUE/M3U/M3U8/PLS entries, resolves paths within the selected root, and builds virtual playlist tracks; recognizing an extension is only a discovery filter and does not guarantee that Symphonia can decode the file.


## Local library index

After a successful scan or refresh, Flowery writes a durable index to app-private
storage (`files/library_index.json`). The index stores document URI, title,
artist, album, duration, optional cover cache path, size, and last-modified time
for change detection.

The Folders UI reads this in-memory index only. It does not call
`DocumentFile.listFiles()` when opening a folder. SAF is used to:

1. Build or refresh the index (full scan / folder refresh)
2. Open a document for playback
3. Read or write tags and sidecar lyrics

On refresh, tracks whose size and last-modified time are unchanged reuse the
previous index metadata so Flowery does not reopen every file through SAF.
Legacy `SharedPreferences` `scanned_tracks` values are migrated once into the
file index and then removed.

## Audio tag editor and album artwork

The tag editor can add, replace, or remove embedded album artwork. ADD opens Android's Storage Access Framework document picker and accepts image files; the image is validated before it is passed to Lofty. Remove clears the embedded album-cover picture when the tag changes are saved. Picture types that the format distinguishes (such as ID3v2 back covers) are preserved; formats such as MP4 use a generic picture type, so their existing generic cover is replaced.

Search uses the album title and album artist (falling back to track artist) to query MusicBrainz releases, then checks Cover Art Archive for a front cover. It downloads the original image URL when available and falls back to the largest published thumbnail. Search requires an internet connection and matching release artwork in those services; it is optional and does not block manual artwork selection. Requests send the album and artist metadata to MusicBrainz, and selected artwork is embedded in the audio file only after the user saves the tag editor.

Artwork is written as the front-cover picture through Lofty alongside the edited text tags. The image must be supported by Lofty and no larger than 25 MiB. The editor downsamples only its preview; it does not reduce the image embedded in the audio file. Tag formats that Lofty cannot write continue to be rejected without modifying the original file. Saving is staged in the app-private cache, copied back to the original SAF document, checked for a complete byte-count match, and verified by reading the updated title, artist, and album tags back from the original document. The editor remains open if any write or verification step fails.

## Sidecar LRC and synchronized lyrics

The lyrics repository searches the audio file's directory for a matching filename stem, ignoring case. Supported sidecar extensions are `.lrc`, `.srt`, `.vtt`, `.ass`, `.ssa`, `.ttml`, `.sami`, `.smi`, and `.txt`; the first non-empty supported file in the repository's extension order is used. LRC parsing accepts line timestamps in `[minutes:seconds]` form with an optional fractional component, multiple timestamps on one line, and the optional `[offset:...]` metadata value. SRT and WebVTT timing blocks, ASS/SSA Dialogue events, TTML timed paragraphs, and SAMI SYNC blocks are normalized into the same lyric-line model. ASS/SSA event field order is read from the Format declaration when present; style override blocks are removed and line-break escapes are converted. Sidecar text decoding recognizes UTF-8 and UTF-16 byte-order marks, detects common BOM-less UTF-16 layouts, and falls back to Windows-1252 when UTF-8 decoding is invalid.

Enhanced LRC word markers in `<minutes:seconds.fraction>` form are also parsed and retained as per-word timing data. The player uses line timestamps to select and scroll to the active line. For enhanced LRC, it also highlights the currently active word using the parsed word timestamps.

The same lyrics panel displays synchronized lines with playback-position tracking and untimed plain-text lines without timing highlights. Enhanced LRC word timestamps are retained in the lyric model and can drive word-level highlighting where enabled by the player UI. When no lyrics are loaded, it offers the LRCLIB search action. The former `LYRICS LRC` and `Synced Lyric` captions have been removed; they were static UI labels, not controls or detection indicators.

The lyrics panel background uses `MaterialTheme.colorScheme.primaryContainer`, so its rose color follows the active light or dark Soft Rose theme. Album artwork no longer determines the lyrics-panel background.

## Downloaded and embedded lyrics

The player can search LRCLIB and offers available formats in this priority order: Enhanced Synced Lyrics (`.lrc`, word timestamps), Synced Lyrics (`.lrc`, line timestamps), Plain Lyrics (`.lrc`, no timestamps), and Plain Lyrics (`.txt`, no timestamps). Enhanced LRC is converted from LRCLIB's word-synchronized Lyricsfile YAML (or used directly when the synced field contains enhanced word markers). The line-synced LRC variant is derived from the synced field or from timestamped Lyricsfile lines (including the enhanced version), and plain lyrics can be derived from the Lyricsfile when the separate plain field is absent. The search dialog follows the active Material theme for its surface, controls, search icon, result rows, and format actions.

Every downloaded format is saved beside the audio file with the same filename stem (for example, `Track.flac` becomes `Track.lrc` or `Track.txt`). Choosing another `.lrc` variant replaces the same `Track.lrc` sidecar; `.txt` is stored independently as `Track.txt`. Existing matching sidecars are updated rather than creating duplicates. This requires the selected SAF tree to grant Flowery write access. Folder selection persists read access independently from optional write access; if the provider does not grant write access, saving reports an actionable error.

On playback, Flowery reads embedded lyrics from the audio tags through Lofty. Embedded LRC is parsed as synchronized lyrics, including valid timestamps at 00:00; embedded plain text is parsed as untimed lines. A plain-text `.lrc` is accepted as untimed lyrics when it contains no valid timestamps. If no usable embedded lyrics are present, Flowery loads the matching `.lrc` sidecar, then `.txt`. Legacy app-private lyric downloads remain readable for compatibility. Malformed or empty downloads are rejected before saving. Lyrics are not uploaded by Flowery.

The lyric UI anchors the latest authoritative playback position to Android's monotonic elapsed-realtime clock and interpolates it on display frames while playback is active. Periodic engine position updates re-anchor this clock, while pause, seek, and track changes reset it. Line and word highlighting therefore follow the playback clock smoothly instead of waiting for the 500 ms service broadcast interval.

## Last-selected track restoration

Flowery persists the identity of the last selected track, including playlist or CUE entry details where applicable. On startup, the application resolves that identity against the restored library index and reloads available audio tags, embedded lyrics, and sidecar lyrics. The player displays the embedded title when present, otherwise the indexed track title, and uses `Unknown artist` when artist metadata is absent. This restores track identity and metadata for display; it does not automatically restart audio playback.

## Audio tags

The Rust layer uses Lofty to read and write supported tags. The editor exposes title, artist, album, album artist, genre, year/date, track number, disc number, comment, composer, and lyrics. For reads and edits, Kotlin passes a duplicated SAF file descriptor to Rust rather than copying the complete audio file into a JNI `ByteArray`. Rust stages the descriptor contents in the app-private cache and Lofty reads or updates that staged file. The edited staged file is streamed back to the original SAF document and then removed. The provider must grant write access. Text-tag updates do not decode and re-encode the audio stream.

Tag support varies by format and tag type. Unsupported write combinations and provider write failures must be treated as failed edits. Embedded artwork can be read, added, replaced, and removed through the tag editor, subject to Lofty's format support.

Audio files remain in the selected document provider. Temporary metadata-editing files are stored in the application's private cache; the library does not upload audio files to a remote service.

## Folder-scoped playback

The folder browser filters the scanned track list by the configured root name. Selecting a track passes the filtered folder track list to the playback service as the queue, rather than using the entire library. Removing one or more selected folder roots removes only their entries from Flowery's configured list and releases the associated persisted SAF permission. It does not delete source folders or audio files.

The Android system folder picker returns one tree URI per selection. Multiple folder roots are supported by repeating the Add folder action; the current picker integration does not provide a single multi-tree selection dialog.
