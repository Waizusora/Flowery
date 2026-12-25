# Android SDK and emulator CI migration

## Status: phases 1, 2, and 3 complete

Phase 1 passed CI run [#51757083784](https://github.com/Waizusora/Flowery/actions/runs/51757083784). Phase 2 passed CI run [#51779196665](https://github.com/Waizusora/Flowery/actions/runs/51779196665) on branch `try`, commit `c160701ea3b568f5b3983f392ddfb4f6d36874c4`, completed successfully on 2026-12-25.

The migration is intentionally incremental. Android CLI now installs the SDK packages used by the workflow, while the existing command-line tools setup and `avdmanager` path remain in place for AVD creation. This avoids changing SDK installation, emulator management, and Gradle configuration in one step.

## What phase 1 changes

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

## Compatibility retained for now

The workflow still uses `android-actions/setup-android@v4` to provision pinned command-line tools revision `15859902`. Phase 2 replaces the legacy AVD creation/start path with Android CLI device management; the setup action remains temporarily for the command-line tools dependency until phase 3.

The setup action logged that the runner initially had command-line tools revision 20.0, then downloaded the requested revision 15859902. This is a version-selection message from the setup action, not a build failure. The workflow does not invoke `sdkmanager` directly for package installation in the migrated steps.

Gradle, Android Gradle Plugin, compile SDK configuration, NDK version, Rust toolchain, and the build/test task graph were not broadly changed as part of this migration.

## Phase 1 validation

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

## Phase 2 changes

Phase 2 moves AVD lifecycle management to the Android CLI while preserving the existing build and instrumentation gates:

- Android CLI creates the `medium_phone` AVD using the Android 36 Google APIs x86_64 system image.
- Android CLI starts the AVD with explicit `--cold --headless` flags.
- The AVD retains `hw.gpu.mode=swiftshader`; GPU configuration was deliberately not changed during the startup isolation test.
- CI waits for `sys.boot_completed=1` and asserts API level 36 and ABI `x86_64`.
- Emulator startup diagnostics are collected and uploaded even when the emulator or instrumentation step fails. The diagnostic bundle includes emulator version, acceleration check, AVD configuration, emulator log, ADB state/logcat, QEMU dependency output, and crash database files when present.

## Phase 2 validation

CI run [#51779196665](https://github.com/Waizusora/Flowery/actions/runs/51779196665) passed on branch `try`, commit `c160701ea3b568f5b3983f392ddfb4f6d36874c4`.

- Android CLI created and started the AVD successfully with cold, headless startup.
- Boot and device-property checks passed: Android API 36, x86_64.
- `connectedDebugAndroidTest` completed successfully on `medium_phone`; Gradle reported 16 tests.
- SQLite benchmark CSV validation passed (header plus three records).
- Audio benchmark CSV validation passed (header plus nine records).
- All four artifacts uploaded successfully: `flowery-emulator-diagnostics`, `flowery-audio-benchmark`, `flowery-sqlite-benchmark`, and `flowery-apks`.
- The build job passed. Release publishing was skipped as expected for a non-tag build.


## Phase 3 changes and validation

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

## Next migration phases

1. **Phase 4 — configuration review:** audit SDK/NDK pinning, Gradle integration, and workflow consistency. Change one compatibility boundary at a time and retain all CI regression gates.

Each phase must pass emulator boot, SQLite instrumentation, both benchmark CSV validations, and all artifact uploads before its documentation is marked complete. CI success is software validation; it does not replace physical USB DAC testing.
