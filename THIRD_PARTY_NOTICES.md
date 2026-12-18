# Third-Party Notices

This inventory covers direct production dependencies used by the Flowery Android application and its native Rust runtime. Build plugins, test-only dependencies, and transitive dependencies are not listed individually here. Their upstream copyright and license notices remain applicable and must be retained from their distributions.

The copyright attribution column identifies the upstream notice or project authorship associated with each component. It is not a claim that the named project or person is the sole copyright holder. Where upstream work is contributor-owned, the applicable individual contributor notices remain authoritative.

## Rust native runtime

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Symphonia | 0.6.1 | Audio demuxing and decoding | The Project Symphonia Developers (2019–2026) | MPL-2.0 |
| dsd-pcm | 0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| dsd-file | 0.1.0 | Streaming DSF and DSDIFF reader | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| dsd-dst | 0.1.0 | Lossless DST frame decoding | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| symphonia-opus | 0.1.1 | Pure-Rust Opus decoding | The Project Symphonia Developers; embedded RFC excerpts retain IETF Trust and RFC-author attribution | MPL-2.0 |
| dsd-pcm | 0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| dsd-file | 0.1.0 | Streaming DSF and DSDIFF reader | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| dsd-dst | 0.1.0 | Lossless DST frame decoding | otoya-studio contributors; retain upstream notices | MIT OR Apache-2.0 |
| Lofty | 0.25.5 | Audio metadata and tag reading/writing | Serial and Lofty contributors; retain upstream notices | MIT OR Apache-2.0 |
| jni | 0.21.x | Rust/JVM native interface | Josh Chase and JNI-RS contributors; retain upstream notices | MIT OR Apache-2.0 |
| serde | 1.x | Data serialization | Erick Tryzelaar, David Tolnay, and contributors | MIT OR Apache-2.0 |
| serde_json | 1.x | JSON serialization | David Tolnay and contributors | MIT OR Apache-2.0 |
| yaml_serde | 0.10.x | Serde-compatible YAML parsing for lyrics | YAML Organization; original serde_yaml work by David Tolnay | MIT OR Apache-2.0 |
| base64 | 0.22.x | Embedded artwork encoding | Copyright (c) 2015 Alice Maz | MIT OR Apache-2.0 |
| libc | 0.2.x | Android native system bindings | The Rust Project Developers | MIT OR Apache-2.0 |
| rtrb | 0.3.6 | Bounded SPSC PCM transport | Matthias Geier and rtrb contributors; retain upstream notices | MIT OR Apache-2.0 |
| libusb1-sys | 0.7.x | Rust bindings for USB host transport | Copyright (c) 2015 David Cuddeback; 2019 Ilya Averyanov | MIT |
| libusb | 1.0.30 (shared) | Native USB host transport implementation, packaged as `libusb-1.0.so` | libusb project contributors; retain upstream notices | LGPL-2.1-or-later |
| ureq | 2.12.x | HTTPS client for lyrics lookup | Sean McArthur and ureq contributors; retain upstream notices | MIT OR Apache-2.0 |
| url | 2.x | URL parsing and form encoding | Servo Project Developers and contributors; retain upstream notices | MIT OR Apache-2.0 |

## Android application runtime

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Jetpack Compose UI | Compose BOM 2025.10.00 | Compose UI, Material 3, and extended icons | Android Open Source Project contributors | Apache-2.0 |\n| Compose UI Tooling Preview | Compose BOM 2025.10.00 | Compose preview annotations used by the application | Android Open Source Project contributors | Apache-2.0 |
| Activity Compose | 1.10.1 | Android activity integration | Android Open Source Project contributors | Apache-2.0 |
| DocumentFile | 1.1.0 | Document provider access | Android Open Source Project contributors | Apache-2.0 |
| AndroidX Core KTX | 1.16.0 | Android platform compatibility utilities | Android Open Source Project contributors | Apache-2.0 |

## Inter

Flowery bundles the Inter variable font for application typography. The Android build downloads the unmodified font from the Google Fonts repository at the immutable revision pinned in `app/build.gradle.kts`.

- Font: Inter variable (`Inter[opsz,wght].ttf`), packaged as `res/font/inter.ttf`
- Copyright: Copyright 2020 The Inter Project Authors
- License: SIL Open Font License 1.1 (OFL-1.1)
- License text: [LICENSES/Inter-OFL.txt](LICENSES/Inter-OFL.txt)
- Upstream source: https://github.com/google/fonts/tree/dbfdcd6cf817c18d0ea706577a40d9c490f2d821/ofl/inter

Inter is downloaded at build time and bundled into the Android application; the source file is not checked into the repository.

## Android platform APIs

AAudio is provided by the Android NDK and is an Android platform API. It is not bundled as a third-party application library.

## libusb distribution requirements

Flowery links **libusb 1.0.30** as a **shared** native library (`libusb-1.0.so`) for Android ABIs
`arm64-v8a` and `x86_64`. The Rust crate `libusb1-sys` provides MIT-licensed bindings only; the
LGPL-2.1-or-later obligations apply to the shared libusb binary.

Distribution checklist:

1. Ship `LICENSES/LGPL-2.1.txt` with the application and repository.
2. Keep the Open Source settings entry and this notice aligned with the packaged version.
3. Corresponding source for the packaged libusb build is the upstream release
   [libusb v1.0.30](https://github.com/libusb/libusb/releases/tag/v1.0.30). The Android shared
   objects are produced by `scripts/build_android_libusb_shared.sh` without Flowery-specific
   patches to libusb.
4. Because libusb is a separate `.so`, recipients can replace or relink the LGPL library without
   rebuilding the Apache-2.0 application code paths that call it through JNI/Rust.

Host unit tests use the system `libusb-1.0` development package rather than the Android shared build.
