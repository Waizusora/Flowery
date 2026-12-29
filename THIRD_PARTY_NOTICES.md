# Third-Party Notices

This inventory covers direct production dependencies declared by Flowery's Android application and native Rust runtime, plus separately bundled runtime assets. Build plugins, test-only dependencies, and transitive dependencies are not enumerated individually; their upstream copyright and license notices remain applicable and must be retained from their distributions.

The copyright attribution column identifies upstream projects or notices associated with each component. It does not imply that the named project or person is the sole copyright holder. Where upstream work is contributor-owned, the applicable individual contributor notices remain authoritative.

## Rust native runtime

Each component has a component-specific attribution file under `app/src/main/assets/licenses/`. The complete applicable license texts are bundled alongside these files. Dependencies declared `MIT OR Apache-2.0` include both complete MIT and Apache-2.0 texts; the Open Source settings screen displays both. This preserves the dual-license grant rather than choosing only one.

Versions below follow the declarations in `native/Cargo.toml`; broad semver declarations are shown as declared rather than represented as an exact lockfile resolution.

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Symphonia | 0.6.1 | Audio demuxing and decoding | The Project Symphonia Developers | [MPL-2.0](app/src/main/assets/licenses/license-symphonia.txt) |
| WavPack libwavpack | 5.9.0 (vendored upstream source) | Native .wv lossless audio decoding through direct C FFI | Copyright (c) 1998–2025 David Bryant and contributors | [BSD-3-Clause](app/src/main/assets/licenses/license-wavpack.txt) |
| symphonia-opus | 0.1.1 | Pure-Rust Opus decoding | The Project Symphonia Developers; embedded RFC excerpts retain IETF Trust and RFC-author attribution | [MPL-2.0](app/src/main/assets/licenses/license-symphonia-opus.txt) |
| dsd-pcm | =0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | otoya-studio contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-dsd-pcm.txt) |
| dsd-file | =0.1.0 | Streaming DSF and DSDIFF reader | otoya-studio contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-dsd-file.txt) |
| dsd-dst | =0.1.0 | Lossless DST frame decoding | otoya-studio contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-dsd-dst.txt) |
| Lofty | 0.26.0 | Audio metadata and tag reading/writing | Serial and Lofty contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-lofty.txt) |
| jni | 0.22.5 | Rust/JVM native interface | Josh Chase and JNI-RS contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-jni.txt) |
| serde | 1.x | Data serialization | Erick Tryzelaar, David Tolnay, and contributors | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-serde.txt) |
| serde_json | 1.x | JSON serialization | David Tolnay and contributors | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-serde-json.txt) |
| yaml_serde | 0.10 | Serde-compatible YAML parsing for lyrics | YAML Organization; original serde_yaml work by David Tolnay | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-yaml-serde.txt) |
| base64 | 0.23.1 | Embedded artwork encoding | Copyright (c) 2015 Alice Maz | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-base64.txt) |
| libc | 0.2.x | Android native system bindings | The Rust Project Developers | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-libc.txt) |
| rtrb | 0.4.1 | Bounded single-producer/single-consumer PCM transport | Matthias Geier and rtrb contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-rtrb.txt) |
| libusb1-sys | 0.7.x | Rust bindings for USB host transport | Copyright (c) 2015 David Cuddeback; 2019 Ilya Averyanov | [MIT](app/src/main/assets/licenses/license-libusb1-sys.txt) |
| ureq | 3.6.0 | HTTPS client for lyrics lookup | Sean McArthur and ureq contributors; retain upstream notices | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-ureq.txt) |
| url | 2.x | URL parsing and form encoding | Servo Project Developers and contributors | [MIT OR Apache-2.0](app/src/main/assets/licenses/license-url.txt) |

## Android application runtime

Versions below follow `app/build.gradle.kts`. Compose artifacts without an individual version are managed by the declared Compose BOM.

| Dependency | Version declaration | Application use | Copyright attribution | License |
| --- | --- | --- | --- | --- |
| Jetpack Compose UI, Material 3, Material Icons Extended | Compose BOM 2026.12.00 | Compose UI and Material components | Android Open Source Project contributors | Apache-2.0 |
| Compose UI Tooling Preview | Compose BOM 2026.12.00 | Compose preview annotations | Android Open Source Project contributors | Apache-2.0 |
| Activity Compose | 1.13.1 | Android activity integration | Android Open Source Project contributors | Apache-2.0 |
| AndroidX Core | 1.20.0 | Android platform compatibility utilities | Android Open Source Project contributors | Apache-2.0 |
| AndroidX Core KTX | 1.20.0 | Kotlin AndroidX compatibility utilities | Android Open Source Project contributors | Apache-2.0 |
| DocumentFile | 1.1.0 | Document provider access | Android Open Source Project contributors | Apache-2.0 |

## Inter font

Flowery bundles the Inter variable font for application typography. The Android build downloads the unmodified font from the Google Fonts repository at the immutable revision pinned in `app/build.gradle.kts`.

- Font: Inter variable (`Inter[opsz,wght].ttf`), packaged as `res/font/inter.ttf`
- Copyright: Copyright 2020 The Inter Project Authors
- License: SIL Open Font License 1.1 (OFL-1.1)
- License text: [LICENSES/Inter-OFL.txt](LICENSES/Inter-OFL.txt)
- Upstream source: https://github.com/google/fonts/tree/dbfdcd6cf817c18d0ea706577a40d9c490f2d821/ofl/inter

