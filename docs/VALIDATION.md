# Validation

This document defines the automated checks used to verify Flowery. Physical playback qualification is maintained separately in [PHYSICAL_TEST.md](PHYSICAL_TEST.md).

## Validation layers

| Layer | What it verifies | What it does not prove |
|---|---|---|
| Rust unit tests | Native parsers, planners, PCM conversion, packet scheduling, feedback, lifecycle, and regression behavior | Android device behavior or audible DAC output |
| Kotlin/JVM tests | Android-side policies, state transitions, USB control negotiation, and application logic | USB electrical behavior or physical playback |
| JNI contract checks | Kotlin declarations and native entry points remain compatible | Runtime correctness on every device |
| Android native compilation | Android-gated Rust code compiles for supported ABIs | Physical USB transfer timing |
| Clippy | Correctness, suspicious, and performance lint groups for Android targets | All possible style warnings are errors |
| Android lint | Android resource, manifest, and platform checks | Runtime behavior on every OEM |
| Emulator instrumentation | SQLite catalog and integration behavior on Android API 36 | Physical audio routes, USB DAC firmware, or analog quality |
| Physical device tests | Actual speaker, wired, AAudio, lyrics UI, and USB DAC behavior | Unmeasured analog fidelity or untested devices |

## Automated regression coverage

The CI Rust and Kotlin/JVM suites cover these implementation boundaries. The table summarizes software coverage; it does not imply physical-device qualification.

| Area | Automated coverage |
|---|---|
| USB Audio descriptors | UAC1/UAC2/UAC3 parsing, malformed/truncated descriptor rejection, endpoint layout, feedback association, clock topology, and Full-Speed/High-Speed/SuperSpeed packet-capacity rules |
| USB compatibility planner | Advertised rate/depth selection, source-rate preservation, conversion requirements, provisional/clock-confirmed rate handling, and finalized interface/alternate/endpoint tuple identity |
| PCM conversion | Integer PCM packing, valid-bit/subslot handling, sample-format conversion, stateful resampling, dithering, frame alignment, and output byte-count consistency |
| USB transport | Isochronous packet scheduling, explicit-feedback acquisition/lock, stale-sample rejection, callback cadence diagnostics, transfer re-arm policy, queue back-pressure/wraparound, and packet validation |
| USB lifecycle | Pause/resume, stop, cancellation, disconnect fault injection, callback drain ordering, retained transfer-resource ownership, and safe teardown policy |
| DSD | Container/decoder paths, DSD-to-PCM rate conversion, DoP carrier planning/serialization, and deny-by-default UAC2 Native DSD profile validation |
| AAudio and gapless | Android-target compilation, route-selection policy, callback lifecycle, output-signature checks, next-track prebuffer/handoff, and playback-generation isolation |
| Lyrics and catalog | Parser golden fixtures, timed/plain lyric normalization, embedded/sidecar indexing, SQLite migration/invalidation, and queue-identity lookup |
| Android integration | Kotlin/JNI declaration compatibility, JVM policy tests, APK assembly, Android lint, and SQLite emulator instrumentation |

### JNI contract audit

The CI JNI contract check scans `NativeAudio.kt` and all Rust source modules for the `NativeAudio` JNI exports. It verifies that the declared and exported method names match, that each method has the same parameter count and order, and that Kotlin primitive/reference types map to the corresponding Rust JNI ABI wrappers and return types. The current Kotlin surface contains 69 external declarations. Nullable Kotlin reference parameters and returns retain the same JNI reference ABI; null handling remains a runtime contract and is not proven by signature matching alone.

The audit also inspects native handle ownership and teardown paths for stream decoders, playback sessions, playback queues, playback controllers, and USB sessions. Their registries use synchronized shared state; close/destroy paths remove registered handles, and worker-backed paths coordinate cancellation or shutdown. This source audit is not a substitute for runtime stress tests, Android device lifecycle tests, or physical USB disconnect testing.

CI passed the JNI contract check and the complete workflow for the audited revision. Keep the checker in the local consistency commands below so later Kotlin or Rust signature changes are checked before merge.

