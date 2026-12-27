# Flowery Architecture

This guide explains the current application boundaries and runtime data flow. It is organized by subsystem; implementation details and test status live in the source code and [VALIDATION.md](VALIDATION.md). Physical-device outcomes are recorded in [PHYSICAL_TEST.md](PHYSICAL_TEST.md).

## System overview

Flowery is an Android music player with a Kotlin UI/service layer and a Rust audio engine. Kotlin owns Android framework integration, user interaction, SAF access, route selection, and playback-session orchestration. Rust owns decoding, PCM conversion, audio-format handling, and the native USB transport.

| Area | Main responsibility |
|---|---|
| app/src/main/java | Android UI, library access, playback service, route selection, device callbacks, and settings |
| PlaybackService.kt | MediaSession, playback notification, queue state, Android audio-device callbacks, and metadata publication |
| FloweryPlayer.kt | Player UI integration, playback actions, output selection, and native-session coordination |
| PlaybackCoordinator.kt | Playback lifecycle and track-position handling during reopen/transition |
| AndroidOutputRouteResolver.kt | Android speaker, wired, and Bluetooth route selection |
| UsbAudioDeviceScanner.kt | USB Audio Class discovery and descriptor snapshot collection |
| native/src/lib.rs | JNI entry points and native module registration |
| native/src/streaming.rs | Incremental audio decoding and source-rate PCM production |
| native/src/pcm_format.rs | Integer PCM representation, packing, and quantization |
| native/src/pcm_transport.rs | Shared bounded SPSC PCM-ring construction |
| native/src/aaudio.rs | Android AAudio output backend |
| native/src/usb_audio.rs | UAC1/UAC2/UAC3 configuration and playback-alternate parsing |
| native/src/output_compatibility.rs | Descriptor-driven DAC PCM tuple selection and conversion assessment |
| native/src/usb_feedback.rs | Explicit-feedback decoding, clock tracking, and packet scheduling |
| native/src/usb_isochronous.rs | Isochronous packet sizing and transfer validation |
| native/src/usb_stream.rs | Asynchronous libusb playback worker and transfer lifecycle |
| native/src/usb_libusb.rs | Android USB file-descriptor wrapping and native interface ownership |

## Playback data flow

### Android-managed output

SAF audio document → Symphonia decoder → source-rate PCM conversion → bounded SPSC PCM ring → AAudio callback → Android audio system.

The AAudio callback consumes prepared PCM frames. It must not perform file I/O, decode audio, acquire a blocking engine mutex, or allocate a temporary PCM buffer. Android may negotiate the final stream rate, format, device, and sharing mode; diagnostics must be used when the actual stream configuration matters.

Flowery requests AAudio performance mode NONE (Balanced). Sharing mode is a separate compatibility decision; an Exclusive request must be verified after stream open and must fail closed when the required contract is not met.

### USB Direct output

SAF audio document → Symphonia decoder → source PCM → compatibility planner and required conversion → USB PCM subslot packing → bounded transfer queue → asynchronous isochronous OUT transfers → USB DAC.

USB Direct owns its USB interface and libusb session. It is not an Android AudioTrack/AAudio route. Descriptor parsing, compatibility planning, clock negotiation, feedback tracking, packet scheduling, and transfer ownership are separate responsibilities.

## PCM transport and ownership

AAudio and USB Direct use independent SPSC PCM rings. A decoder-side producer owns each ring's producer endpoint; the output callback or USB worker owns its consumer endpoint. A single ring is not shared by multiple consumers.

The USB PCM queue is bounded to 16,384 interleaved frames. Queue operations are frame-aligned. A full queue is transient back-pressure: the producer waits and retries rather than treating ordinary consumer lag as a fatal playback error. Malformed PCM and terminal producer states remain errors. EOF and decoder errors are sideband state, not PCM payload.

The AAudio callback reads from its consumer endpoint without taking the engine mutex or allocating a temporary PCM buffer. USB transfer callbacks publish completion state; the owning worker performs packet validation, PCM production, resubmission, cancellation, and teardown.

