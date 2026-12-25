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

- [Architecture](docs/ARCHITECTURE.md)
- [Library, metadata, artwork, and lyrics](docs/LIBRARY_AND_METADATA.md)
- [USB Direct implementation and diagnostics](docs/USB_BIT_PERFECT_PATH_AUDIT.md)
- [USB audio implementation and limitations](docs/USB_BIT_PERFECT_PATH_AUDIT.md)
- [Physical device testing](docs/PHYSICAL_DEVICE_TESTING.md)
- [DSD physical qualification and testing](docs/DSD_PHYSICAL_TEST_PLAN.md)
- [Build instructions](docs/BUILDING.md)
- [Android SDK and emulator CI migration](docs/CI_ANDROID_SDK_MIGRATION.md)
- [UI theme](docs/UI_THEME.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

## Project

- Application ID: `com.waizusora.flowery`
- License: [Apache-2.0](LICENSE)
- USB host library: [libusb 1.0.30](https://github.com/libusb/libusb/releases/tag/v1.0.30) ([LGPL-2.1](LICENSES/LGPL-2.1.txt)), linked as a shared object — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)
