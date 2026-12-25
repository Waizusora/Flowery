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
2. Validate Markdown structure, required documentation, physical test categories, ADB commands, and local links.
3. Install the Android SDK packages and pinned NDK with Android CLI.
4. Install Rust stable and the Android target triples.
5. Run native Rust tests and generated lyric fixture checks.
6. Verify Kotlin/native JNI declarations.
7. Build shared libusb 1.0.30 libraries and verify both ELF ABIs.
8. Run Android-target Clippy and compile native test targets for both ABIs.
9. Build native Android libraries.
10. Verify Android CLI, ADB, Build Tools, SDK metadata, and NDK compiler.
11. Run Android JVM tests, compile instrumentation sources, assemble debug/release APKs, and run lint.
12. Create and start the Android 36 emulator, then run SQLite instrumentation.
13. Validate SQLite benchmark output (header plus three data rows) and audio benchmark output (header plus nine data rows).
14. Upload APKs, both benchmark reports, and emulator startup diagnostics.

The emulator setup keeps the existing device profile and SwiftShader setting. QEMU shared-library dependencies are checked with the emulator's bundled library directories included in `LD_LIBRARY_PATH`.

## Lint policy

Android-target Clippy treats these groups as errors:

- `clippy::correctness`
- `clippy::suspicious`
- `clippy::perf`

Other Clippy diagnostics remain visible as warnings while they are addressed incrementally. A blanket `-D warnings` is not enabled because staged or intentionally unused native components and the remaining warning backlog would otherwise stop the complete Android regression pipeline before later gates run.

Do not suppress correctness, suspicious, or performance diagnostics globally. Keep Native UAC2 DSD fail-closed until a validated production device profile and live session path exist.

## Current migration and validation status

Android SDK installation, emulator creation/start/stop, SDK tool verification, and SDK/NDK/Gradle consistency are handled by Android CLI and the active workflow. The pinned toolchain audit and complete CI pipeline have passed, including native tests, Android-target compilation, JVM tests, lint, emulator boot, SQLite instrumentation, benchmark checks, and artifact uploads.

A subsequent documentation-only update must still pass the current workflow before the documentation consolidation is considered complete.

## Interpreting results

- A successful CI run establishes only the checks executed by that workflow.
- Emulator instrumentation does not establish physical speaker, wired headset, AAudio, USB host, or DAC compatibility.
- A native compile does not execute Android-only callbacks or USB transfers on real hardware.
- A physical PASS applies only to the named device, descriptor, route, and tested format matrix recorded in [PHYSICAL_TEST.md](PHYSICAL_TEST.md).
- Do not claim bit-perfect output, analog fidelity, latency, or support for an untested DAC without the corresponding measurement.

## Documentation checks

`scripts/check_docs.py` enforces the four maintained documents, required physical test categories, ADB capture commands, README links, and local Markdown references. It also rejects stale physical-test document paths and historical CI-run identifiers in the maintained physical test record.
