# Flowery

Flowery is an Android music player for local audio libraries. It combines a focused playback interface with audio metadata editing, synchronized lyrics, and flexible audio output.

## Features

- Browse and play music from folders selected through Android's Storage Access Framework.
- Playback queue, previous/next, seek, shuffle, repeat, and Android media controls.
- Automatic detection of the active audio output, including the built-in speaker, wired audio, Bluetooth, and compatible USB DACs.
- ReplayGain playback adjustment with track and album modes, preamp, and clipping prevention.
- View audio file information such as codec, sample rate, bit depth, bitrate, and channel count when available.
- Edit supported audio tags and add, replace, or remove embedded album artwork.
- Search for album artwork using MusicBrainz and Cover Art Archive.
- Read embedded lyrics and matching sidecar LRC files; search and download plain, synchronized, and word-synchronized lyrics.
- Light and dark appearance themes with the bundled Noto Sans typeface.

USB DAC support depends on the Android device, DAC, and output mode. The experimental USB Direct path is not yet considered production-ready; compatibility and playback behavior must be validated with physical hardware.

## Requirements

- Android 8.0 (API 26) or newer.
- 64-bit ARM (arm64-v8a) or 64-bit x86 (x86_64) device.
- A local music folder that can be granted to Flowery through Android's folder picker.

## Build

Development requirements and build instructions are maintained in [docs/BUILDING.md](docs/BUILDING.md).

## Documentation

- [Architecture and application design](docs/ARCHITECTURE.md)
- [Library, metadata, album artwork, and lyrics](docs/LIBRARY_AND_METADATA.md)
- [Audio output and playback diagnostics](docs/PLAYBACK_DIAGNOSTICS.md)
- [USB audio implementation and limitations](docs/USB_BIT_PERFECT_PATH_AUDIT.md)
- [Physical device testing](docs/PHYSICAL_DEVICE_TESTING.md)
- [Build instructions](docs/BUILDING.md)
- [UI theme](docs/UI_THEME.md)
- [Third-party notices and licenses](THIRD_PARTY_NOTICES.md)

## Application

- **Application ID:** `com.waizusora.flowery`
- **License:** see [LICENSE](LICENSE).
