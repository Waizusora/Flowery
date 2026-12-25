# Building Flowery

## Prerequisites

Install the following tools:

- JDK 17
- Gradle 9.9.4
- Android Gradle Plugin 9.5.2
- Kotlin Compose Compiler Plugin 2.5.0
- Android SDK Platform 37.2
- Android Build Tools 36.0.0
- Android NDK 30.0.16248370
- Rust stable toolchain with rustc 1.95 or newer
- Rust Android targets:
  - `aarch64-linux-android` (Android ABI `arm64-v8a`)
  - `x86_64-linux-android` (Android ABI `x86_64`)
- `cargo-ndk`
- `pkg-config` and the host libusb 1.0 development package for native host tests (for example, `libusb-1.0-0-dev` on Ubuntu)
- Host C build tools (`make`, a C compiler, `curl`, `tar`, and `file`) for the Android libusb build script

Flowery builds native Android libraries only for 64-bit ARM and 64-bit x86 devices. The 32-bit ARM ABI (`armeabi-v7a`) is not supported.

The Android Gradle configuration compiles against Android API 37.2 (`compileSdk = 37`, minor API level 2) to satisfy the current Compose/AndroidX AAR metadata requirements. It keeps `minSdk 26`, `targetSdk 36`, and Java/Kotlin target 17; raising `compileSdk` does not opt the app into newer target-SDK runtime behavior. AGP 9 supplies built-in Kotlin support; the Compose compiler is configured with the Kotlin Compose Compiler Plugin.

## Test Rust and build Android native libraries

Run host tests first; they link against the host libusb development package:

```bash
cd native
cargo test --locked
cd ..
```

Build the shared Android libusb 1.0.30 libraries, then compile each ABI with
its matching `pkg-config` metadata. The ABI-specific loop is required because
`libusb1-sys` must resolve the correct target library for each cross-build:

```bash
bash scripts/build_android_libusb_shared.sh
cd native
for abi in arm64-v8a x86_64; do
  export PKG_CONFIG_PATH="$PWD/prebuilt/libusb/$abi/lib/pkgconfig"
  cargo ndk --platform 26 -t "$abi" -o ../app/src/main/jniLibs build --release
done
cd ..
```

If `Cargo.lock` is not present or is intentionally being refreshed, generate it before using `--locked`:

```bash
cd native
cargo generate-lockfile
cargo test --locked
```

## Build Android APKs

With the Android SDK and pinned NDK installed:

```bash
gradle --no-daemon assembleDebug assembleRelease
```

Typical output locations:

- Debug APK: `app/build/outputs/apk/debug/`
- Release APK: `app/build/outputs/apk/release/`

A release build is unsigned unless signing is configured.

## Configure release signing

The Gradle build reads these environment variables:

- `FLOWERY_KEYSTORE_PATH`: filesystem path to a JKS or PKCS12 keystore.
- `KEYSTORE_PASSWORD`: keystore password.
- `KEY_ALIAS`: signing key alias.
- `KEY_PASSWORD`: signing key password.

Do not place signing material in source control. Keep keystore files and passwords in a secure secret store.

## GitHub Actions

The workflow at `.github/workflows/build.yml` runs for:

- Pushes to `main` and `try`.
- Pull requests.
- Tags matching `v*`.
- Manual workflow dispatch.

