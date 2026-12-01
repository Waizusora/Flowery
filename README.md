# Flowery

Flowery is an music player for local audio libraries. It uses Kotlin and Jetpack Compose for the application interface and a Rust audio engine for source-format decoding, playback scheduling, and Android AAudio output.

> **Development status:** Flowery is under development. CI validates software builds and automated tests; it does not replace playback testing on physical Android devices.

## Highlights

- Local music libraries through Android's Storage Access Framework (SAF).
- Automatic output-route detection from currently connected Android audio devices, with USB DAC priority.
- USB Audio Class discovery through Android USB Host, including VID/PID, Audio Control/Streaming interfaces, and isochronous endpoint direction.
- Native full/high-speed USB isochronous PCM packet scheduling primitives.
- Experimental Android libusb file-descriptor bridge for claiming a descriptor-selected AudioStreaming interface.
- Native USB PCM chunk packing, asynchronous libusb isochronous OUT transfer submission, transfer completion/cancellation handling, and UAC explicit-feedback packet decoding; physical DAC playback validation remains device-dependent.
- AAudio output using signed integer PCM, selected from the decoded source bit depth and Android API capabilities, with the Balanced (`AAUDIO_PERFORMANCE_MODE_NONE`) performance mode.
- Native Rust streaming decode, source-format preservation, bounded `rtrb` SPSC PCM transport for AAudio and USB Direct, and playback-session scheduling.
- Metadata reading/editing, timestamped sidecar LRC lyrics, and LRCLIB search/download for plain, synchronized, and word-synchronized lyrics.
- Persistent last-selected track metadata restoration across application restarts.
- Queue, seek, shuffle, repeat, and Android media-session controls. Media metadata is published when track details or duration change; periodic playback updates are limited to session position/state to avoid unnecessary SystemUI refreshes.

## Technology

| Component | Technology |
| --- | --- |
| Android app | Kotlin, Android SDK 35, minSdk 26 |
| UI | Jetpack Compose, Material 3 |
| Audio decoding | Symphonia (Rust) |
| Sample-rate handling | Preserve the decoded source sample rate; Android manages downstream conversion |
| Android audio output | AAudio NDK API |
| Native integration | Rust JNI via the Android NDK |
| Audio tags | Lofty |
| Folder access | Android Storage Access Framework |
| UI typeface | Noto Sans (SIL Open Font License 1.1) |

**Application ID:** `com.waizusora.flowery`

## Audio pipeline

`SAF document → Symphonia decode → source-rate PCM conversion → bounded `rtrb` SPSC PCM ring → AAudio → Android audio routing`

Flowery reads each file's sample rate and bit depth from its decoded stream metadata, then configures its AAudio stream at the source sample rate. Android may resample or otherwise convert the stream downstream according to the active device and system audio policy. The AAudio output boundary uses signed integer PCM

## PCM transport

The AAudio and direct USB routes use independent bounded `rtrb` single-producer/single-consumer (SPSC) PCM rings. Each route has one decoder-side producer and one backend-side consumer; a single SPSC ring is never shared by two consumers. The AAudio callback consumes its ring without taking the engine mutex. The USB decoder producer and USB transfer worker use separate SPSC endpoints without a PCM queue mutex, while the existing libusb isochronous transfer ring, packet scheduler, explicit-feedback handling, and cancellation lifecycle remain independent. Queue capacity and all writes are measured in complete interleaved PCM frames; end-of-stream and producer errors are communicated separately from PCM bytes.

AAudio requests only `AAUDIO_PERFORMANCE_MODE_NONE` (Balanced). The actual performance mode is exposed through the existing output diagnostics and remains subject to Android's stream negotiation. Exclusive/Shared sharing mode is a separate setting from performance mode.

## USB audio discovery and exclusive output

Flowery enumerates connected USB Audio Class devices independently from Android's USB audio output routes. When Android exposes a USB DAC as an output device, Flowery selects that route ahead of AUX, Bluetooth, and the built-in speaker, then requests the exact Android output device through AAudio in EXCLUSIVE sharing mode. USB playback is fail-closed: if AAudio cannot open that USB device in EXCLUSIVE mode, Flowery reports an error and does not retry in SHARED mode.

