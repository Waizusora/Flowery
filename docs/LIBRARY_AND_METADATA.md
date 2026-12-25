# Library, Metadata, and Lyrics

## Folder access and scanning

Flowery uses the Android Storage Access Framework (SAF), not MediaStore. Users select folder trees through the system document picker. Configured roots can be enabled, disabled, or removed; only enabled roots are scanned. `LibraryScanner` recursively traverses trees through `DocumentFile` and passes a flat document snapshot to the Rust catalog builder, which deduplicates catalog identities.

Rust owns audio classification, same-directory sidecar matching, playlist parsing and association, root-confined path resolution, virtual-track construction, CUE time-range calculation, and catalog deduplication. Kotlin traverses SAF trees, reads playlist text using the selected charset, and maps Rust catalog URI values back to Android `Uri` models. Rust parses CUE/M3U/M3U8/PLS entries, resolves paths within the selected root, and builds virtual playlist tracks; recognizing an extension is only a discovery filter and does not guarantee that Symphonia can decode the file.


## Local library index

After a successful scan or refresh, Flowery persists its catalog in the app-private
SQLite database (`files/flowery_music_catalog.db`). The indexed records retain
the original SAF document URI, relative folder path, title, artist, album artist,
album, genre, duration, optional cover-cache path, file size, and last-modified
time. Folder/title, artist, album-artist, album, and genre indexes support
catalog lookups without reopening audio documents.

Existing installations are migrated automatically: the previous
`library_index.json` file is read when the SQLite catalog is empty, and legacy
SharedPreferences `scanned_tracks` data remains a fallback migration source.
The original JSON file is retained; it is not deleted during migration.

The Library screen preserves the existing physical folder names, relative
paths, ordering, counts, and selection behavior. Its folder and track rows use
Compose `LazyColumn`, and the screen does not nest inside the app-wide vertical
scroll container. Opening a physical folder loads Songs from SQLite in
keyset-paginated batches of 50 rows (with one look-ahead row to detect another
page); it does not ask SAF to enumerate the folder again. Folder totals are
read with a SQLite count query; the browser does not create an additional
in-memory grouping of every playable track when a folder is opened. The complete
folder playback queue is queried from SQLite only when playback is requested,
so reaching the end of a screen page does not truncate playback.

Within a selected physical folder, Library exposes virtual Songs, Artists,
Albums, and Genres views. Artist grouping prefers album artist and falls back
to track artist; album grouping includes album artist to avoid combining
same-named albums by different artists. Genre, album, and artist entries are
derived from indexed metadata. Selecting a virtual group displays its tracks
and creates a queue scoped to that group. These virtual views do not replace
or reorder the physical folder list. All successfully parsed CUE, M3U, M3U8, and PLS sources are exposed through
one Library destination named **Playlist**. The destination first lists the
originating playlist filenames with their format and resolved track count;
opening a source shows its virtual tracks with title and artist. CUE tracks are
ordered by INDEX 01 and retain their source-file reference and time range, so
multiple tracks in one FLAC remain separate virtual entries without copying or
splitting the audio. M3U/M3U8 entries retain source order, and PLS entries retain
their numeric FileN order. CUE performer metadata is preferred for CUE track
artist display; otherwise virtual playlist rows use the referenced audio
file's indexed artist metadata. M3U8 is decoded as UTF-8. Only sources that
produce at least one resolved audio entry appear in this list; unresolved
playlist references are currently omitted by catalog construction.

Catalog restore and persistence run on the library I/O executor rather than
blocking the UI thread. Normal folder navigation reads the persisted index
snapshot and does not call `DocumentFile.listFiles()` or reopen each audio
file. SAF is used to:

1. Build or refresh the index (full scan / folder refresh)
2. Open a document for playback
3. Read or write tags and sidecar lyrics

