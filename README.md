# Flowery

Flowery is an Android music player for local audio libraries. It provides music browsing and playback, audio tag and album-art editing, synchronized lyrics, and configurable audio output.

## Features

- Browse music from folders selected with Android's Storage Access Framework.
- Playback queue, seeking, shuffle, repeat, and Android media controls.
- Detect Android audio outputs and compatible USB DACs.
- ReplayGain for Android-managed playback.
- Inspect audio format, sample rate, bit depth, bitrate, and channel information.
- Edit supported audio tags and embedded album artwork.
- Find album artwork through MusicBrainz and Cover Art Archive.
- Read embedded lyrics and same-folder lyric files, including LRC, SRT, VTT, ASS, SSA, TTML, SAMI, and plain text.
- Search and save lyrics from LRCLIB.
- Light and dark themes with the Noto Sans typeface.

USB Direct is an experimental output mode. Compatibility depends on the Android device and USB DAC; successful software tests do not replace testing with physical hardware.

## Requirements

- Android 8.0 (API 26) or newer.
- 64-bit ARM (`arm64-v8a`) or 64-bit x86 (`x86_64`).
- Access to a local music folder granted through Android's folder picker.

## Documentation

The project documentation is consolidated into four maintained entry points:

- [Architecture and implementation contracts](docs/ARCHITECTURE.md) — playback pipeline, Android output, USB Audio Class, DAC compatibility, DSD, lyrics/library, gapless, ReplayGain, and UI.
- [Build, toolchain, and CI](docs/BUILDING.md) — local build setup, pinned SDK/NDK/Gradle versions, CI workflow, and validation history.
- [Physical device testing](docs/PHYSICAL_DEVICE_TESTING.md) — speaker, wired audio, AAudio, lyrics, USB Direct/UAC1/UAC2, USB DAC, DSD, test procedures, and ADB capture commands.
- [README](README.md) — product overview and project entry point.

Release and legal references remain separate: [Changelog](CHANGELOG.md), [Versioning](VERSIONING.md), [Releasing](RELEASING.md), and [Third-party notices](THIRD_PARTY_NOTICES.md).

## Project

- Application ID: `com.waizusora.flowery`
- License: [Apache-2.0](LICENSE)
- USB host library: [libusb 1.0.30](https://github.com/libusb/libusb/releases/tag/v1.0.30) ([LGPL-2.1](LICENSES/LGPL-2.1.txt)), linked as a shared object — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
