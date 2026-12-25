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
- CMake 3.22.1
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

With Android SDK, NDK, and CMake installed:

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

The build job configures JDK 17 and Gradle 9.9.4, installs Android SDK Platform 37.2, Platform Tools, Build Tools 36.0.0, and NDK 30.0.16248370 with the Android CLI, then installs Rust stable with the `aarch64-linux-android` and `x86_64-linux-android` targets. It generates the native Cargo lockfile, runs native Rust unit tests and lyric-fixture checks, verifies the Kotlin/native JNI contract, builds the shared libusb 1.0.30 libraries, runs Android-target Clippy and native test-target compilation for both ABIs, runs Android JVM tests and lint, and assembles debug and release APKs. The emulator package set (Android 36 platform, emulator, and Google APIs x86_64 system image) is also installed with the Android CLI. The workflow no longer uses `android-actions/setup-android@v4`; required SDK tools are explicitly checked after installation, and Android CLI creates and manages the AVD. It starts with explicit cold/headless flags and keeps SwiftShader unchanged. CI verifies API 36 and x86_64 before connected SQLite instrumentation runs. It validates the SQLite benchmark CSV (header plus three records) and audio benchmark CSV (header plus nine records), then uploads APKs, both benchmark reports, and emulator startup diagnostics. Phase 3 passed CI run [#51789003801](https://github.com/Waizusora/Flowery/actions/runs/51789003801) on commit `07df926d6a1ff5b6cd82f3916edab3a99784c1ad`. See [Android SDK and emulator CI migration](CI_ANDROID_SDK_MIGRATION.md) for the phased plan and validation evidence. These CI checks do not replace physical USB DAC validation.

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