A full or folder refresh still traverses SAF to detect added, removed, or
changed documents. Tracks whose size and last-modified time are unchanged reuse
their indexed metadata. The metadata version marker causes existing catalog
entries to be read once for newly indexed album-artist and genre fields, then
reused on later unchanged scans. Tag Editor writes update the in-memory track
and persisted catalog after the edited tags have been read back and verified.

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

The Rust layer uses Lofty 0.26.0 to read and write supported tags. This
release adds DSF and DFF/DSDIFF file and native DFF text-tag support, so the
existing generic `read_from_path` metadata path can inspect those DSD container
tags without routing metadata through the DSD audio decoder. The editor exposes
title, artist, album, album artist, genre, year/date, track number, disc number,
comment, composer, and lyrics. Actual write availability remains governed by
Lofty's per-format `tag_support().is_writable()` check. For reads and edits, Kotlin passes a duplicated SAF file descriptor to Rust rather than copying the complete audio file into a JNI `ByteArray`. Rust stages the descriptor contents in the app-private cache and Lofty reads or updates that staged file. The edited staged file is streamed back to the original SAF document and then removed. The provider must grant write access. Text-tag updates do not decode and re-encode the audio stream.

Tag support varies by format and tag type. Unsupported write combinations and provider write failures must be treated as failed edits. Embedded artwork can be read, added, replaced, and removed through the tag editor, subject to Lofty's format support.

Audio files remain in the selected document provider. Temporary metadata-editing files are stored in the application's private cache; the library does not upload audio files to a remote service.

## Folder-scoped playback

The Library browser scopes playback to the selected physical folder. The Songs view may display its rows in SQLite-backed pages, but selecting a song passes the complete folder track snapshot to the playback service; pagination never truncates the queue. Selecting an Artist, Album, or Genre virtual group passes only that group's tracks as the queue. Removing one or more configured folder roots removes only their entries from Flowery's configured list and releases the associated persisted SAF permission. It does not delete source folders or audio files.

The Android system folder picker returns one tree URI per selection. Multiple folder roots are supported by repeating the Add folder action; the current picker integration does not provide a single multi-tree selection dialog.

## SQLite catalog performance diagnostics

The Android instrumentation benchmark `LibraryIndexStoreBenchmarkTest` exercises
10,000, 50,000, and 100,000 regular catalog rows. For each size it records the
time for an atomic full-catalog save, a second full-catalog save after metadata
changes (the current persistence path used to publish a refreshed catalog),
an Artist summary query, and the first 64-row Artist page. It also records the
database and WAL file sizes plus SQLite page-count, page-size, and freelist
metrics.

Benchmark timings are diagnostic log output under the
`FlowerySQLiteBench` tag, not CI pass/fail thresholds. Emulator storage,
Android version, and host load make absolute timing thresholds unsuitable for
a correctness CI job. The benchmark does assert row-count and summary-count
consistency and that the indexed page query returns data. It measures SQLite
catalog persistence and indexed reads; it does not claim to measure SAF tree
enumeration, audio metadata extraction, physical-device latency, or power use.

The current catalog write path already wraps full replacement in one SQLite
transaction, so readers do not observe a partially replaced catalog. It still
performs one `insertWithOnConflict` call per row and rebuilds the entire table
for a scan or folder refresh. The benchmark provides a baseline before changing
that write strategy. Do not introduce incremental upserts, chunk commits, or
WAL tuning solely from emulator timing; any later optimization must preserve
atomic publication, stable-key replacement, CUE/playlist identities, and
recovery after a failed scan.

The instrumentation benchmark writes its measurements to
`sqlite_catalog_benchmark.csv` in the target application's private files
directory. The CI emulator step pulls that file with `run-as` and publishes it
as the `flowery-sqlite-benchmark` workflow artifact at
`app/build/reports/sqlite-benchmark/catalog.csv`. This makes the actual
10k/50k/100k measurements available for review without relying on logcat
capture. A missing or empty report fails the CI step rather than silently
publishing a successful benchmark with no measurements.


### Lyric-format golden fixtures and CI validation