The build job configures JDK 17 and Gradle 9.9.4, installs Android SDK Platform 37.2, Platform Tools, Build Tools 36.0.0, and NDK 30.0.16248370 with the Android CLI, then installs Rust stable with the `aarch64-linux-android` and `x86_64-linux-android` targets. It generates the native Cargo lockfile, runs native Rust unit tests and lyric-fixture checks, verifies the Kotlin/native JNI contract, builds the shared libusb 1.0.30 libraries, runs Android-target Clippy and native test-target compilation for both ABIs, runs Android JVM tests and lint, and assembles debug and release APKs. The emulator package set (Android 36 platform, emulator, and Google APIs x86_64 system image) is also installed with the Android CLI. The workflow no longer uses `android-actions/setup-android@v4`; required SDK tools are explicitly checked after installation, and Android CLI creates and manages the AVD. It starts with explicit cold/headless flags and keeps SwiftShader unchanged. CI verifies API 36 and x86_64 before connected SQLite instrumentation runs. It validates the SQLite benchmark CSV (header plus three records) and audio benchmark CSV (header plus nine records), then uploads APKs, both benchmark reports, and emulator startup diagnostics. Phase 3 passed CI run [#51789003801](https://github.com/Waizusora/Flowery/actions/runs/51789003801) on commit `07df926d6a1ff5b6cd82f3916edab3a99784c1ad`. See the [consolidated CI and toolchain history](#consolidated-ci-and-toolchain-history) for migration decisions and validation evidence. These CI checks do not replace physical USB DAC validation.

The workflow uploads APKs as the `flowery-apks` artifact. A tag matching `v*` also publishes the release APK through GitHub Releases.

Configure these repository secrets for signed CI releases:

- `KEYSTORE_BASE64`: Base64-encoded keystore contents.
- `KEYSTORE_PASSWORD`: keystore password.
- `KEY_ALIAS`: signing key alias.
- `KEY_PASSWORD`: signing key password.

If the secrets are absent, CI still assembles the release variant but does not sign it.

## Troubleshooting

### Rust target is missing

Install the supported Android targets with rustup:

```bash
rustup target add aarch64-linux-android x86_64-linux-android
```

### cargo-ndk is unavailable

Install it with:

```bash
cargo install cargo-ndk --locked
```

### Native build cannot find the Android NDK

Confirm that Android Studio/SDK Manager installed NDK version `30.0.16248370` and that the Android Gradle Plugin can locate the SDK.

### Release APK is unsigned

This is expected unless a keystore path and all signing credentials are configured. Never commit credentials to resolve this warning.


## NDK 30 validation record

NDK `30.0.16248370` passed Flowery CI run [#4090](https://github.com/Waizusora/Flowery/actions/runs/51527328441) on branch `try` (commit `806bf58056a191347c196960bfd077f0f91ee588`). The run passed native unit tests, Android libusb builds and ELF ABI checks for `arm64-v8a` and `x86_64`, Android-target Rust Clippy, native Android test-target compilation, native library builds, Android JVM tests, APK assembly, lint, and SQLite emulator instrumentation tests. CI success is build/test evidence only; it does not qualify physical USB DAC playback or establish audio-quality/latency improvements.


## Kotlin warning cleanup validation

The Kotlin compiler diagnostic `RETURN_VALUE_NOT_USED` was removed from the
resource-cleanup paths in `PlaybackSourceDescriptor.kt`,
`PreparedPlaybackResources.kt`, `PreparedPlaybackSlot.kt`,
`UsbDacHardwareVolume.kt`, and `UsbNativePlaybackSession.kt`. Best-effort
cleanup remains explicit: failures during teardown do not replace an original
preparation failure or prevent subsequent owned resources from being released.

Validation: branch `try`, commit
`2e41d915565a25786f01140b2d54556512148a63`, CI run
[#51645589074](https://github.com/Waizusora/Flowery/actions/runs/51645589074)
completed successfully. The workflow passed native unit tests, lyric fixture
checks, JNI contract verification, Android libusb/ABI checks, Android-target
Rust Clippy, native Android compilation, Android JVM tests, debug/release APK
assembly, lint, and SQLite emulator instrumentation tests. The Kotlin compiler
warning collector reported zero `RETURN_VALUE_NOT_USED` diagnostics in this
run.

### Tooling warnings distinguished from source warnings

The same CI run still emitted Android SDK metadata parser messages stating that
the installed parser understands SDK XML only through version 3 while it
encountered version 4, including unrecognized `beta-api-level` and
`beta-number` package metadata. These originate from SDK tooling/package
metadata compatibility, not Kotlin source diagnostics. The JVM also emitted
class-data-sharing and native memory-unmap messages; these are runtime/tooling
messages, not Kotlin compiler warnings. Rust DSD `dead_code`/unused-method
warnings remain intentionally deferred for a separate reachability audit.

## Rust warning cleanup validation

The warning cleanup on branch `try` removed the targeted
`clippy::useless_conversion` diagnostic in `lyrics.rs` and
`clippy::redundant_closure_call` diagnostics in the JNI and AAudio code.
The JNI exception handling and the output-scheduler closure invocation remain
intact.

Validation: commit
`f803a21278d621724c9da18b9bedd01205149822`, CI run
[#51719039037](https://github.com/Waizusora/Flowery/actions/runs/51719039037)
completed successfully. Native unit tests passed (506/506); Android-target
Clippy and native compilation passed for `arm64-v8a` and `x86_64`; Android
JVM tests, debug/release APK assembly, `lintDebug`, and connected Android
instrumentation tests also passed.

The remaining Rust warnings in this run are limited to deferred
`dead_code` diagnostics in the DSD implementation:
`dsd_engine.rs`, `dsd_pipeline.rs`, and `dsd_usb_transport.rs`.
These are intentionally left for a separate reachability/API-usage audit.
The OpenJDK class-data-sharing warning is emitted by the JVM test runtime and
is not a Kotlin source diagnostic. CI success does not replace physical USB
DAC validation.


---

# Consolidated CI and toolchain history

These migrated records retain the Android CLI migration decisions, phase validation evidence, and Rust lint policy. The active build configuration remains authoritative over historical snapshots.


---

## Migrated source: `docs/CI_ANDROID_SDK_MIGRATION.md`

##### Android SDK and emulator CI migration

###### Status: phases 1, 2, and 3 complete

Phase 1 passed CI run [#51757083784](https://github.com/Waizusora/Flowery/actions/runs/51757083784). Phase 2 passed CI run [#51779196665](https://github.com/Waizusora/Flowery/actions/runs/51779196665) on branch `try`, commit `c160701ea3b568f5b3983f392ddfb4f6d36874c4`, completed successfully on 2026-12-25.

The migration is intentionally incremental. Android CLI now installs the SDK packages used by the workflow, while the existing command-line tools setup and `avdmanager` path remain in place for AVD creation. This avoids changing SDK installation, emulator management, and Gradle configuration in one step.

###### What phase 1 changes

The workflow uses the official Android CLI installer and `android sdk install` for:

- Platform Tools
- Android SDK Platform 37.2
- Android Build Tools 36.0.0
- Android NDK 30.0.16248370
- Android SDK Platform 35 for emulator instrumentation
- Android Emulator
- Google APIs x86_64 system image for Android 35

The emulator package step verifies that `system.img` and `package.xml` exist. `devices.xml` is optional: this run did not contain it, and the workflow correctly continued without treating its absence as a failure.

The workflow also builds `LD_LIBRARY_PATH` from the emulator's bundled shared-library directories before running `ldd` against QEMU. This resolves the earlier false-positive dependency failure caused by checking Android's private emulator libraries without their library search paths. The QEMU dependency check passed in this run.

###### Compatibility retained for now

The workflow still uses `android-actions/setup-android@v4` to provision pinned command-line tools revision `15859902`. Phase 2 replaces the legacy AVD creation/start path with Android CLI device management; the setup action remains temporarily for the command-line tools dependency until phase 3.

The setup action logged that the runner initially had command-line tools revision 20.0, then downloaded the requested revision 15859902. This is a version-selection message from the setup action, not a build failure. The workflow does not invoke `sdkmanager` directly for package installation in the migrated steps.

Gradle, Android Gradle Plugin, compile SDK configuration, NDK version, Rust toolchain, and the build/test task graph were not broadly changed as part of this migration.

###### Phase 1 validation

The successful run confirms these gates:

- Android CLI package installation completed.
- The Android 35 emulator system image was unpacked; required image metadata and image file checks passed.
- QEMU's `ldd` check completed without unresolved shared-library dependencies.
- The emulator reached `sys.boot_completed=1`; otherwise the shell step would have failed before instrumentation.
- `gradle --no-daemon connectedDebugAndroidTest` completed successfully.
- The SQLite benchmark CSV passed the four-line validation (header plus three records).
- The audio benchmark CSV passed the ten-line validation (header plus nine records).
- All three artifacts were uploaded successfully:
  - [flowery-apks](https://github.com/Waizusora/Flowery/actions/runs/51757083784/artifacts/17838555208)
  - [flowery-audio-benchmark](https://github.com/Waizusora/Flowery/actions/runs/51757083784/artifacts/17838481086)
  - [flowery-sqlite-benchmark](https://github.com/Waizusora/Flowery/actions/runs/51757083784/artifacts/17837069516)

The build job passed. The release-publishing job was skipped as expected because this was not a version-tag build.

###### Phase 2 changes

Phase 2 moves AVD lifecycle management to the Android CLI while preserving the existing build and instrumentation gates:

- Android CLI creates the `medium_phone` AVD using the Android 36 Google APIs x86_64 system image.
- Android CLI starts the AVD with explicit `--cold --headless` flags.
- The AVD retains `hw.gpu.mode=swiftshader`; GPU configuration was deliberately not changed during the startup isolation test.
- CI waits for `sys.boot_completed=1` and asserts API level 36 and ABI `x86_64`.
- Emulator startup diagnostics are collected and uploaded even when the emulator or instrumentation step fails. The diagnostic bundle includes emulator version, acceleration check, AVD configuration, emulator log, ADB state/logcat, QEMU dependency output, and crash database files when present.

###### Phase 2 validation

CI run [#51779196665](https://github.com/Waizusora/Flowery/actions/runs/51779196665) passed on branch `try`, commit `c160701ea3b568f5b3983f392ddfb4f6d36874c4`.

- Android CLI created and started the AVD successfully with cold, headless startup.
- Boot and device-property checks passed: Android API 36, x86_64.
- `connectedDebugAndroidTest` completed successfully on `medium_phone`; Gradle reported 16 tests.
- SQLite benchmark CSV validation passed (header plus three records).
- Audio benchmark CSV validation passed (header plus nine records).
- All four artifacts uploaded successfully: `flowery-emulator-diagnostics`, `flowery-audio-benchmark`, `flowery-sqlite-benchmark`, and `flowery-apks`.
- The build job passed. Release publishing was skipped as expected for a non-tag build.


###### Phase 3 changes and validation

Phase 3 removes the remaining `android-actions/setup-android@v4` dependency. The workflow now installs the Android CLI directly, uses it to install SDK packages and manage the AVD, and explicitly validates the SDK tools needed by subsequent build and emulator steps. The emulator executable check runs after the emulator package installation, avoiding a false failure when the emulator package is not yet present.

CI run [#51789003801](https://github.com/Waizusora/Flowery/actions/runs/51789003801) passed on branch `try`, commit `07df926d6a1ff5b6cd82f3916edab3a99784c1ad`.

- The legacy `android-actions/setup-android@v4` action is absent from the workflow.
- Android CLI SDK installation and SDK tool verification passed.
- Rust native tests, Android-target Clippy, native target compilation, and native library builds passed.
- Android JVM tests, APK assembly, and lint passed.
- Android CLI installed the emulator and system image; the AVD cold/headless startup and device checks passed.
- SQLite emulator instrumentation and both benchmark CSV validations passed.
- All four artifacts uploaded successfully: APKs, SQLite benchmark, audio benchmark, and emulator diagnostics.

This run validates the Phase 3 migration without changing the previously passing emulator profile, SwiftShader configuration, instrumentation, or benchmark gates.

###### Migration roadmap status

1. **Phase 4 — configuration review: COMPLETE.** SDK/NDK pinning, Gradle integration, workflow consistency, and the libusb NDK discovery script were audited. The pinned NDK revision is enforced by the build script. CI run [#51792149383](https://github.com/Waizusora/Flowery/actions/runs/51792149383) passed on commit `87df3445dab8c4e5ae2db46971d450873f93e117`.

Each phase must pass emulator boot, SQLite instrumentation, both benchmark CSV validations, and all artifact uploads before its documentation is marked complete. CI success is software validation; it does not replace physical USB DAC testing.



---

## Migrated source: `docs/CI_RUST_LINT_POLICY.md`

##### Rust Clippy CI policy

The Android-target Clippy step runs for both `aarch64-linux-android` and
`x86_64-linux-android` with the following deny-level lint groups:

- `clippy::correctness`
- `clippy::suspicious`
- `clippy::perf`

These groups make likely correctness defects, suspicious constructs, and
performance regressions fail CI. Other Clippy diagnostics remain visible in the
job log as warnings while the repository is migrated incrementally.

###### Why CI does not use `-D warnings` yet

A blanket `-D warnings` was enabled on 2026-12-13 and exposed a large pre-existing
lint backlog across audio conversion, USB transport, AAudio, and tests, as well
as Rust `dead_code` diagnostics for deliberately staged DSD/UAC2 components
that are not yet connected to the live playback path. That made the build stop
before Android native compilation, APK assembly, JVM tests, and emulator tests.

Treating every warning as a build error before classifying and resolving that
backlog would block the full regression suite without improving its coverage.
The narrower deny-level groups retain high-value CI enforcement while keeping
all remaining diagnostics visible for incremental cleanup.

###### Migration requirements

1. Fix correctness, suspicious, and performance diagnostics rather than
   suppressing them globally.
2. Keep staged UAC2 Native DSD code fail-closed until the live session path and
   validated device profile are complete; do not make unused code appear live
   merely to silence `dead_code`.
3. Resolve style and complexity warnings in focused changes with regression
   tests for affected audio and USB behavior.
4. Reconsider `-D warnings` only after the remaining warnings have been
   classified and the full Android CI pipeline can run.



## Phase 4 toolchain audit — 2026-12-25

The active configuration is pinned consistently: Android `compileSdk 37.2`, `minSdk 26`, `targetSdk 36`, Build Tools `36.0.0`, NDK `30.0.16248370`, AGP `9.5.2`, Gradle `9.9.4`, and Java/Kotlin target 17. The libusb Android build script now discovers only the pinned NDK version and validates `source.properties` before invoking the toolchain. CI run [#51792149383](https://github.com/Waizusora/Flowery/actions/runs/51792149383) passed on commit `87df3445dab8c4e5ae2db46971d450873f93e117`; native tests, lyric fixture checks, JNI contract, Android libusb/ELF ABI checks, Rust Clippy, native compilation, Android JVM tests, APK builds, lint, SQLite emulator instrumentation, and all four artifact uploads passed. Artifacts: APKs, SQLite benchmark, audio benchmark, and emulator diagnostics. CI success is not physical audio qualification.
