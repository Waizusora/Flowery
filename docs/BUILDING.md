# Building Flowery

## Prerequisites

Install the following tools:

- JDK 17
- Gradle 8.14.8
- Android SDK Platform 35
- Android Build Tools 35.0.0
- Android NDK 27.2.12479018
- CMake 3.22.1
- Rust stable toolchain with rustc 1.87 or newer
- Rust Android targets:
  - `aarch64-linux-android` (Android ABI `arm64-v8a`)
  - `x86_64-linux-android` (Android ABI `x86_64`)
- `cargo-ndk`
- `pkg-config` and the host libusb 1.0 development package for native host tests (for example, `libusb-1.0-0-dev` on Ubuntu)
- Host C build tools (`make`, a C compiler, `curl`, `tar`, and `file`) for the Android libusb build script

Flowery builds native Android libraries only for 64-bit ARM and 64-bit x86 devices. The 32-bit ARM ABI (`armeabi-v7a`) is not supported.

The Android Gradle configuration sets minSdk 26, targetSdk 35, and Java/Kotlin target 17.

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

The build job configures JDK 17 and Gradle 8.14.8, installs Android SDK Platform 35, Build Tools 35.0.0, and NDK 27.2.12479018, then installs Rust stable with the `aarch64-linux-android` and `x86_64-linux-android` targets. It generates the native Cargo lockfile, runs native Rust unit tests and lyric-fixture checks, verifies the Kotlin/native JNI contract, builds the shared libusb 1.0.30 libraries, runs Android-target Clippy and native test-target compilation for both ABIs, runs Android JVM tests and lint, assembles debug and release APKs, and runs connected Android instrumentation tests on an API 35 x86_64 emulator. It validates and uploads the `flowery-audio-benchmark` and `flowery-sqlite-benchmark` CSV artifacts. These CI checks do not replace physical USB DAC validation.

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

Confirm that Android Studio/SDK Manager installed NDK version `27.2.12479018` and that the Android Gradle Plugin can locate the SDK.

### Release APK is unsigned

This is expected unless a keystore path and all signing credentials are configured. Never commit credentials to resolve this warning.
