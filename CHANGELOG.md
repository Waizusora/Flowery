# Changelog

All notable changes to Flowery will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/2.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).


## [Unreleased]

### Added

- Added regression tests for metadata read/write consistency across supported audio formats.
- Added Base64 input validation tests covering empty, valid, malformed, oversized, and boundary-length payloads.
- Added bounded PCM streaming tests covering frame alignment, backpressure, cancellation, and end-of-stream behavior.
- Added USB lifecycle regression tests covering transfer cancellation, callback completion, worker shutdown, disconnect handling, and unsafe-session retention.
- Added worker join tests covering successful completion, thread panic, and timeout scenarios.

### Changed

- Strengthened JNI input validation and native payload size limits.
- Consolidated Kotlin Base64 decoding and validation logic.
- Improved metadata read-back verification after write operations.
- Improved bounded PCM buffering and streaming lifecycle management.
- Clarified USB session ownership and resource-retention requirements during shutdown and recovery.
- Updated validation and architecture documentation to reflect the audited implementation.

### Fixed

- Fixed APEv2 embedded artwork handling.
- Fixed descriptor staging offset restoration.
- Fixed PCM streaming behavior at exact end-of-stream callback boundaries.
- Fixed unbounded worker-thread joining during USB worker startup failures.
- Improved failure handling to prevent premature release of USB resources while worker threads or transfer callbacks may still reference them.

### Test

- Verified Rust native unit tests and Clippy checks.
- Verified JNI integration and Kotlin JVM regression tests.
- Verified Android native builds, Debug and Release APK builds, and lint checks.
- Verified USB streaming and lifecycle regression coverage.
- Verified CI workflows for the completed changes.

  
# 2016-12-27
This changelog was reconstructed retrospectively from the repository history.
### Added

- Added local music library browsing and folder management through Android Storage Access Framework (SAF).
- Added playback queue controls, shuffle, repeat, seeking, and Android MediaSession integration.
- Added audio-file information and metadata inspection.
- Added audio-tag editing, metadata persistence, and embedded album-artwork handling.
- Added album-artwork lookup integrations using MusicBrainz and Cover Art Archive.
- Added embedded and external sidecar lyrics support, including timed and plain-text lyric formats.
- Added lyric lookup and download integration through LRCLIB.
- Added USB Direct playback for compatible USB DACs.
- Added USB Audio Class descriptor discovery and parsing for UAC1, UAC2, and UAC3 devices.
- Added descriptor-based USB DAC output compatibility planning.
- Added USB DAC hardware-volume discovery, controls, and write/readback verification.
- Added DSD decoding and DSD-to-PCM playback support, with separate DoP and Native DSD capability handling.
- Added ReplayGain Track and Album support.
- Added a 31-band equalizer and audio-processing settings.
- Added light and dark application themes and updated playback, library, lyrics, settings, and navigation interfaces.
- Added automated tests for playback, metadata, lyrics, PCM conversion, USB audio, and lifecycle behavior.

### Changed

- Moved core audio decoding, PCM processing, and playback scheduling into the Rust native engine while retaining Android framework integration in Kotlin.
- Separated Android-managed audio output from the direct USB DAC playback path.
- Improved AAudio buffering, output lifecycle management, and gapless track transitions.
- Introduced bounded PCM buffering and asynchronous USB isochronous transfer handling.
- Improved USB DAC format selection using advertised sample rates, channel counts, and PCM bit-depth capabilities.
- Added adaptive PCM conversion when the source format does not match the selected DAC format, including resampling and dithering when required.
- Improved USB clock negotiation, feedback processing, and transfer scheduling for supported device configurations.
- Improved playback diagnostics and audio-format reporting.
- Improved lyric parsing, indexing, caching, and synchronization with playback.
- Improved artwork loading, caching, and display when tracks change.
- Improved library scanning, metadata handling, and playback navigation.
- Consolidated project documentation and third-party license attribution.

### Fixed

- Fixed playback-session and decoder lifecycle issues during track changes and playback transitions.
- Fixed gapless handoff and PCM buffer reuse behavior.
- Fixed USB DAC volume initialization and safety verification before decoded PCM playback.
- Fixed USB transfer-state diagnostics and race-safe inspection of in-flight transfers.
- Fixed USB PCM packet scheduling, feedback tracking, and queue back-pressure handling.
- Fixed USB clock-control handling and output-rate negotiation in supported configurations.
- Fixed metadata and embedded artwork read/write verification issues.
- Fixed lyric loading and active-line synchronization during track changes and seeking.
- Fixed library indexing and playback-state synchronization issues.
- Fixed various UI, navigation, and Android build integration issues.