## Android media session and output routing

PlaybackService publishes Android MediaSession state and metadata. Metadata extraction is asynchronous because SAF document providers may block. Playback-generation checks prevent late metadata results from replacing the selected track's current state.

Android output routing and USB DAC discovery are separate. Android-managed routes include the built-in speaker, wired audio, and Bluetooth. USB Direct is selected through USB host discovery and permission handling.

A detected output-device change pauses playback, reopens the output at position 0, and requires an explicit user action to resume. This applies to USB attach/detach and Android-managed route changes. The old output session must be torn down before the replacement is started. The current OutputRouteTransitionPolicy and its JVM test both require positionMs=0 and startPaused=true; do not document elapsed-position preservation as current behavior.

## USB Audio discovery and compatibility

### Descriptor parsing

native/src/usb_audio.rs parses configuration descriptors and exposes candidate AudioStreaming playback alternates. It records protocol, channels, subslot width, valid-bit resolution, data format, sample-rate information, endpoint geometry, synchronization mode, feedback association, and SuperSpeed companion fields.

Malformed or ambiguous alternates must fail closed. A parsed descriptor is a capability advertisement, not proof that the DAC accepts a particular runtime clock or produces audible output.

### Output compatibility planning

native/src/output_compatibility.rs compares the decoded source tuple with the descriptor-derived DAC capabilities:

- sample rate;
- channel count;
- valid bit depth and subslot width;
- integer or floating-point representation;
- required channel mapping and conversion.

The planner prefers the source sample rate when the DAC advertises it. Bit-depth conversion is preferred over unnecessary sample-rate conversion when the rate is available. A plan describes required processing; it does not claim that processing has already happened.

When required, the USB PCM producer uses a stateful 64-tap windowed-sinc resampler. Integer bit-depth reduction uses TPDF dithering. Any resampling, precision reduction, sample-format conversion, or channel mapping means the path is not bit-perfect relative to the decoded source PCM.

### Clock and feedback

UAC1 sampling-frequency control is negotiated through the endpoint control advertised by the selected alternate. UAC2/UAC3 use the AudioControl clock topology and runtime clock requests. A provisional rate is not authoritative until the relevant clock range and readback checks succeed.

Asynchronous OUT endpoints require a valid explicit-feedback path in the supported transport model. Feedback samples feed a rate tracker and packet scheduler. Startup acquisition retries are non-terminal; an invalid or terminal feedback transfer must not be treated as a valid clock measurement.

Adaptive and synchronous endpoints without explicit feedback use their nominal scheduling contract. The absence of a feedback endpoint is not itself a stale-feedback error.

### Hardware volume

USB hardware volume is controlled through a supported UAC Feature Unit. Availability and writable channels are descriptor-dependent. A successful control request must be verified by readback; an app slider change alone is not proof that the DAC accepted the new level.

## USB transfer lifecycle and failure containment

native/src/usb_stream.rs owns the asynchronous transfer ring and worker lifecycle. Transfer callbacks publish completion state; the worker validates packets, schedules replacements, and coordinates cancellation.

On pause, stop, disconnect, or teardown:

1. Stop scheduling new transfers.
2. Cancel submitted transfers.
3. Drain their completion callbacks.
4. Release callback-owned buffers and native session state only after ownership has returned.

If callback drain cannot be established, retain the resources rather than freeing memory that a submitted transfer may still reference. A device-disconnect status is a transport event; it must not be confused with natural track EOF. Reconnect requires a fresh device/session probe. Worker shutdown is bounded to 3 seconds, including cleanup after startup validation failure or timeout. If the worker panics or does not stop within that deadline, the session remains registered and the Android USB connection stays open; the session cannot be reused. The Android file descriptor is released only after native teardown confirms all submitted callbacks have drained.

## DSD audio pipeline

DSD sources are decoded before selecting an output transport. The output paths are distinct:

- DSD-to-PCM: decode/decimate to PCM, then use the selected Android or USB PCM output.
- DoP: preserve DSD payload inside a descriptor-backed PCM Type I carrier. The carrier rate and tuple must match exactly; DoP is not PCM resampling.
- Native DSD: requires a validated native transport profile and exact hardware metadata.

Auto mode prefers a validated Native DSD path. If Native DSD is unavailable, it evaluates descriptor-validated DoP for DSD64/DSD128, then falls back to DSD-to-PCM when DoP is unsupported. The current settings model has no separate Allow DoP in Auto preference.

The production UAC2 Native DSD profile registry is empty and deny-by-default. A UAC2 RAW_DATA descriptor does not define DSD packing, bit order, word alignment, or clock ratio. Do not add a production profile without exact device identity, descriptor, serializer, clock, and physical qualification evidence.

For USB DSD-to-PCM, the preferred output rate is 88.2 kHz when advertised, then 44.1 kHz, then 48 kHz. The selected output rate must be confirmed by the active UAC clock path. A dual-rate UAC1 device that advertises both 44.1 and 48 kHz is expected to select 44.1 kHz; it does not test a 48 kHz-only fallback.

## Gapless playback

Gapless playback separates track EOF from queue EOF. A completed decoder does not necessarily mean the output stream should be closed: the current PCM tail must drain while the next prepared producer becomes ready.

The playback coordinator prefetches the next track's decoder and metadata. AAudio output reuse is allowed only when the next track's output signature matches the active output (sample rate, channel count, PCM format, device identity, and sharing mode). A changed signature requires an explicit drain/reopen path.

A handoff must not reuse stale producer state or mix frames from different playback generations. Telemetry and physical listening tests provide different evidence: clean counters do not prove audible continuity, and listening alone does not prove sample-perfect continuity.

## Library, metadata, and lyrics

Flowery uses Android's Storage Access Framework rather than MediaStore. Users grant access to folder trees; enabled roots are scanned and indexed. Kotlin handles document-provider access, while the Rust catalog layer handles supported metadata and audio parsing.

The SQLite catalog stores track identity and library metadata. Embedded lyrics and same-folder sidecar lyrics are indexed separately. Lyrics are parsed away from the UI and audio-rendering paths; playback-generation checks prevent results for an old track from appearing after a queue change.

Supported lyric formats include LRC, plain text, SRT, WebVTT, ASS/SSA, TTML, and SAMI/SMI. Timed formats provide playback-position synchronization; plain text is untimed. ASS/SSA parsing does not imply support for every styling directive.

Audio tag editing and artwork handling use format-specific tag support. Unsupported tag combinations and SAF provider write failures must be reported as failed edits; successful metadata changes must not be inferred from a UI action alone.

## ReplayGain and processing boundaries

ReplayGain processing belongs to the Android-managed PCM path. USB Direct bypasses this gain stage, but that fact alone does not guarantee bit-perfect output: the compatibility planner may still require sample-rate, bit-depth, or sample-format conversion. The negotiated output tuple and conversion diagnostics determine bit-perfect eligibility.

## UI and presentation

The UI is implemented with Kotlin and Jetpack Compose. The now-playing screen presents track metadata, artwork, playback controls, output selection, and lyrics. Theme and typography are presentation concerns; they must not own playback-session or native transport state.

## Contributor change checklist

Before changing an output or playback subsystem:

1. Identify which layer owns the behavior: Android service/UI, Kotlin policy, JNI contract, or Rust engine.
2. Preserve the single-owner contract for PCM producers, consumers, USB transfers, and callbacks.
3. Update the relevant unit/regression tests and JNI contract checks when a boundary changes.
4. Update this guide only when architecture or ownership changes; put build commands in [BUILDING.md](BUILDING.md), automated test procedures in [VALIDATION.md](VALIDATION.md), and physical outcomes in [PHYSICAL_TEST.md](PHYSICAL_TEST.md).
