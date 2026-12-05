# Third-Party Notices

This inventory covers direct production dependencies used by the Flowery Android application and its native Rust runtime. Build plugins, test-only dependencies, and transitive dependencies are not listed individually here. Their upstream copyright and license notices remain applicable and must be retained from their distributions.

The copyright attribution column identifies the upstream notice or project authorship associated with each component. It is not a claim that the named project or person is the sole copyright holder. Where upstream work is contributor-owned, the applicable individual contributor notices remain authoritative.

## Rust native runtime

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Symphonia | 0.6.1 | Audio demuxing and decoding | The Project Symphonia Developers (2019–2026) | MPL-2.0 |
| symphonia-opus | 0.1.1 | Pure-Rust Opus decoding | The Project Symphonia Developers; embedded RFC excerpts retain IETF Trust and RFC-author attribution | MPL-2.0 |
| Lofty | 0.25.5 | Audio metadata and tag reading/writing | Serial and Lofty contributors; retain upstream notices | MIT OR Apache-2.0 |
| jni | 0.21.x | Rust/JVM native interface | Josh Chase and JNI-RS contributors; retain upstream notices | MIT OR Apache-2.0 |
| serde | 1.x | Data serialization | Erick Tryzelaar, David Tolnay, and contributors | MIT OR Apache-2.0 |
| serde_json | 1.x | JSON serialization | David Tolnay and contributors | MIT OR Apache-2.0 |
| yaml_serde | 0.10.x | Serde-compatible YAML parsing for lyrics | YAML Organization; original serde_yaml work by David Tolnay | MIT OR Apache-2.0 |
| base64 | 0.22.x | Embedded artwork encoding | Copyright (c) 2015 Alice Maz | MIT OR Apache-2.0 |
| libc | 0.2.x | Android native system bindings | The Rust Project Developers | MIT OR Apache-2.0 |
| rtrb | 0.3.6 | Bounded SPSC PCM transport | Matthias Geier and rtrb contributors; retain upstream notices | MIT OR Apache-2.0 |
| libusb1-sys | 0.7.x | Rust bindings for USB host transport | Copyright (c) 2015 David Cuddeback; 2019 Ilya Averyanov | MIT |
| libusb (vendored) | Bundled by libusb1-sys | Native USB host transport implementation | libusb project contributors; retain all notices in the vendored source | LGPL-2.1-or-later |
| ureq | 2.12.x | HTTPS client for lyrics lookup | Sean McArthur and ureq contributors; retain upstream notices | MIT OR Apache-2.0 |
| url | 2.x | URL parsing and form encoding | Servo Project Developers and contributors; retain upstream notices | MIT OR Apache-2.0 |

## Android application runtime

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Jetpack Compose UI | Compose BOM 2025.10.00 | Compose UI, Material 3, and extended icons | Android Open Source Project contributors | Apache-2.0 |\n| Compose UI Tooling Preview | Compose BOM 2025.10.00 | Compose preview annotations used by the application | Android Open Source Project contributors | Apache-2.0 |
| Activity Compose | 1.10.1 | Android activity integration | Android Open Source Project contributors | Apache-2.0 |
| DocumentFile | 1.1.0 | Document provider access | Android Open Source Project contributors | Apache-2.0 |
| AndroidX Core KTX | 1.16.0 | Android platform compatibility utilities | Android Open Source Project contributors | Apache-2.0 |
| AndroidX Media | 1.8.0 | Media session and media integration | Android Open Source Project contributors | Apache-2.0 |

## Noto Sans

Flowery bundles the Noto Sans variable font for application typography. The Android build downloads the unmodified font from the Google Fonts repository at the immutable revision pinned in `app/build.gradle.kts`.

- Font: Noto Sans variable (width and weight axes), `NotoSans[wdth,wght].ttf`
- Copyright: Copyright 2022 The Noto Project Authors
- License: SIL Open Font License 1.1 (OFL-1.1)
- License text: [LICENSES/NotoSans-OFL.txt](LICENSES/NotoSans-OFL.txt)
- Upstream source: https://github.com/google/fonts/tree/86aced91de05cd4f96a06838124cca45be337b2b/ofl/notosans

The bundled font covers its supported Latin, Greek, and Cyrillic glyphs. Other scripts use Android's platform font fallback.

## Android platform APIs

AAudio is provided by the Android NDK and is an Android platform API. It is not bundled as a third-party application library.

## libusb distribution requirements

Flowery builds the libusb C library through the vendored `libusb1-sys` dependency for Android targets. The Rust bindings are MIT-licensed; the linked libusb library is LGPL-2.1-or-later. APK distribution must include the applicable LGPL license text and corresponding source and satisfy the LGPL requirements for the application's static native linkage, including applicable relinking provisions. Verify the final packaging and source-availability process before publishing APKs.