### Metadata and Lofty 0.26.0 audit

The metadata regression fixtures cover 14 writable primary-tag formats and their Lofty tag families:

| Audio formats | Primary tag family |
|---|---|
| AAC, AIFF, DFF, DSF, MP3, WAV | ID3v2 |
| APE, Musepack (MPC), WavPack | APEv2 |
| FLAC, Ogg Vorbis, Opus, Speex | Vorbis Comments |
| MP4/M4A | MP4 `ilst` |

The fixtures are pinned copies from the Lofty 0.26.0 test suite under `native/tests/fixtures/metadata/`. Each format regression test writes and reads back title, artist, album, album artist, genre, recording year, track, disc, comment, composer, lyrics, and embedded front-cover artwork. Artwork bytes are compared exactly, not only checked for presence.

APE artwork requires a format-specific path: Lofty's generic `Tag::save_to_path()` path does not serialize `Tag::pictures()` into APEv2 items. Flowery converts the edited generic tag to `ApeTag` and saves through the concrete writer. The generic read representation also does not expose APE cover-art binary items as `Tag::pictures()`, so Flowery reads the APEv2 `Cover Art (Front)` item for metadata JSON.

Descriptor staging now rewinds seekable duplicated descriptors to byte zero and restores the original offset after copying. Non-seekable descriptors that report `ESPIPE` retain streaming-copy behavior. Regression coverage verifies complete staging from a nonzero source offset and restoration of the caller's offset.

Kotlin save verification now compares every metadata field sent to the native writer and checks exact artwork bytes when a new cover is supplied. Lyrics comparison normalizes CRLF/CR line endings. These are software-level file and metadata tests; they do not replace Android SAF provider testing or physical-device audio validation.

### Base64 and JNI integration audit

Artwork Base64 now has a shared Kotlin decoder, `decodeArtworkBase64()`, for the standard unwrapped Base64 representation used by native tag JSON and the tag editor. It rejects negative configured limits, checks the encoded-character upper bound before allocating the decoded byte array, then checks the actual decoded size. The application limit is 25 MiB. Empty input maps to an empty byte array; malformed input is rejected by the standard Base64 decoder.

Regression tests cover empty input, exact byte preservation for valid Base64, acceptance at the exact decoded-size limit, rejection when the encoded length exceeds the preflight bound, rejection when the decoded payload exceeds the limit, malformed input, and a negative configured limit.

On the native side, JNI byte-array conversion reads the Java array length and checks it before allocating or copying into a Rust `Vec<u8>`. Artwork input is limited to 25 MiB; USB descriptor snapshots are limited to 1 MiB. Native artwork-to-JSON encoding also refuses payloads above the 25 MiB artwork limit before Base64 expansion. JNI conversion errors are surfaced as Java argument errors on the validated entry points rather than silently truncating the payload.

The JNI array helper copies bytes into Rust-owned memory; the resulting `Vec<u8>` owns its data independently of the Java array after conversion. The checks establish bounded copies for the covered entry points, but do not prove a global process-memory ceiling: JSON strings, Base64 text, decoder buffers, and other application allocations remain separate allocations. The tests are software-level regression coverage, not a stress test on every Android runtime or device.

CI validates native tests, generated lyric fixtures, Kotlin/native JNI declaration compatibility, Android native builds, JVM tests, APK assembly, lint, and emulator instrumentation. JNI signature compatibility does not by itself prove runtime nullability, exception propagation, or all byte-array lifecycle behavior; those contracts require their own tests as coverage is expanded.

### Ring buffer and streaming audit

The USB PCM decode-to-submit path uses a bounded single-producer/single-consumer byte ring sized for 16,384 complete PCM frames. Decoder output is split into chunks of at most 2,048 frames, and both queue insertion and consumption enforce complete-frame alignment. The producer reserves the occupancy counter atomically before publishing bytes; when capacity is unavailable, backpressure waits for the USB consumer instead of dropping a chunk. Stop requests cancel a producer waiting for queue space. EOF and decoder errors are published as terminal state while already queued PCM remains available to drain.

