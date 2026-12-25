# Android SDK and emulator CI migration

## Status: phase 1 complete

CI run [#51757083784](https://github.com/Waizusora/Flowery/actions/runs/51757083784) on branch `try`, commit `fadd0950fca2fd7966951f60ed50cbfc6865c4c8`, completed successfully on 2026-12-25.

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

The workflow still uses `android-actions/setup-android@v4` to provision pinned command-line tools revision `15859902`, and uses that installation's `avdmanager` to create the emulator profile. The Android CLI package-install path and the existing AVD creation path therefore coexist in this phase.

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

## Next migration phases

Do not remove the retained tools or change the full Android build configuration as part of phase 1.

1. **Phase 2 — AVD tooling:** evaluate replacing the remaining `avdmanager` dependency with a supported Android CLI workflow. Keep the current emulator boot and instrumentation gates unchanged while testing the replacement.
2. **Phase 3 — command-line tools cleanup:** once AVD creation has equivalent coverage, remove the legacy setup action only if all required SDK tools are supplied and validated by the Android CLI installation.
3. **Phase 4 — configuration review:** separately review SDK/NDK pinning and Gradle integration. Change one compatibility boundary at a time and retain the full CI regression gates.

Each phase must pass emulator boot, SQLite instrumentation, both benchmark CSV validations, and all artifact uploads before its documentation is marked complete. CI success is software validation; it does not replace physical USB DAC testing.