Inter is downloaded at build time and bundled into the Android application; the source font file is not checked into the repository.

## Android platform APIs

AAudio is provided by the Android NDK and is an Android platform API. It is not bundled as a third-party application library.

## libusb distribution requirements

Flowery links **libusb 1.0.30** as a **shared** native library (`libusb-1.0.so`) for Android ABIs `arm64-v8a` and `x86_64`. The Rust crate `libusb1-sys` provides MIT-licensed bindings only; the LGPL-2.1-or-later obligations apply to the shared libusb binary.

Distribution checklist:

1. Ship `LICENSES/LGPL-2.1.txt` with the application and repository.
2. Keep the Open Source settings entry and this notice aligned with the packaged version.
3. Corresponding source for the packaged libusb build is the upstream release [libusb v1.0.30](https://github.com/libusb/libusb/releases/tag/v1.0.30). The Android shared objects are produced by `scripts/build_android_libusb_shared.sh` without Flowery-specific patches to libusb.
4. Because libusb is a separate `.so`, recipients can replace or relink the LGPL library without rebuilding the Apache-2.0 application code paths that call it through JNI/Rust.

Host unit tests use the system `libusb-1.0` development package rather than the Android shared build.


## Bundled component license texts

Component files contain the component/version/purpose and upstream copyright attribution. License texts are stored separately to avoid duplicating identical legal text; the app combines the appropriate files when License is selected.

| Component | Attribution file |
| --- | --- |
| Symphonia | [license-symphonia.txt](app/src/main/assets/licenses/license-symphonia.txt) |
| WavPack libwavpack | [license-wavpack.txt](app/src/main/assets/licenses/license-wavpack.txt) |
| Symphonia Opus | [license-symphonia-opus.txt](app/src/main/assets/licenses/license-symphonia-opus.txt) |
| dsd-pcm | [license-dsd-pcm.txt](app/src/main/assets/licenses/license-dsd-pcm.txt) |
| dsd-file | [license-dsd-file.txt](app/src/main/assets/licenses/license-dsd-file.txt) |
| dsd-dst | [license-dsd-dst.txt](app/src/main/assets/licenses/license-dsd-dst.txt) |
| Lofty | [license-lofty.txt](app/src/main/assets/licenses/license-lofty.txt) |
| jni | [license-jni.txt](app/src/main/assets/licenses/license-jni.txt) |
| serde | [license-serde.txt](app/src/main/assets/licenses/license-serde.txt) |
| serde_json | [license-serde-json.txt](app/src/main/assets/licenses/license-serde-json.txt) |
| yaml_serde | [license-yaml-serde.txt](app/src/main/assets/licenses/license-yaml-serde.txt) |
| base64 | [license-base64.txt](app/src/main/assets/licenses/license-base64.txt) |
| libc | [license-libc.txt](app/src/main/assets/licenses/license-libc.txt) |
| rtrb | [license-rtrb.txt](app/src/main/assets/licenses/license-rtrb.txt) |
| libusb1-sys | [license-libusb1-sys.txt](app/src/main/assets/licenses/license-libusb1-sys.txt) |
| ureq | [license-ureq.txt](app/src/main/assets/licenses/license-ureq.txt) |
| url | [license-url.txt](app/src/main/assets/licenses/license-url.txt) |
| libusb | [license-libusb.txt](app/src/main/assets/licenses/license-libusb.txt) |
| Jetpack Compose | [license-jetpack-compose.txt](app/src/main/assets/licenses/license-jetpack-compose.txt) |
| Compose UI Tooling Preview | [license-compose-ui-tooling-preview.txt](app/src/main/assets/licenses/license-compose-ui-tooling-preview.txt) |
| Activity Compose | [license-activity-compose.txt](app/src/main/assets/licenses/license-activity-compose.txt) |
| AndroidX Core | [license-androidx-core.txt](app/src/main/assets/licenses/license-androidx-core.txt) |
| AndroidX Core KTX | [license-androidx-core-ktx.txt](app/src/main/assets/licenses/license-androidx-core-ktx.txt) |
| DocumentFile | [license-documentfile.txt](app/src/main/assets/licenses/license-documentfile.txt) |
| Inter | [license-inter.txt](app/src/main/assets/licenses/license-inter.txt) |

The Source link for libusb opens the upstream [libusb v1.0.30 release](https://github.com/libusb/libusb/releases/tag/v1.0.30).


## Shared complete license texts

| SPDX identifier | Full license text |
| --- | --- |
| MPL-2.0 | [license-MPL-2.0.txt](app/src/main/assets/licenses/license-MPL-2.0.txt) |
| MIT | [license-MIT.txt](app/src/main/assets/licenses/license-MIT.txt) |
| Apache-2.0 | [license-Apache-2.0.txt](app/src/main/assets/licenses/license-Apache-2.0.txt) |
| LGPL-2.1-or-later | [license-LGPL-2.1.txt](app/src/main/assets/licenses/license-LGPL-2.1.txt) |
| OFL-1.1 | [license-OFL-1.1.txt](app/src/main/assets/licenses/license-OFL-1.1.txt) |
