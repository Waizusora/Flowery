# Rust Clippy CI policy

The Android-target Clippy step runs for both `aarch64-linux-android` and
`x86_64-linux-android` with the following deny-level lint groups:

- `clippy::correctness`
- `clippy::suspicious`
- `clippy::perf`

These groups make likely correctness defects, suspicious constructs, and
performance regressions fail CI. Other Clippy diagnostics remain visible in the
job log as warnings while the repository is migrated incrementally.

## Why CI does not use `-D warnings` yet

A blanket `-D warnings` was enabled on 2026-12-13 and exposed a large pre-existing
lint backlog across audio conversion, USB transport, AAudio, and tests, as well
as Rust `dead_code` diagnostics for deliberately staged DSD/UAC2 components
that are not yet connected to the live playback path. That made the build stop
before Android native compilation, APK assembly, JVM tests, and emulator tests.

Treating every warning as a build error before classifying and resolving that
backlog would block the full regression suite without improving its coverage.
The narrower deny-level groups retain high-value CI enforcement while keeping
all remaining diagnostics visible for incremental cleanup.

## Migration requirements

1. Fix correctness, suspicious, and performance diagnostics rather than
   suppressing them globally.
2. Keep staged UAC2 Native DSD code fail-closed until the live session path and
   validated device profile are complete; do not make unused code appear live
   merely to silence `dead_code`.
3. Resolve style and complexity warnings in focused changes with regression
   tests for affected audio and USB behavior.
4. Reconsider `-D warnings` only after the remaining warnings have been
   classified and the full Android CI pipeline can run.
