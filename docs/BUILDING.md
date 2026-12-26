# Building Flowery

## Requirements

Use the pinned toolchain below for reproducible local builds:

| Tool | Version |
|---|---|
| JDK | 17 |
| Gradle | 9.9.4 |
| Android Gradle Plugin | 9.5.2 |
| Kotlin Compose Compiler Plugin | 2.5.0 |
| Android compile SDK | 37.2 (API 37, minor API 2) |
| Android Build Tools | 36.0.0 |
| Android NDK | 30.0.16248370 |
| Rust | stable, rustc 1.95 or newer |
| cargo-ndk | current locked installation |

Install Rust targets for the supported 64-bit ABIs:

```bash
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk --locked
```

Flowery supports `arm64-v8a` and `x86_64`. The 32-bit `armeabi-v7a` ABI is not built.

The Android Gradle configuration uses `minSdk 26`, `targetSdk 36`, and Java/Kotlin target 17. Android Gradle Plugin 9 provides built-in Kotlin support.

## Android SDK installation

The CI workflow uses the official Android CLI installer and package manager. It does not use the legacy `android-actions/setup-android` action or call `sdkmanager` directly.

On Linux, install the CLI and required SDK packages:

```bash
curl -fsSL https://dl.google.com/android/cli/latest/linux_x86_64/install.sh | bash
export PATH="$HOME/.local/bin:$HOME/bin:$PATH"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
mkdir -p "$ANDROID_HOME"

android --sdk="$ANDROID_HOME" sdk install \
  platform-tools \
  platforms/android-37.2 \
  platforms/android-36 \
  build-tools/36.0.0 \
  ndk/30.0.16248370
```

Set `ANDROID_HOME` and `ANDROID_SDK_ROOT` to the SDK location used by your machine. Confirm `android`, `adb`, and the pinned NDK compiler are available before building.

## Build native Android libraries

Install the host libusb development package and standard C build tools first. On Ubuntu:

```bash
sudo apt-get update
sudo apt-get install -y libusb-1.0-0-dev pkg-config build-essential curl tar file
```

Run native host tests, build the pinned shared libusb library, and cross-compile both Android ABIs:

```bash
cd native
cargo test --locked
cd ..

bash scripts/build_android_libusb_shared.sh

cd native
for abi in arm64-v8a x86_64; do
  export PKG_CONFIG_PATH="$PWD/prebuilt/libusb/$abi/lib/pkgconfig"
  cargo ndk --platform 26 -t "$abi" -o ../app/src/main/jniLibs build --locked --release
done
cd ..
```

The libusb build script validates the pinned NDK package metadata before invoking the NDK toolchain. Do not substitute an arbitrary installed NDK version.

`native/Cargo.lock` is committed and is the dependency-resolution source of truth for native builds. Keep `--locked` on CI and reproducible local commands; update the lockfile deliberately when changing dependencies rather than regenerating it during every build.

### Audit native dependencies and features

Inspect the resolved graph without changing the lockfile:

```bash
cd native
cargo tree --locked --all-targets
cargo tree --locked --duplicates
cargo tree --locked --target aarch64-linux-android -e features
cargo tree --locked --target x86_64-linux-android -e features
cd ..
```

Multiple versions of a transitive crate are not automatically a conflict. Review the dependency paths and feature sets; retain them when upstream compatibility requires distinct major versions. CI runs this audit for the host graph and both supported Android targets.

## Build and test Android

```bash
gradle --no-daemon --warning-mode all \
  testDebugUnitTest \
  compileDebugAndroidTestKotlin \
  assembleDebug \
  assembleRelease \
  lintDebug
```

Typical APK output directories:

- Debug: `app/build/outputs/apk/debug/`
- Release: `app/build/outputs/apk/release/`

A release APK is unsigned unless signing is configured.

## Release signing

The Gradle build reads these environment variables:

- `FLOWERY_KEYSTORE_PATH`: JKS or PKCS12 keystore path.
- `KEYSTORE_PASSWORD`: keystore password.
- `KEY_ALIAS`: signing key alias.
- `KEY_PASSWORD`: signing key password.

Never commit signing material. Store keystores and credentials in a secure secret manager.

CI uses `KEYSTORE_BASE64` to provide the keystore and the same password/alias variables. Without the secrets, CI still assembles the release variant but leaves it unsigned.

## Troubleshooting

### Rust Android target is missing

```bash
rustup target add aarch64-linux-android x86_64-linux-android
```

### cargo-ndk is unavailable

```bash
cargo install cargo-ndk --locked
```

### Gradle cannot find the Android SDK or NDK

Confirm that `ANDROID_HOME` and `ANDROID_SDK_ROOT` point to the same SDK installation and that `ndk/30.0.16248370/package.xml` exists.

### Release APK is unsigned

This is expected when signing credentials are not configured. Do not add credentials to source control to remove the warning.

## Related documentation

- [Architecture](ARCHITECTURE.md) explains the application and native audio implementation.
- [Physical testing](PHYSICAL_TEST.md) contains device test procedures and ADB capture commands.
- [Validation](VALIDATION.md) describes automated tests, CI gates, emulator configuration, and quality requirements.