Regression coverage exercises exact-capacity and full-queue behavior, frame-alignment rejection, producer backpressure and cancellation, producer panic and terminal errors, FIFO transfer across producer/consumer threads, variable chunk sizes, repeated ring wraparound, and occupancy remaining within the configured capacity. The concurrent sequence tests compare the complete received byte stream with the producer's expected sequence to detect loss, duplication, or reordering.

The AAudio output path uses an SPSC ring with a callback-owned consumer. The callback copies directly into the AAudio destination without allocating a temporary PCM vector, zero-fills a short read, and accounts only complete frames as played. Queue EOF stops the callback after the final queued bytes are consumed. A regression test covers the exact-boundary case where the final queued frames fill the callback request completely; this avoids an unnecessary additional silent callback after terminal EOF. Track EOF remains non-terminal for a retained queue output, allowing the next track to attach without stopping the stream.

The callback and queue tests are software-level evidence. They do not establish physical-device callback timing, audible continuity, USB scheduling behavior, or disconnect recovery on every Android device. Those remain part of physical-device validation.

### USB lifecycle and disconnect recovery audit

USB Direct teardown is fail-closed. The native worker stops submitting new audio, requests cancellation for submitted audio and feedback transfers, and waits for every completion callback to be observed. A successful cancellation request, including `LIBUSB_ERROR_NOT_FOUND`, is not treated as callback completion. The transfer-drain deadline is 2 seconds; if any callback remains outstanding, submitted transfer allocations and the libusb session are retained.

The worker join is bounded to 3 seconds. This applies both to an active session stop/close and to cleanup after startup validation fails, times out, or exits without a startup result. If the worker panics or exceeds the deadline, the session is marked unsafe and terminal: it cannot be restarted or removed from the native registry, and Kotlin retains the Android USB connection/file descriptor. The Android connection is closed only after native close confirms safe teardown.

Regression coverage includes cancellation result classification, out-of-order audio and feedback callback draining, callback completion at the drain deadline, timeout resource retention, disconnect status mapping, event-loop failure, sticky unsafe-session state, repeated detach/reconnect policy, and bounded startup-worker join outcomes (clean exit, panic, and timeout). Kotlin tests verify that the Android connection closes only after native drain succeeds and is retained when native close fails or throws.

These tests validate lifecycle policy and ownership handling in software. They do not simulate the kernel/libusb behavior of every Android host controller, prove that a physical detach always produces a particular callback sequence, or replace physical unplug/reconnect testing on supported Android devices and DACs.

### Rust unit-test baseline

The latest completed native regression suite ran `cargo test --locked`: **525 passed, 0 failed, 0 ignored**. Coverage includes decoder and streaming paths, metadata/artwork handling, PCM formatting and resampling, DSD/DST decoding and transport, UAC descriptor parsing and USB scheduling/feedback, queue lifecycle, playback policy, and gapless/session lifecycle. Representative test modules include `streaming`, `artwork_tag_tests`, `pcm_format`, `high_quality_resampler`, `dsd_engine`, `dsd_file_reader`, `dst_decoder`, `usb_audio`, `usb_feedback`, `usb_isochronous`, `usb_stream`, `queue`, and `playback_policy`.

This is software regression evidence only. It does not replace physical USB/DAC validation, and it does not establish audible output or hardware timing.

A passing unit test validates the code path it executes. A parser fixture does not simulate a DAC, a native Android cross-compile does not execute device callbacks, and an emulator test does not qualify physical audio output.

## Local automated checks

Run native tests:

```bash
cd native
cargo test --locked
cd ..
```

Run Android JVM tests, Android instrumentation compilation, APK builds, and lint:

```bash
gradle --no-daemon --warning-mode all \
  testDebugUnitTest \
  compileDebugAndroidTestKotlin \
  assembleDebug \
  assembleRelease \
  lintDebug
```

Run repository consistency checks:

```bash
python3 scripts/validate_versioning.py
python3 scripts/generate_lyrics_fixtures.py --check
python3 scripts/check_jni_contract.py
python3 scripts/check_docs.py
```