The enhanced LRC at `app/src/test/resources/lyrics/Idol.lrc` is copied from [Waizusora/log](https://github.com/Waizusora/log/blob/main/Idol.lrc) and is the authoritative golden source. It contains 87 timestamped lines and 597 word markers. Generated sidecars cover every supported sidecar extension: SRT, WebVTT, ASS, SSA, TTML, SAMI (`.sami` and its `.smi` alias), and plain text. Synchronized formats are checked against the LRC line timestamps and visible line text; plain text is checked for exact line content and intentionally has no timing. Enhanced per-word timestamps remain exclusive to LRC because the current normalized parsers for other sidecar formats expose line-level timing only.

Run `python3 scripts/generate_lyrics_fixtures.py --check` to verify that generated fixtures have not drifted from the golden LRC. Android JVM tests parse every synchronized exported format and compare all lines against the expected LRC timeline. A Rust native unit test checks the source LRC itself, including all 597 word markers. Both checks run in the normal CI build.

### Library scan I/O and playlist input bounds

During SAF scans, directory enumeration iterates the provider-returned
`DocumentFile` array directly instead of copying it into an additional Kotlin
list. Playlist text (CUE, M3U, M3U8, and PLS) is read through
`LibraryTextInputLimits`, which caps each playlist at 4 MiB before charset
decoding and native parsing. This prevents an unexpectedly large or malformed
playlist from causing an unbounded byte-array allocation. A playlist that
exceeds the limit is not passed to the catalog parser; other files and roots
continue through the existing scan flow.

JVM tests cover empty input, input exactly at the configured limit, and
rejection immediately above the limit. The cap applies to playlist text only;
it does not truncate audio documents or change playback decoding.

### MP-7D performance and audio regression benchmarks

The MP-7D Android instrumentation suite records diagnostic CPU, memory, I/O,
and full-stream PCM decode measurements. It is not a performance pass/fail
threshold: results depend on emulator hardware, process scheduling, filesystem
cache state, and Android runtime warm-up.

LibraryIndexStoreBenchmarkTest measures the complete catalog workload at
10,000, 50,000, and 100,000 tracks. In addition to insert, metadata rewrite,
summary, and first-page timings, it records process CPU time, PSS snapshots,
logical process I/O (rchar/wchar), storage I/O (read_bytes/write_bytes),
and SQLite database/WAL size.

The successful CI emulator run produced this single-run sample:

| Tracks | Insert | Metadata rewrite | CPU time | PSS delta | Database |
|---:|---:|---:|---:|---:|---:|
| 10,000 | 2,483 ms | 10,254 ms | 5,312 ms | -1,553 KiB | 6.56 MB |
| 50,000 | 16,237 ms | 26,813 ms | 27,504 ms | +1,677 KiB | 32.53 MB |
| 100,000 | 29,380 ms | 38,510 ms | 54,039 ms | +7,290 KiB | 65.07 MB |

FloweryAudioBenchmarkTest generates deterministic PCM16 stereo
WAV inputs at 48 kHz for 1, 10, and 30 seconds. Each input is decoded completely
three times through Symphonia into a reusable typed PCM destination buffer,
without opening AAudio or a USB output device. The test verifies exact decoded
frame counts, packet production, sample rate, channels, valid bit depth, actual
PCM representation, duration, and reusable-buffer capacity. It records wall
time, process CPU time, PSS before/after/delta, logical and storage read bytes,
decoded frames/packets, and combined typed-buffer capacity.

Median values from the same emulator run:

| WAV duration | Decoded frames | Median wall time | Median CPU time | Median PSS delta | Typed-buffer capacity |
|---:|---:|---:|---:|---:|---:|
| 1 s | 48,000 | 2 ms | 16 ms | +60 KiB | 6,400 samples |
| 10 s | 480,000 | 7 ms | 12 ms | +19 KiB | 6,400 samples |
| 30 s | 1,440,000 | 28 ms | 23 ms | +16 KiB | 6,400 samples |

PSS values are before/after snapshots, not peak-memory measurements. rchar
and wchar are logical process byte counts; read_bytes and write_bytes reflect
storage I/O and can be zero when data is served from the page cache. Process
counters include the instrumentation process and should be compared only under
equivalent conditions. The first short-file run also includes runtime warm-up,
so medians are more representative than that cold sample.

The historical MP-7 benchmark run used the earlier `flowery-mp7-audio-benchmark` artifact name. The current workflow publishes the audio CSV as `flowery-audio-benchmark` and the catalog CSV as `flowery-sqlite-benchmark`. The measurements above are emulator diagnostics,
not physical-device performance claims. They do not measure USB transport
throughput, DAC behavior, AAudio callback deadline/jitter, or sustained
hardware playback. Those remain part of MP-9 physical validation.

## MP-8 regression and benchmark validation

MP-8 validates the completed MP-7 changes against the branch CI pipeline. The
successful CI run on 2026-12-18 (workflow run 50331794545, commit
3172e1ee033327d6698ffec5dfa4c2f2c165c7f7) completed all build jobs:

- 501 Rust unit tests passed; 0 failed.
- Android JVM unit tests, Kotlin/JNI declaration checks, native Android target
  compilation, Android ABI/libusb checks, Rust Clippy, APK builds, and Android
  lint completed successfully.
- Android emulator instrumentation completed 24 tests; 0 skipped and 0 failed.
- The benchmark-report collection verified 9 audio-decode rows (three
  durations multiplied by three repetitions) and 3 SQLite catalog rows.
- Debug and release APK assembly completed successfully.

This is a regression/CI result for the tested commit, not a guarantee of
physical USB compatibility. Emulator tests do not validate a real USB host
controller, USB DAC firmware, isochronous transport timing, or analog output.
Compiler warnings remain non-fatal and should be reviewed separately from
test failures.

## MP-9 physical Android and USB DAC validation

MP-9 must be performed on physical Android hardware with the target USB DAC.
Record the Android device/model, Android version/build, DAC manufacturer/model,
USB bus speed, firmware (if available), cable/adapter, power arrangement, and
the exact Flowery commit/APK under test. Preserve logs and descriptor snapshots
for every failure.

Run the following checks in order:

1. Connect and disconnect the DAC repeatedly. Verify USB permission prompts,
   interface discovery, clean session teardown, and recovery after reconnect.
2. Capture the raw configuration descriptors. Verify the selected AudioControl
   and AudioStreaming interfaces, alternate settings, endpoint addresses,
   endpoint attributes/lengths, and feedback endpoint association.
3. Exercise UAC1 and UAC2 devices separately where available. Verify clock
   source/selector/multiplier topology and that unsupported or malformed
   descriptor graphs are rejected without starting playback.
4. Test each DAC-advertised PCM format, valid bit depth, channel count, and
   sample rate. Confirm that the selected alternate setting and packet sizing
   match the negotiated stream configuration.
5. Test asynchronous feedback operation where the DAC advertises it. Record
   feedback values, underruns/overruns, playback status, and any USB transfer
   errors; verify stable long-duration playback.
6. Exercise start, pause, resume, seek, stop, track change, app backgrounding,
   screen lock/unlock, route changes, unplug during playback, and reconnect.
   Verify that resources are released and playback state remains coherent.
7. Run sustained playback for at least 60 minutes for each representative
   device/format combination. Record dropouts, audible glitches, disconnects,
   CPU/memory observations, and device temperature if available.
8. Repeat after a cold app launch and after Android process recreation. Confirm
   that no stale USB session or descriptor state is reused.

A physical test record is complete only when the device/DAC details, selected
UAC version, descriptors, format/rate/channel matrix, test duration, observed
errors, and pass/fail outcome are attached. Do not mark MP-9 passed based on an
emulator run or a successful build alone. The physical validation remains
pending until these records are collected and reviewed.