This is Android-managed USB audio output through AAudio, not a raw USB Audio Class host driver. It does not claim the USB interface, submit isochronous URBs directly, or bypass Android audio policy. AAudio's EXCLUSIVE sharing mode and integer PCM configuration are necessary route conditions, not proof that the entire device-to-DAC path is bit-perfect; Android vendor DSP, firmware, clocking, and DAC behavior still require physical-device validation.

The USB inventory reports VID/PID, interface subclass/protocol, and endpoint transfer direction. Android output capabilities are reported separately because the public AudioDeviceInfo API does not expose USB VID/PID for a reliable cross-API device match. An isochronous OUT endpoint is only a candidate indicator; it does not prove that an application can claim the interface or stream USB audio directly. Android's public USB Host API does not provide isochronous transfer support.

### USB DAC hardware volume

Settings → Volume can drive a descriptor-advertised UAC Feature Unit volume control on a permitted USB DAC. Detection is automatic when USB Host permission has been granted: the control is available during USB Direct playback and, independently, via short-lived Audio Control transfers when the DAC is connected but USB Direct is not active. Physical volume keys on the DAC, when present, typically share the same Feature Unit; the app reads the current level with `GET_CUR` and verifies every `SET_CUR`. Devices that do not advertise a host-writable Feature Unit remain read-only or unavailable. See `docs/USB_BIT_PERFECT_PATH_AUDIT.md` for control semantics and limitations.

## Lyrics

Flowery reads same-directory sidecar `.lrc` files whose base filename matches the audio file. LRC timestamps drive the active-line highlight and scrolling position. The parser also accepts enhanced LRC word timestamp markers. Users can search LRCLIB and download plain-text, synchronized LRC, or word-synchronized YAML lyrics. Downloaded lyrics are stored in app-private storage and associated with the selected audio URI; malformed or empty downloads are rejected without terminating the application. The lyrics view uses the downloaded lyric list when available and otherwise falls back to sidecar lyrics.

The last selected track is persisted in app preferences. On application startup, Flowery restores the track selection and reloads its embedded metadata and sidecar lyrics when the document remains accessible. The player title falls back to the indexed track title when embedded title metadata is unavailable, and the artist falls back to `Unknown artist`.

The lyrics panel uses the Soft Rose theme's `primaryContainer` color in light and dark themes.

## Build requirements

- JDK 17
- Android SDK Platform 35 and Build Tools 35.0.0
- Android NDK 27.2.12479018
- Rust toolchain compatible with the pinned dependencies
- Rust Android targets:
  - `aarch64-linux-android` (Android ABI `arm64-v8a`)
  - `x86_64-linux-android` (Android ABI `x86_64`)
- `cargo-ndk`

The 32-bit ARM ABI (`armeabi-v7a`) is not supported. Flowery packages native libraries only for 64-bit ARM and 64-bit x86 Android devices.

See [BUILDING.md](docs/BUILDING.md) for setup and build instructions.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Library, metadata, and lyrics](docs/LIBRARY_AND_METADATA.md)
- [Build instructions](docs/BUILDING.md)
- [UI theme](docs/UI_THEME.md)
- [Playback diagnostics](docs/PLAYBACK_DIAGNOSTICS.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

## Testing and limitations

GitHub Actions runs native Rust tests, the Kotlin/Rust JNI contract check, Android JVM unit tests, native Android library builds, and debug/release APK packaging. Passing CI does not establish real-device AAudio stability or device-specific PCM format support.

AI Assist is used for Development

## License

See [LICENSE](LICENSE) and the applicable third-party licenses. Dependency and font notices are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).


Experimental USB Direct transport status: the Android libusb FD bridge includes asynchronous isochronous OUT transfers, explicit-feedback IN polling for asynchronous endpoints, packet-level completion validation, bounded PCM refill and underrun recovery, cancellation/drain handling, and session-owned teardown. UAC2 clock topology resolution and descriptor-driven clock negotiation are implemented with control-transfer verification and rollback. These are software implementation and CI-tested behaviors; endpoint timing, negotiated formats, clock stability, audible output, and device compatibility remain unverified until tested with physical DACs and, where available, USB bus traces. Do not treat USB Direct as bit-perfect or production-ready. Interface claiming detaches the kernel audio driver (`snd-usb-audio`) to obtain exclusive access; this removes the device from Android's managed audio routing while a direct USB session is active.