For Android-target Rust checks, CI builds the shared libusb library for each ABI, verifies its version and ELF architecture, runs Clippy, compiles Android native test targets, and builds the release native libraries.

## Continuous integration

The workflow is `.github/workflows/build.yml`. It runs on pushes to `main` and `try`, pull requests, and manual dispatch.

The workflow uses the Android CLI for SDK package installation and emulator lifecycle management. The legacy `android-actions/setup-android` action has been removed.

### Toolchain contract

| Component | Pinned configuration |
|---|---|
| Java | 17 |
| Gradle | 9.9.4 |
| Android Gradle Plugin | 9.5.2 |
| Compile SDK | 37.2 |
| Target SDK | 36 |
| Minimum SDK | 26 |
| Build Tools | 36.0.0 |
| NDK | 30.0.16248370 |
| Rust targets | `aarch64-linux-android`, `x86_64-linux-android` |
| libusb | 1.0.30 shared library |

The Android CLI installs Platform Tools, Android SDK Platform 37.2 and 36, Build Tools 36.0.0, and the pinned NDK. The emulator job installs the Android 36 Google APIs x86_64 system image and emulator package.

The AVD is named `medium_phone`. CI pins it to API 36 and x86_64, starts it with cold/headless flags, and retains the SwiftShader GPU configuration. The job waits for `sys.boot_completed=1` and verifies the API level and ABI before instrumentation. Emulator startup diagnostics are uploaded even when startup or instrumentation fails.

### CI test sequence

1. Validate application version and changelog.
2. Validate Markdown structure, required documentation, physical test categories, ADB commands, and local file/heading links.
3. Install the Android SDK packages and pinned NDK with Android CLI.
4. Install Rust stable and the Android target triples.
5. Audit the locked Cargo dependency tree, duplicate transitive versions, and resolved features for both Android targets.
6. Run native Rust tests and generated lyric fixture checks.
7. Verify Kotlin/native JNI declarations.
8. Build shared libusb 1.0.30 libraries and verify both ELF ABIs.
9. Run Android-target Clippy and compile native test targets for both ABIs.
10. Build native Android libraries.
11. Verify Android CLI, ADB, Build Tools, SDK metadata, and NDK compiler.
12. Run Android JVM tests, compile instrumentation sources, assemble debug/release APKs, and run lint.
13. Create and start the Android 36 emulator, then run SQLite instrumentation.
14. Validate SQLite benchmark output (header plus three data rows) and audio benchmark output (header plus nine data rows).
15. Upload APKs, both benchmark reports, and emulator startup diagnostics.

The emulator setup keeps the existing device profile and SwiftShader setting. QEMU shared-library dependencies are checked with the emulator's bundled library directories included in `LD_LIBRARY_PATH`.

## Lint policy

Android-target Clippy treats these groups as errors:

- `clippy::correctness`
- `clippy::suspicious`
- `clippy::perf`

Other Clippy diagnostics remain visible as warnings while they are addressed incrementally. A blanket `-D warnings` is not enabled because staged or intentionally unused native components and the remaining warning backlog would otherwise stop the complete Android regression pipeline before later gates run.

Do not suppress correctness, suspicious, or performance diagnostics globally. Keep Native UAC2 DSD fail-closed until a validated production device profile and live session path exist.

## Documentation consolidation policy

The repository maintains four technical guides, each with one clear source of truth:

| Document | Owns |
|---|---|
| `ARCHITECTURE.md` | Current implementation, component boundaries, runtime data flow, and code-level contracts |
| `BUILDING.md` | Toolchain requirements, Android CLI SDK setup, native/Android build commands, and signing |
| `PHYSICAL_TEST.md` | Physical-device test results, device/route/format coverage, repeatable hardware procedures, and ADB capture commands |
| `VALIDATION.md` | CI workflow, automated tests, emulator checks, documentation checks, and validation policy |

Apply these rules to every documentation change:

1. **Update by topic, not by development phase.** Do not create phase, milestone, MP, or stage documents/headings. Add new evidence to the existing feature/category section.
2. **Keep one canonical test record per category and scenario.** When the same test is repeated on another date with the same device, route, and parameters, update the category's summary with the newest result and date. Keep a short dated history only when it adds a new configuration, regression, diagnostic exception, or meaningful comparison. Do not copy the full test description into a second section.
3. **Merge comparable repetitions; preserve distinct coverage.** Combine repeated seek, pause/resume, track-change, format, or route tests into one matrix. Keep separate rows when device, protocol, sample rate, bit depth, route, or acceptance criteria differ. Never merge unlike configurations into one unqualified PASS.
4. **Preserve evidence and limits.** Every physical result must state date (or explicitly say it was not preserved), device/route, tested format or operation, result, and what the evidence does not prove. Retain failures and diagnostic exceptions; a newer PASS does not erase an earlier regression or a non-clean stream ending.
5. **Separate physical evidence from software evidence.** CI, unit tests, parser fixtures, emulator tests, and compile checks belong in `VALIDATION.md` (or implementation contracts in `ARCHITECTURE.md`). They must not be presented as physical playback results.
6. **Keep capture instructions reproducible.** Put ADB commands in the relevant physical-test procedure or the shared ADB capture section. Do not put CI run IDs, commit hashes used only as test provenance, raw `.log` / `.txt` capture filenames, or companion-log links in the physical results. Describe the test outcome in plain language instead.
7. **Verify documentation against source code.** Before changing a behavior or configuration claim, inspect the implementation and its tests at the target branch/commit. Check toolchain pins against Gradle and Android build files, and check runtime claims against Kotlin/Rust implementation. Correct stale claims rather than carrying them forward.
8. **Maintain navigation and remove duplicates safely.** Update README links and all local Markdown links when moving content. Delete an old document only after its unique information has been migrated and its references have been updated. Keep release, legal, and project policy files when they serve a distinct purpose.
9. **Run the complete validation gate after documentation changes.** Run `scripts/check_docs.py`, relevant source/test checks, and the full CI workflow. Finalize only when all jobs pass, all local file and heading links resolve, and the physical-test category index still covers every required category.

For repeated tests, prefer a single category entry such as:

```markdown
### USB Direct — Seek

| Date | Device / route | Coverage | Result |
|---|---|---|---|
| YYYY-MM-DD | DAC / UAC version | Baseline seek positions | PASS |
| YYYY-MM-DD | Same DAC / UAC version | Repeated seek and unplug during seek | PASS |

Current result: PASS, latest test YYYY-MM-DD. Position accuracy: measured / not measured.
```

Do not add another `Seek phase` section for the next regression. Update this record and retain older rows only when they provide useful history.

## Current migration and validation status

Android SDK installation, emulator creation/start/stop, SDK tool verification, and SDK/NDK/Gradle consistency are handled by Android CLI and the active workflow. The pinned toolchain audit and complete CI pipeline have passed, including native tests, Android-target compilation, JVM tests, lint, emulator boot, SQLite instrumentation, benchmark checks, and artifact uploads.

The current documentation revision must pass the complete workflow after every consolidation change. The latest successful CI run is evidence for the exact commit tested, not a permanent exemption for later edits.

## Interpreting results

- A successful CI run establishes only the checks executed by that workflow.
- Emulator instrumentation does not establish physical speaker, wired headset, AAudio, USB host, or DAC compatibility.
- A native compile does not execute Android-only callbacks or USB transfers on real hardware.
- A physical PASS applies only to the named device, descriptor, route, and tested format matrix recorded in [PHYSICAL_TEST.md](PHYSICAL_TEST.md).
- Do not claim bit-perfect output, analog fidelity, latency, or support for an untested DAC without the corresponding measurement.

## Documentation checks

`scripts/check_docs.py` enforces the four maintained documents, required physical test categories, ADB capture commands, README links, and local Markdown references. It also rejects stale physical-test document paths, phase/stage headings, and historical CI-run identifiers in maintained technical guides.
