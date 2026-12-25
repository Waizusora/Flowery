# Architecture Reference

## Components

| Component | Responsibility |
| --- | --- |
| `app/src/main/java` | Android UI, library access, playback service, route selection, and device-change handling |
| `AndroidOutputRouteResolver.kt` | Detects connected Android outputs and resolves AUX, speaker, or Bluetooth device IDs |
| `UsbAudioDeviceScanner.kt` | Enumerates USB Audio Class devices and reports interface/endpoint metadata separately from Android USB output routes |
| `PlaybackService.kt` | Owns the media session, queue, audio-device callback, output-route reopen orchestration, and event-driven media metadata publication |
| `PlaybackCoordinator.kt` | Coordinates playback lifecycle and reopens the active track at a captured position |
| `native/src/lib.rs` | JNI entry points and native module registration |
| `native/src/streaming.rs` | Incremental Symphonia decode and source-rate PCM frame production |
| `native/src/pcm_format.rs` | Generic signed-integer PCM format and quantization contract |
| `native/src/pcm_transport.rs` | Shared bounded SPSC PCM byte-ring construction for independent backend producer/consumer endpoints |
| `native/src/usb_audio.rs` | Vendor-independent UAC1/UAC2/UAC3 configuration descriptor parsing and playback alternate discovery |
| `native/src/output_compatibility.rs` | Descriptor-driven USB DAC output tuple selection and explicit conversion/bit-perfect assessment |
| `native/src/usb_isochronous.rs` | Full/high-speed isochronous PCM packet scheduling and transfer lifecycle validation helpers |
| `native/src/usb_feedback.rs` | Explicit feedback packet decoding, clock tracking, outlier rejection, and frame scheduling |
| `native/src/usb_stream.rs` | Asynchronous libusb isochronous OUT worker, transfer ring, pause/seek/stop, cancellation, and teardown |
| `native/src/usb_libusb.rs` | Android USB file-descriptor wrapping and native interface ownership through libusb |
| `native/src/aaudio.rs` | Android AAudio output backend, including the Balanced performance-mode request, requested-device selection, sharing-mode verification, and fail-closed exclusive mode |
| `native/src/playback_session.rs` | Playback lifecycle, seek coordination, and worker ownership |

## Data flow

Android-managed output:

`SAF descriptor → Symphonia → source-rate PCM conversion → bounded rtrb SPSC PCM ring → AAudio → Android audio system`

Direct USB output:

`SAF descriptor → Symphonia → typed source PCM chunks → bounded rtrb SPSC PCM ring → adaptive PCM output pipeline → USB Type I subslot packing → isochronous OUT transfer ring → USB DAC`

Flowery first validates the decoded source rate, channel count, precision, and data format against descriptor-derived DAC capabilities. When the selected USB output tuple differs from the source tuple, the live USB PCM producer converts the samples before USB subslot packing: sample-rate changes use the stateful 64-tap windowed-sinc resampler, and integer bit-depth reduction uses TPDF dithering. Exact matching integer tuples retain the typed passthrough path. The direct path is not advertised as bit-perfect when conversion occurs, and exact-match output still requires end-to-end validation of decoder behavior, USB transport, clocking, and DAC output.

## PCM transport ownership

The AAudio and direct USB routes each own an independent `rtrb` SPSC PCM ring, constructed through the shared `pcm_transport` module. The decoder-side worker is the sole producer and the output callback or USB submit worker is the sole consumer. The routes do not share one ring: simultaneous fan-out requires a separate ring for each consumer. PCM capacity and transfer operations are byte-oriented internally but are validated and accounted in complete interleaved frames. EOF and decoder errors are sideband state and do not consume PCM slots.

The AAudio callback reads directly from its consumer endpoint without acquiring the engine mutex or allocating a temporary PCM buffer. Its producer endpoint is owned by the AAudio engine. The USB queue stores separate producer and consumer endpoints in interior-mutable cells with a documented single-producer/single-consumer thread ownership contract. PCM queue operations do not acquire a queue-state mutex; occupancy is tracked independently with an atomic frame counter. A full queue is treated as transient back-pressure: the decoder producer waits and retries, and only malformed input or a terminal queue state fails playback. The libusb transfer ring, packet scheduler, explicit-feedback transfer, packet validation, and bounded cancellation/drain rules are unchanged by the PCM transport migration.

AAudio requests `AAUDIO_PERFORMANCE_MODE_NONE` (Balanced) as its only performance mode. The requested performance mode is independent of AAudio sharing mode; Exclusive and Shared remain separate route compatibility choices. Android may negotiate the final stream configuration, so diagnostics must be used to inspect the actual stream.

## Android media-session controls

`PlaybackService` handles SystemUI media-session commands on the service callback thread. Embedded audio metadata is read asynchronously because SAF document providers may block while opening or extracting tags. A monotonically increasing playback request generation prevents a delayed metadata result from replacing the metadata or playback request for a newer queue selection. Media-session metadata is published only when the selected title, artist, or duration changes; the periodic progress task updates playback position and state without repeatedly replacing session metadata or reposting the notification.

## Output routing

The application resolves Android-managed output targets and a separate direct USB Audio Class path. Android-managed outputs include AUX, built-in speaker, and Bluetooth. The direct USB path requires USB Host permission, a descriptor-derived AudioStreaming alternate, and successful libusb fd wrapping. AAudio remains the Android-managed backend; it is not used as a silent fallback when direct USB startup fails.

The playback service monitors Android output-device additions and removals. If the monitored Android output snapshot changes while playback is active or paused, it reopens the current track on the newly resolved output, retaining the playback position and play/pause state. USB detach and transport errors must be treated as terminal for the active direct USB session; successful teardown is required before the Android-owned USB connection can be closed.

## USB audio discovery and configuration

`UsbAudioDeviceScanner` enumerates devices exposed by Android USB Host and retains devices with Audio Class interfaces (or an Audio Class device-level declaration). It records Audio Control and Audio Streaming interface presence, interface protocol, alternate setting, and endpoint address, direction, transfer type, and maximum packet size.

The native `usb_audio` module parses raw configuration descriptor bytes without VID/PID-specific tables. It recognizes UAC1, UAC2, and UAC3 protocol layouts; extracts AudioStreaming alternate settings, PCM Type I channel/subslot/bit resolution, sample-rate or clock topology metadata, isochronous OUT endpoint metadata, and explicit/implicit feedback association. UAC3 channel geometry is resolved through its Cluster descriptor references. `plan_pcm_playback` selects a descriptor-advertised alternate matching the requested PCM parameters.

On Android, `UsbLibusbSession` keeps the permission-granted `UsbDeviceConnection` alive and passes its file descriptor to `libusb_wrap_sys_device`. Before the native session starts, Kotlin force-claims the selected AudioStreaming interface on the same file descriptor so that the kernel `snd-usb-audio` driver is detached and the interface is owned by usbfs; the native session then claims it (a no-op for the kernel on the shared descriptor, with one explicit detach-and-retry on `LIBUSB_ERROR_BUSY`) and sets its alternate setting. For UAC2 clock negotiation, Kotlin also force-claims the AudioControl interface on the same descriptor, because usbfs rejects interface-recipient control requests for interfaces the file does not own. libusb auto-detach is intentionally not enabled because it uses `USBDEVFS_DISCONNECT_CLAIM` excluding usbfs, which returns `EBUSY` for an interface already owned by usbfs. Detaching the kernel driver removes the interface from Android's managed audio routing for the duration of the session. The libusb wrapper releases the interface and closes its handle before Kotlin closes the Android connection. Do not use another USB control/session owner on the same interface concurrently. If the platform backend does not support fd wrapping, startup fails explicitly rather than silently switching to AAudio.

UAC1 endpoint sampling frequency is configured through the endpoint control request. UAC2 clock negotiation uses descriptor-derived clock topology and advertised clock ranges; selector and multiplier paths are validated before applying changes. When startup fails after a clock change, the previous clock state is restored and verified. These controls are performed before starting the native stream.

## Direct USB transfer worker

The Android native transport owns a bounded ring of four to 32 libusb isochronous OUT transfers, each containing eight service packets. The selected depth is calculated from the sample rate and service interval using a 4 ms target for constant-frame packets and an 8 ms target for fractional-frame packets, then constrained to half of the PCM queue capacity. If the minimum four-transfer ring cannot fit that budget, startup fails closed rather than exceeding the queue bound. The worker also owns an explicit feedback IN transfer when the selected alternate advertises one. Full-speed and high-speed service intervals and payload capacities are calculated from bus speed, `bInterval`, and the complete `wMaxPacketSize` transaction encoding. SuperSpeed isochronous scheduling uses validated SuperSpeed Endpoint Companion descriptors and the SuperSpeed service-interval budget. SuperSpeedPlus companion extensions remain unsupported, and physical SuperSpeed controller/DAC behavior is still hardware-unverified.

Transfer callbacks only publish an atomic completion flag. The worker performs packet-status and actual-length validation, updates played-frame accounting, refills PCM buffers, resubmits transfers, and processes feedback clock estimates. Full-speed 10.14 and high-speed 16.16 explicit feedback formats are decoded; estimates are range-checked, smoothed, guarded against abrupt outliers, and used for packet frame scheduling. Implicit feedback is not implemented. Devices that require implicit feedback must not be assumed to work.

The PCM producer owns a persistent output pipeline before the USB encoding boundary. Exact matching tuples preserve typed integer samples; mismatched tuples are converted through normalized high-precision samples, with stateful sample-rate conversion where required and TPDF dither for integer precision reduction. The final encoder packs the negotiated output into signed little-endian USB Type I subslots with left-aligned valid bits. The USB transfer worker itself does not apply application volume, EQ, normalization, or mixing. Conversion means the resulting stream is not bit-perfect relative to the decoded source PCM. Exact-match passthrough still does not prove bit-perfect output: source decoding, DAC clocking, and physical transport require device-level validation.

## USB lifecycle and failure containment

The worker is the sole owner of submitted transfer processing. Stop, seek, close, and stream errors request cancellation and continue pumping libusb events until every submitted transfer callback has been observed. A cancellation request returning `LIBUSB_ERROR_NOT_FOUND` is not treated as callback completion; the worker still waits for the completion signal. A disconnected device or another terminal event error moves the worker into cancellation and drain.

Transfer drain is bounded. If callbacks do not arrive before the drain deadline, or the worker cannot exit before its bounded join deadline, the session is marked unsafe. Submitted transfer memory, callback state, libusb session/context, and the Android USB connection are deliberately retained rather than risking use-after-free. An unsafe session cannot be restarted or closed as if teardown had succeeded. This is a fail-safe resource retention strategy, not successful disconnect recovery.

Pause stops refilling audio transfers and acknowledges only after outstanding audio transfers drain; explicit feedback may continue while paused. Resume restarts audio submission. Seek stops and joins the worker before mutating decoder position, then starts a new worker with the existing stream configuration. Close uses the same lifecycle gate as start and seek, drains the worker, and removes the native session only after safe teardown. Stop and close failures must remain visible to the Kotlin owner.

## Validation status and limitations

Native unit tests cover packet scheduling, feedback decoding/tracking, transfer completion validation, cancellation classification, bounded drain decisions, and resource retention helpers. CI builds native Android libraries and debug/release APKs and runs native and Android unit tests. CI success does not replace physical testing.

Required hardware validation remains: sustained playback across supported sample rates and channel layouts; pause/resume and repeated seek; natural EOF; stop and close during active transfers; unplug while playing; rapid detach/reattach; and verification that no stale session or file descriptor is reused. SuperSpeed scheduling and implicit feedback remain unsupported. No generic claim of bit-perfect playback or universal UAC device compatibility is made.

## PCM boundary

The decoder may use floating-point working samples internally for formats that require conversion. The USB encoder then packs the resulting typed samples into the descriptor-selected signed-integer subslot format. AAudio is configured for signed-integer PCM. These format boundaries are separate and must not be conflated with proof of bit-perfect source preservation.


---

# Consolidated implementation references

The following sections preserve the implementation contracts and historical engineering notes migrated from the former standalone documents. Original technical details and validation records are retained.


---

## Migrated source: `docs/ADAPTIVE_DAC_COMPATIBILITY.md`

##### Adaptive DAC Compatibility

###### Scope of the first implementation stage

The native output compatibility planner is descriptor-driven and read-only. It
selects a USB Audio Class playback alternate and output PCM tuple from the
formats, channel count, sample rates, bit resolution, and subslot size exposed
by the DAC descriptors. It does not claim an interface, negotiate a clock, or
modify decoded samples.

The planner is exposed to Android through
`NativeAudio.nativePlanUsbOutputCompatibility` and
`UsbAudioDeviceScanner.planNativeCompatibility`. Planning emits a
`DAC_COMPATIBILITY_PLAN` record through Android Logcat under the
`FloweryDiagnostics` tag.

###### Selection policy

1. Require an exact channel-count match; channel mapping is not silently
   invented by the planner.
2. Avoid bit-depth reduction whenever a higher-precision compatible alternate
   exists, even when that requires sample-rate conversion.
3. Among candidates with equivalent precision loss, preserve the source sample
   rate whenever the DAC advertises it.
4. Prefer the decoder's native sample representation and exact valid bit depth.
5. If no exact sample rate exists, select the closest advertised rate and mark
   high-quality resampling as required.
6. Reducing integer precision requires TPDF dithering; expansion must preserve
   sample values and must not claim additional source resolution.
7. Preserve the decoder's typed PCM queue. The planner describes output work;
   it does not convert the decoder's samples.

For example, a 24-bit/96 kHz stereo source planned against a DAC that advertises
only 24-bit/48 kHz produces an output target of 24-bit/48 kHz and sets
`requires_resampling=true`. Against a 16-bit/48 kHz-only DAC, it also sets
`requires_bit_depth_conversion=true`.

###### Preserve the source sample rate before converting precision

USB DSP Adaptive must not resample merely because a DAC supports a different
bit depth at another sample rate. The planner ranks a source-rate match ahead
of bit-depth preservation. If the DAC accepts the source sample rate and channel
count but only offers a lower PCM precision, Flowery keeps the source rate and
performs only the required bit-depth conversion (with TPDF dither for integer
precision reduction).

For example, a 24-bit/48 kHz source sent to a DAC offering 16-bit/48 kHz and
24-bit/44.1 kHz is planned as 16-bit/48 kHz. No sample-rate conversion is
performed. Resampling is selected only when no compatible DAC alternate or
confirmed clock range accepts the source sample rate.

UAC2 rates omitted from AudioStreaming descriptors remain provisional. The
Clock Source range/clock negotiation is authoritative: if it does not confirm
the source rate, startup must select a confirmed supported rate and rebuild the
output pipeline before USB transfer. A provisional descriptor candidate must
never be treated as final hardware capability.

###### Bit-perfect assessment

The planner reports `candidate` only when sample rate, channel count, sample
representation, and valid bit depth match the decoded source tuple. This is
not a certification: the USB clock negotiation, packet transport, device
behavior, and hardware output still need validation.

Any resampling, bit-depth conversion, sample-format conversion, channel
mapping, software gain, EQ, mixing, or other sample processing makes the
stream not bit-perfect relative to the decoded PCM. Lossy source formats must
also not be described as bit-perfect copies of an original uncompressed master;
the relevant comparison is the decoded PCM at Flowery's output boundary.

Bit-perfect is a USB Direct-only feature and diagnostic. AAudio does not
participate in bit-perfect evaluation: it uses Android-managed output, and
Info Audio reports its actual stream characteristics without displaying a
bit-perfect status. Android's AudioFlinger, Audio HAL, route DSP, and downstream
device processing remain outside Flowery's control.

###### UAC2/UAC3 clock multiplier control validation

Clock Multiplier numerator and denominator controls accept only readable
UAC2/UAC3 encodings: `0b01` (read-only) and `0b11` (read/write). Absent
(`0b00`) and reserved (`0b10`) encodings are rejected before any `GET_CUR`
request. UAC3 uses its 32-bit `bmControls` layout and UAC3 entity descriptor
subtypes while retaining the corresponding clock request semantics.

###### Validation and follow-up

##### Android AAudio negotiated stream contract

AAudio is validated independently from USB Direct. After opening the stream,
Flowery reads the actual sample rate, channel count, PCM format, sharing mode,
and device ID. The opened PCM signature must match the requested sample rate,
channel count, PCM format, and sharing mode; a mismatch closes the stream and
fails startup. A requested device ID must also match the actual device ID.
The requested performance mode is Balanced, while the actual performance
mode is reported separately because Android controls final stream behavior.

This is an open-time compatibility check, not an application resampler. AAudio
uses Android-managed output and downstream conversion remains outside Flowery's
control. The native regression tests exercise exact-match acceptance and
fail-closed sample-rate, channel-count, PCM-format, and sharing-mode mismatch
cases. Device-specific AAudio behavior still requires physical Android testing.

Adaptive tuple selection is now connected to the USB Direct startup path. The
compatibility planner selects the DAC tuple first; the transport planner then
resolves the exact interface, alternate, endpoint, packet schedule, feedback,
and UAC2/UAC3 clock topology for that tuple. The selected output rate is passed to
UAC1 endpoint or UAC2/UAC3 clock negotiation, USB packet scheduling,
playback-frame accounting, and seek restart.

The live USB PCM producer now owns a persistent output pipeline. Exact native
tuples bypass conversion and preserve the typed integer path. Mismatched tuples
are converted through normalized high-precision samples; rate changes use the
stateful 64-tap windowed-sinc resampler, bit-depth reduction uses TPDF dither,
and the resampler tail is flushed at EOF. A new pipeline is created after seek,
resetting filter history and dither state.

###### Rate authority and confirmation

The compatibility planner records a `rate_authority` for the selected output rate:

| Authority | Meaning |
| --- | --- |
| `descriptor_discrete` | The rate appears in a UAC1 discrete sample-rate list or an equivalent advertised list. |
| `descriptor_continuous` | The rate lies in a UAC1 continuous sample-rate range. |
| `provisional_uac2_clock` | UAC2 AudioStreaming descriptors do not carry sample rates. The planner accepts the source rate provisionally; USB Direct startup must confirm it through the resolved Clock Source `GET_RANGE` (and `SET_CUR`/`GET_CUR` when the source is host-programmable). |
| `provisional_uac3_clock` | UAC3 AudioStreaming descriptors do not carry sample rates. The planner accepts the source rate provisionally; startup must confirm it through the resolved UAC3 Clock Source path. |
| `uac3_clock_range` | The selected rate was confirmed by the UAC3 Clock Source range/clock negotiation path. |

A UAC2 or UAC3 provisional plan may still report `bit_perfect=candidate` when channels, valid bits, and sample representation match. After clock negotiation completes, the session status demotes the candidate when the active source rate does not equal the selected output rate or when confirmation did not reach a verified or read-only-matched confidence level.

###### Session confidence model

USB Direct session status exposes structured confidence fields separate from the selected PCM tuple:

| Field | Role |
| --- | --- |
| `uacVersion` / `uacProtocol` | Protocol of the active path (`UAC1` / `0x00`, `UAC2` / `0x20`, or `UAC3` / `0x30`). |
| `interfaceNumber` / `alternateSetting` | Descriptor-selected streaming alternate. |
| `clockConfidence` | `verified`, `read_only_matched`, `set_without_readback`, `descriptor_fixed`, or `incomplete`. |
| `requiredClockRateHz` / `negotiatedClockRateHz` | Required source rate versus the rate observed or programmed after negotiation. |
| `rateConfirmation` | `pending`, `confirmed`, `set_without_readback`, or `unconfirmed`. |
| `feedbackConfidence` | `not_configured`, `acquiring`, `locked`, `stale`, or `failed`. |
| `transportConfidence` | Aggregate of clock and feedback confidence (`high`, `medium`, `low`, `incomplete`). |

Info Audio reads these fields from the live session status JSON. Logcat continues to emit `UAC2_CLOCK_READY`, `PLAYBACK_START_SUCCESS`, and feedback telemetry under `FloweryUsbNative`.

Remaining work before considering adaptive playback production-ready:

- Add frequency-response, alias-rejection, latency, CPU, seek-reset, and
  chunk-boundary integration tests across the live producer boundary.
- Validate 24/96-to-24/48, 24/96-to-16/48, 16/44.1-to-24/48, and lossy
  Float32-to-integer paths on physical DACs, including UAC1/UAC2/UAC3 clock and
  feedback behavior.
- Expose the actual negotiated USB clock and feedback state separately from
  the selected output tuple, including readback confidence for UAC1/UAC2.
- Promote bit-perfect from candidate to verified only after all Flowery-side
  processing and transport invariants are checked. Hardware/analog output
  cannot be certified by software telemetry alone.
No CI, log, or text-output files are created by this feature.


###### UAC1 continuous sample-rate ranges

UAC1 Type I format descriptors may advertise a continuous sample-rate range
(`bSamFreqType = 0`) instead of a discrete list. Flowery treats that range as
authoritative only when the selected alternate also advertises endpoint
sampling-frequency control (`bmAttributes` bit 0 in the class-specific
endpoint descriptor). Planning then requires a UAC1 endpoint `SET_CUR` for the
chosen rate. Per USB Audio 1.0 §5.2.3.2, the session follows the write with
endpoint `GET_CUR`; a matching three-byte result reports
`clockConfidence=verified`. If the device does not return a complete readback,
the session retains `clockConfidence=set_without_readback` rather than claiming
verification. A complete but invalid or mismatched rate is rejected.

Rates outside the advertised continuous range are rejected at planning time.
Packet scheduling uses the selected integer sample rate and remains independent
of whether the rate came from a discrete list or a continuous range.

###### Feedback association scope

- Asynchronous OUT with a protocol-valid explicit feedback endpoint is
  supported for UAC1 and UAC2/UAC3. UAC1 requires the exact IN endpoint address
  named by non-zero `bSynchAddress`. UAC2/UAC3 prefers an IN feedback endpoint
  with the same endpoint number and opposite direction in the same alternate.
  For compatibility with devices exposing exactly one feedback IN endpoint at
  a different number, the parser also accepts that sole opposite-direction
  candidate; multiple candidates remain ambiguous and are rejected. This is a
  bounded compatibility behavior, not an explicit address association encoded
  in the UAC2 endpoint descriptor. Session status reports
  `feedbackConfidence=locked` once samples are accepted.
- Asynchronous OUT without an explicit feedback endpoint is rejected. The
  transport does not implement implicit-feedback association through a separate
  IN data endpoint and must not substitute the negotiated nominal rate for a
  missing device feedback clock.
- Adaptive and synchronous OUT endpoints that correctly omit feedback remain
  eligible; they rely on the host service interval rather than feedback.
- Missing, mismatched, duplicated, or malformed explicit feedback associations
  are rejected before the stream plan is exposed.

##### Asynchronous feedback priming

UAC1/UAC2 asynchronous OUT with an explicit feedback endpoint may begin isochronous
OUT transfers at the negotiated nominal sample rate while the feedback clock is
still acquiring. Packet sizing switches to the measured feedback estimate once the
tracker locks. Feedback completion failures before lock are retried without failing
the stream; failures after lock remain terminal.

###### SuperSpeed USB Audio (P3)

When the negotiated libusb bus speed is SuperSpeed or SuperSpeed Plus, the
isochronous scheduler uses 125 µs service-interval units and four-byte
high-speed-style feedback packets. Configuration parsing records SuperSpeed
Endpoint Companion (`bDescriptorType = 0x30`) `wBytesPerInterval` values and
prefers them as the per-interval payload budget so burst capacity is not
under-counted relative to the base endpoint `wMaxPacketSize`.

###### USB Audio Class 3.0 (UAC3)

Configuration parsing recognizes Audio class protocol `0x30`. UAC3
AudioStreaming alternates use the 23-byte AS_GENERAL descriptor for Type I
PCM geometry (`bmFormats`, `bSubslotSize`, `bBitResolution`) and resolve
channel counts from Cluster high-capability headers (`bDescriptorSubtype =
0x47`) referenced by `wClusterDescrID`. Endpoint and explicit/implicit
feedback association follow the UAC2 rules. Sample rates remain clock-sourced;
planning accepts the host rate without issuing UAC2-layout clock controls
until a dedicated UAC3 control path exists.

###### UAC3 clock control runtime

UAC3 Clock Source, Selector, and Multiplier entities are resolved from the
AudioControl interface (protocol `0x30`). Frequency CUR/RANGE transfers reuse
the UAC2 request codes (`0x01` / `0x02`) with entity-indexed `wIndex` layout.
Descriptor subtypes differ from UAC2 (`0x0B` source, `0x0C` selector, `0x0D`
multiplier) and `bmControls` fields are 32-bit; the host programmability bits
for sample frequency remain in the low pair and drive the existing negotiation
path (`negotiateUac2Clock`).


###### UAC1 AudioStreaming IN data endpoints

A UAC1 AudioStreaming alternate may describe an isochronous IN data endpoint
for capture alongside a separate OUT playback alternate. An IN data endpoint
with Usage Type = Data and a valid asynchronous, adaptive, or synchronous
synchronization type is not an explicit feedback endpoint. The playback
descriptor parser ignores that valid capture endpoint; it must not mark the
alternate malformed merely because the endpoint direction is IN. UAC1 data
endpoints must use `bInterval=1` (one millisecond) and `bRefresh=0`;
nonconforming data endpoint descriptors are rejected. UAC1
class-specific EP_GENERAL descriptors are exactly seven bytes; truncated or
overlong descriptors invalidate that alternate instead of being treated as an
absent clock control.

UAC1 explicit feedback remains distinct: the playback OUT endpoint's non-zero
`bSynchAddress` must identify exactly one valid isochronous IN synchronization
endpoint in the same alternate. A capture IN data endpoint must never satisfy
that association. Missing, mismatched, duplicate, or malformed feedback still
rejects an asynchronous OUT playback alternate.

Regression coverage includes a composite UAC1 configuration containing a
synchronous OUT playback alternate and a synchronous IN capture alternate,
plus an asynchronous OUT alternate whose `bSynchAddress` incorrectly points
at an IN data endpoint. The latter remains rejected as an invalid feedback
association rather than being accepted as feedback.



---

## Migrated source: `docs/ANDROID_PCM_OUTPUT_CONTRACT.md`

##### Android-managed PCM output contract

This contract applies to Flowery's AUX, built-in speaker, and Bluetooth routes
that use Android AAudio. USB DAC playback remains on its separate USB Audio path.

###### Flowery's responsibility boundary

Flowery must submit the source PCM sample rate and integer bit depth unchanged
at its AAudio output boundary. Processing performed by Android AudioFlinger,
Audio HAL, vendor DSP, Bluetooth stack, or a remote Bluetooth codec after
Flowery submits the stream is outside Flowery's bit-perfect guarantee.

###### Required integer PCM formats

| Source PCM | AAudio output format | Bytes per sample |
| --- | --- | ---: |
| Signed 16-bit PCM | `AAUDIO_FORMAT_PCM_I16` | 2 |
| Signed packed 24-bit PCM | `AAUDIO_FORMAT_PCM_I24_PACKED` | 3 |
| Signed 32-bit PCM | `AAUDIO_FORMAT_PCM_I32` | 4 |

The requested sample rate is the decoder's source sample rate. Flowery must
verify the opened AAudio stream's actual sample rate, channel count, and format.
If the device route cannot open that exact tuple, playback must fail explicitly;
Flowery must not silently fall back to another bit depth or sample rate.

###### Prohibited transformations

- Do not normalize integer PCM through `f32` or `f64`.
- Do not resample integer PCM inside Flowery's Android-managed output path.
- Do not reduce 24-bit or 32-bit source PCM to 16-bit.
- Do not reduce 32-bit integer PCM to 24-bit.
- Do not silently substitute float PCM for integer PCM.

The decoder must retain typed integer samples. The AAudio producer packs those
samples into the selected integer PCM byte layout, and the native ring buffer
stores raw bytes. At unity software gain, the AAudio callback copies the PCM
bytes unchanged. Non-unity software gain uses integer fixed-point arithmetic.

###### Route scope

AUX, built-in speaker, and Bluetooth use the same AAudio integer PCM pipeline.
This contract describes the format Flowery submits to AAudio, not the format
that Android or a Bluetooth codec may use downstream.

###### Unsupported source formats

If a source does not decode to supported integer PCM (16, 24, or 32 valid bits),
Flowery must report an explicit unsupported-format error rather than convert it
silently. Support for native floating-point source files is a separate feature
and must not be confused with integer PCM preservation.



---

## Migrated source: `docs/DSD_AUDIO_PIPELINE.md`

##### Flowery DSD Audio Pipeline

###### Scope

This document tracks the native Rust DSD pipeline and its Android USB/AAudio
output integration. Host CI validates software behavior; physical DAC validation
remains outstanding.

###### Production dependencies

| Crate | Pinned version | Purpose | License |
| --- | --- | --- | --- |
| `dsd-file` | 0.1.0 | Streaming DSF and DSDIFF/DFF reader | MIT OR Apache-2.0 |
| `dsd-dst` | 0.1.0 | Lossless DST frame decoding to raw DSD | MIT OR Apache-2.0 |
| `dsd-pcm` | 0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | MIT OR Apache-2.0 |

`dsd2pcm` is not a production dependency. It may be consulted as an independent
algorithm/reference implementation during later validation, but it is not part
of the runtime dependency graph.

###### Container reader contract

`native/src/dsd_file_reader.rs` wraps `dsd-file` and exposes bounded borrowed
chunks from any Rust `Read` source.

- DSF and uncompressed DSDIFF/DFF data are normalized to channel-interleaved,
  MSB-first bytes.
- DSF's planar channel blocks and LSB-first bit order are normalized by
  `dsd-file`; Flowery must not reverse those bytes a second time.
- DST-compressed DFF frames remain a distinct `DstFrame` chunk. They must not
  be passed directly to `dsd-pcm`, DoP packing, or a native DSD USB transport.
- Chunk borrows remain valid until the next reader call. Consumers should process
  each chunk before requesting the next one, avoiding a whole-track allocation.
- The reader does not seek. Seeking requires a seekable source and a container
  offset/frame index; that is a separate playback-session responsibility.

The upstream reader validates header sizes and bounds its working block/frame
allocations. Its documented compatibility limits still apply: one to six
channels, raw 1-bit DSF/DFF or DST DFF, and no DSF multibit formats or DSDIFF
edit-master markers.

###### DST decoder contract

`native/src/dst_decoder.rs` wraps `dsd-dst` 0.1.0. It accepts one DSDIFF DSTF
payload and produces exactly one 1/75-second frame of channel-interleaved,
MSB-first raw DSD bytes. Frame size is derived from the validated DSD rate and
channel count by the decoder; unsupported rates and channel counts are rejected.

- The output buffer is cleared after any decode error because the upstream
  decoder documents its contents as unspecified on failure.
- Short plainly stored frames are padded with the DSD silence byte (0x69), as
  specified by the upstream decoder; this behavior is covered by a regression test.
- Unsupported segmented frames are rejected. Flowery does not silently fall
  back to treating their compressed payload as raw DSD.
- `native/src/dst_crc.rs` implements the DSDIFF 1.5 Appendix A CRC-32
  bit-serial algorithm over the decoded interleaved DSD frame. The four-byte
  `DSTC` value is interpreted big-endian. A mismatch is an integrity failure.
- `native/src/dst_dff_reader.rs` takes over the stream after the upstream DFF
  header and `FRTE` validation, pairing each `DSTC` only with the immediately
  preceding `DSTF`. A `DSTC` is optional independently for each frame, so
  files may contain a mixture of checked and unchecked frames. A present CRC
  must be exactly four bytes and immediately follow its frame. Duplicate,
  out-of-order, malformed, oversized, truncated, and excess chunks are rejected.
- `DsdChunk::DstFrame` now carries the compressed frame and its optional
  four-byte CRC together. After decoding, callers verify the CRC against the
  resulting interleaved DSD bytes using `dst_crc::verify`; CRC is never computed
  over compressed `DSTF` bytes.

The decoder is connected to the streaming `DsdPlaybackPipeline`, which
routes validated decoded frames to Native DSD, DoP, or DSD-to-PCM output. CRC
verification occurs before the frame enters any output encoder.

###### Output routing contract

The Auto resolver follows this detection-time priority:

1. Prefer Native DSD only when a standard UAC3 Type I DSD alternate or an exact
   device-specific UAC2 profile is validated. Validation includes the RAW_DATA
   tuple, packing, bit order, clock path, and feedback mode. The production UAC2
   profile registry is currently empty, so no UAC2 Native DSD DAC is enabled.
2. If Native DSD is not supported by the detected descriptor/profile/clock
   capabilities, evaluate DoP 1.1 for original DSD64 or DSD128 sources. DoP
   requires an exact descriptor-backed DSD/16 PCM Type I UAC2 alternate, PCM24
   geometry, matching channels, supported feedback, and a complete readable
   Clock Source path. No separate Allow DoP in Auto setting is required.
3. If DoP is unsupported, ambiguous, or fails any exact tuple/clock-topology
   validation, Auto selects DSD-to-PCM and the negotiated USB PCM output.
   Unsupported direct rates (including DSD256) go directly to PCM.
4. If a Native DSD candidate was selected but runtime startup later fails with
   a recoverable clock/startup error, the existing runtime recovery path restores
   the source position and retries DSD-to-PCM. A fatal clock rollback failure
   blocks fallback. Explicit Native and explicit DoP modes remain fail-closed
   and do not silently switch transports.
5. AAudio receives only Flowery-converted PCM; Android's normal PCM mixer is
   never treated as a DSD or DoP transport.

DoP is a bit-preserving DSD carrier, not DSD-to-PCM conversion. Its marker bytes,
carrier sample rate, channel ordering, and USB subslot alignment must remain
validated end to end.

##### DoP USB planning and compatibility contract

The Android DoP compatibility object contains two distinct layers: the outer
DSD output description (`output_sample_rate`, channels, valid bits, subslot,
and `output_data_format = "dop"`) and a nested `plan` object containing the
descriptor-backed PCM USB transport tuple. The nested plan must identify PCM
Type I, UAC2 protocol, the exact DSD/16 carrier rate, PCM24 geometry, and the
selected interface, alternate, endpoint, packet capacity, interval, and
feedback tuple.

The compatibility validator unwraps this nested tuple only for DoP. Existing
PCM, PCM8, and IEEE-float compatibility plans continue to read their tuple from
the root object. All tuple fields are still compared strictly; a mismatch in
rate, channel count, bit depth, subslot, interface, alternate, endpoint, or
transport format rejects the candidate. This prevents a DoP plan from being
mistaken for an incomplete PCM plan without weakening the established UAC1 or
UAC2 PCM checks.

The decoder's prepared playback tuple is not the DSD source rate. For a DSD
file, the prepared session may report its default DSD-to-PCM output rate (for
example, 88.2 or 96 kHz) and PCM output geometry. Direct DoP planning obtains
the original DSD rate and channel count separately from the native decoder's
DSD source metadata. Diagnostic fields named `sourceRate` in the generic USB
scan/compatibility log refer to the prepared playback tuple; they must not
be interpreted as proof of the original DSD rate. DoP startup independently
checks that the opened decoder's DSD rate and channels match the descriptor-
backed DoP plan.

Host regression tests cover acceptance of the exact nested DSD128/352.8 kHz
carrier tuple and rejection of mismatched interface, alternate, endpoint,
carrier rate, channel count, PCM geometry, and non-PCM transport. These tests
do not establish physical DoP playback.

###### DSD source and UAC2 clock diagnostics

At USB session open, `DSD_SOURCE_METADATA` reports the decoder's original
DSD sample rate and channel count from `nativeGetDsdSourceInfo`, alongside
separately labelled prepared playback rate/channels/bits/format. A prepared
PCM rate such as 88.2 kHz must not be mistaken for the original DSD rate.
When the decoder has no DSD source metadata, the event records
`available=false` and the prepared tuple only.

The initial UAC2 capability probe emits one
`UAC2_CLOCK_PROBE_GET_RANGE` event per candidate active Clock Source path.
It includes the Clock Source entity, requested output rate, control-transfer
length, every parsed MIN/MAX/RES triplet, multiplier ratios, the exact
output-rate capability flags for 352800 and 384000 Hz, and the raw response
bytes. A malformed or truncated response is explicitly logged as invalid.
The later authoritative `UAC2_CLOCK_SOURCE_GET_RANGE` event during clock
negotiation continues to record its own response.

These events are observational only. They do not alter GET_RANGE parsing,
rate selection, multiplier arithmetic, SET_CUR/GET_CUR negotiation, or the
transport plan. The 352800/384000 flags are derived by the existing exact
clock-rate selector; a nearest-rate result is not reported as exact support.
Host tests cover diagnostic formatting and distinguish a range ending at
352800 Hz from one extending through 384000 Hz. Hardware capability still
requires a fresh physical-device GET_RANGE capture and must not be inferred
from host tests alone.
###### DSD-to-PCM rate selection

For DSD USB PCM fallback, Flowery treats the descriptor/clock-selected DAC
sample rate as the final transport rate, not as a mandatory decimator rate.

- UAC1 discrete rates and continuous ranges are read from the AudioStreaming
  format descriptors. DSD planning prefers 44.1 kHz when the selected
  alternate supports it; if 44.1 kHz is unavailable, the descriptor planner
  may select another supported rate such as 48 kHz.
- UAC2/UAC3 AudioStreaming descriptors do not carry the PCM sample-rate list.
  Flowery probes the active Clock Source GET_RANGE ranges, including selector
  and multiplier topology, then rebuilds the transport plan at the nearest
  confirmed output rate. With a 44.1 kHz preference, a supported 44.1 kHz rate
  wins over 48 kHz; a 48 kHz-only clock path is replanned at 48 kHz.
- The DSD decimator is constrained by the selected USB target rate. For
  DSD64/128/256, the decimator can produce 44.1 kHz directly. When the DAC
  target is 48 kHz, Flowery performs 44.1 -> 48 kHz PCM conversion using the
  shared stateful 64-tap windowed-sinc resampler.
- The decimator output rate, final USB rate, and optional resampler input/output
  rates are recorded in the compatibility plan and
  `USB_DSD_PCM_PLAN` diagnostics.
- Channel count, integer PCM bit depth, subslot geometry, alternate identity,
  endpoint packet capacity, and clock confirmation remain strict gates. A
  resampler does not authorize a descriptor or endpoint mismatch.

Regression coverage includes DSD64/128/256 decimation with a 48 kHz target,
chunk-boundary invariance, EOF filter flushing, and UAC1 planner preference
for 44.1 kHz with a 48 kHz-only fallback. UAC2 clock probing separately tests
discrete GET_RANGE selection and multiplier mapping. Host tests do not replace
physical UAC1/UAC2 DAC validation.

###### USB and Android output integration

The DSD source path is now recognized by the native stream decoder for DSF and
DFF inputs. It keeps a positional file reader so seeks and route reconfiguration
do not disturb the caller's Android document descriptor offset.

- [x] DSD-to-PCM byte producer is connected to the existing bounded USB PCM
      producer queue. It validates the negotiated sample rate, channel count,
      valid bit depth, and subslot width. The DSD decimator chooses the highest
      supported integer-decimation rate not exceeding the USB target. If that
      intermediate rate differs from the negotiated DAC rate, a stateful
      64-tap windowed-sinc PCM sample-rate converter runs before final
      quantization and USB packing. FIR and resampler state persist across
      producer chunks, and both filter tails are flushed at natural EOF.
- [x] The AAudio stream-pump path consumes the same DSD-to-PCM byte producer.
      AAudio is fed ordinary integer PCM, never raw DSD or DoP.
- [x] Seek rebuilds the DSD reader and decimator from the file start, then
      advances to the requested presentation time. Route changes preserve the
      source DSD sample position rather than reusing output-rate frame counts.
- [x] Pause/resume leaves the decoder and decimator state resident; EOF drains
      the decimator's FIR tail before reporting end-of-stream.
- [x] Direct-USB DoP and UAC3 Native DSD byte producers are connected to the
      existing bounded isochronous USB queue. They use the negotiated transport
      clock, endpoint packet size, channel count, and subslot width.
- [x] Native DSD auto-selection requires the distinct UAC3 Type I DSD bit D5,
      8-byte/64-bit slots, a complete Clock Source path, and either an explicit
      feedback endpoint or a synchronous/adaptive alternate. Unsupported
      implicit-feedback alternates are rejected. The session performs Clock
      Source GET_RANGE/SET_CUR/GET_CUR negotiation at DSD/64 before start.
- [x] DoP uses a PCM Type I alternate at exactly DSD/16, with 24 valid bits and
      3- or 4-byte subslots, supported feedback, and no conversion. Explicit DoP
      selection remains available. Auto selects DoP after Native DSD capability
      detection fails for DSD64/DSD128; no separate authorization switch is needed.
      Unsupported or rejected DoP candidates fall back to PCM (including DSD256).
- [x] Add a deny-by-default UAC2 Native DSD profile resolver keyed by VID/PID,
      interface, and alternate setting. It validates the exact RAW_DATA descriptor
      tuple, channel/subslot/bit geometry, packing metadata, endpoint, and negotiated
      transport clock. The production registry intentionally contains no device
      entries until a physical DAC has been identified and independently validated.
- [x] Connect UAC2 profile lookup to the production Native DSD planner and
      pass the connected Android USB VID/PID through JNI. The planner resolves
      exact RAW_DATA interface/alternate identity and descriptor geometry; the
      UAC2 Clock Source is still verified at playback start by the existing
      GET_RANGE/SET_CUR/GET_CUR transaction.
- [x] Implement the profile-selected UAC2 byte serializer in the bounded
      DSD USB producer. It applies profile packing and bit order, carries
      incomplete subslot groups across producer chunks, and rejects truncated
      subslots at EOF. Host tests cover the serializer and StreamDecoder path,
      including pause/resume state retention, seek geometry, and EOF drain.
- [x] Wire schema-v2 metadata through the Android USB session and JNI start
      boundary. Android rechecks device identity and raw descriptors before
      clock negotiation; JNI revalidates VID/PID, descriptor endpoint/packet/
      interval, feedback association, transport geometry, and exact profile.
      The metadata clock path must equal the path used for GET_RANGE/GET_CUR/
      SET_CUR negotiation.
- [x] Route UAC2 Native DSD through the profile-selected transport serializer
      using a separate internal transport discriminator. Native worker startup
      waits for producer/serializer and transfer-ring validation. Startup errors
      drain any submitted transfers before returning to the clock rollback
      transaction.
- [x] Make Auto PCM fallback conditional on a recoverable startup failure.
      Fatal clock rollback failure never falls through to PCM.
- [ ] Populate and validate a real device-specific UAC2 Native DSD profile.
      UAC2 RAW_DATA alone does not define DSD word packing, bit order, or clock
      ratio.
- [ ] Qualify Native DSD on real UAC2/UAC3 hardware; no physical Native DSD
      DAC test is claimed by host CI or the current physical test matrix.
- [ ] Extend DoP hardware qualification beyond the limited Auto DoP functional
      PASS recorded for the JA11; explicitly selected DoP128 and additional
      DAC/rate combinations still require their own clock and playback evidence.
      Existing USB Direct UAC2 PCM results do not validate Native DSD.

See [UAC2 Native DSD Android integration](ARCHITECTURE.md#uac2-native-dsd-android-integration) for the
Android session contract, clock-path binding, startup/rollback behavior, and
synthetic test coverage.

UAC3 Native DSD is selected only from the distinct Type I DSD format bit D5,
with 8-byte/64-bit subslots and a verified Clock Source rate at DSD rate / 64.
UAC3 RAW_DATA bit D6 is a different format and is not treated as DSD. DoP
remains PCM Type I on the wire and is selected by Auto's fallback policy or
explicit DoP mode only when the negotiated clock equals DSD rate / 16. Settings
exposes Auto, Native, DoP, and PCM modes. Auto prefers validated UAC3 Native
DSD or an explicitly profile-authorized UAC2 Native DSD path. Because the
production UAC2 profile registry is empty, current Auto selection cannot
activate UAC2 Native DSD. If a Native DSD descriptor/profile plan is valid but
recoverable Clock Source negotiation or producer startup fails, Auto mode
closes that session, restores the source position, and retries through the USB
PCM producer. A fatal clock rollback failure blocks fallback. DSD-to-PCM USB
fallback requires a valid decimator rate no higher than the negotiated output
rate. When the rates differ, the stateful windowed-sinc PCM stage converts the
decimator output to the exact USB rate before packing; unsupported
channel/precision/descriptor/endpoint tuples still fail closed.

###### Current implementation status

- [x] Pin `dsd-pcm` 0.1.0.
- [x] Add streaming DSF/DFF reader dependency `dsd-file` 0.1.0.
- [x] Normalize DSF and DFF chunks through the upstream reader contract.
- [x] Keep DST frames explicitly typed and separate from raw DSD.
- [x] Add regression fixtures for DSF bit-order normalization, DFF byte ordering,
      DST frame identification, and malformed/truncated headers.
- [x] Add bounded DST frame decoder with exact output sizing and error clearing.
- [x] Test plain frame decode, short-frame silence padding, malformed/truncated
      frames, unsupported segmented frames, and invalid stream configuration.
- [x] Implement DSDIFF 1.5 DSTC CRC calculation and four-byte verification.
- [x] Test deterministic CRC, frame corruption, CRC corruption, and malformed CRC lengths.
- [x] Parse and associate each optional DSTC chunk with its immediately preceding
      DSTF frame; accept CRCs omitted on any individual frame and reject malformed,
      duplicate, out-of-order, truncated, and excess chunks.
- [x] Test valid and corrupted file-level DSTC values after decoding the matching
      frame, plus files with no optional CRC chunks.
- [x] Route DSF/DFF source chunks into Native DSD and DoP USB output.
- [x] Route DSD-to-PCM output into USB PCM and AAudio.
- [x] Add UAC2 Native DSD profile infrastructure and connect exact VID/PID plus descriptor lookup to the production planner; keep the production registry empty until real hardware evidence establishes a safe packing contract.
- [x] Integrate and test seeking, pause/resume state retention, EOF drain, and
      route changes across Native DSD, DoP, and PCM output; UAC2 serializer and
      decoder-path behavior are covered with synthetic validated profiles.
- [x] Complete UAC2 schema-v2 Android session-to-native transport integration,
      including descriptor/identity revalidation, clock-path binding, profile
      serializer selection, startup synchronization, and safe rollback/fallback.
- [x] Add the strict UAC2 Native DSD profile qualification manifest schema
      and Rust validator. It rejects unknown fields, oversized input, invalid
      descriptor digests, unsupported packing/bit-order values, incomplete
      evidence references, and bench-only qualification status. Resolution
      compares the manifest digest with the caller-supplied digest of the live
      raw descriptor snapshot before delegating to the descriptor/clock resolver.
      This is qualification infrastructure only: it is not connected to the
      production planner, does not itself verify the evidence artifacts, and
      does not populate the production profile registry.
- [ ] Run physical DAC verification for Native DSD and DoP, including a real
      device-specific UAC2 profile before enabling any UAC2 Native DSD device.


###### Automatic DoP selection regression contract

Auto first evaluates the Native DSD descriptor/profile plan. If Native is not
available, it evaluates DoP only for original DSD64 (2.8224 MHz) or DSD128
(5.6448 MHz) sources. No separate persisted DoP authorization toggle is used:
choosing Auto enables this ordered fallback policy, while the DoP planner still
requires the exact descriptor-backed DSD/16 PCM24 tuple and clock topology.
The same planner and tuple validation are shared with manual DoP selection.
A rejected or unavailable Auto DoP candidate falls back to the exact DSD-to-PCM
decimator path. DSD256 and other unsupported rates are not sent to the DoP
planner. Manual Native and DoP modes remain fail-closed and never silently
change transport. Unit tests cover source-rate eligibility and the
Native/DoP/PCM priority matrix. A limited physical Auto DoP functional PASS is
recorded for the JA11 in `PHYSICAL_DEVICE_TESTING.md` (DSD phase D2–D3);
explicit/manual DoP128 and other DAC/rate combinations remain separate
hardware qualification.


###### USB Feature Unit volume and bit-preserving transports

Descriptor capability and runtime availability are separate states. The USB
Audio Feature Unit parser continues to identify readable/writable playback
volume controls from the DAC descriptors regardless of whether the selected
transport is PCM, DoP, or Native DSD. A DSD transport does not erase the
detected capability.

For PCM transports, the session may read the Feature Unit and, when writable,
apply conservative startup attenuation before isochronous streaming. The
normal GET_CUR/SET_CUR volume interface is available while PCM is active.

For DoP and Native DSD transports (internal data formats 4, 5, and 6),
Feature Unit GET_CUR/SET_CUR operations are intentionally unavailable. This is
a fail-safe policy: ordinary digital volume changes are not assumed to be
transparent to Native DSD payloads or DoP marker/payload bits. The UI reports
the descriptor capability as detected while clearly showing that volume is
temporarily unavailable during bit-preserving DSD playback. It disables the
volume controls without reporting that the DAC lacks hardware volume.

When playback returns to PCM, the new PCM session prepares the Feature Unit
again, reads the current range/value, and restores the normal controls. No
volume control transfer is issued by the DoP/Native DSD playback session.
Regression tests cover the transport availability policy for PCM, UAC3 Native
DSD, DoP, and UAC2 Native DSD.

For writable PCM volume changes, diagnostics emit a structured audit sequence:
- `USB_VOLUME_SET_BEGIN`: channel, previous value, and requested target in
  signed 1/256 dB units.
- `USB_VOLUME_CONTROL_TRANSFER op=SET_CUR_chN`: raw request details and
  transfer length/payload.
- `USB_VOLUME_SET_VERIFY`: requested target, transfer result, GET_CUR
  readback, and an explicit `verified=true|false` result.
- `USB_VOLUME_SET`: final per-channel before-to-after summary and overall
  verification status.
- If a write fails after a possible partial update,
  `USB_VOLUME_ROLLBACK_BEGIN` and `USB_VOLUME_ROLLBACK_VERIFY` record the
  restore target and its GET_CUR verification.

These audit records are emitted only by the active PCM volume-control path;
they do not enable or introduce volume requests during DoP/Native DSD.
Physical validation should confirm PCM -> DoP -> PCM transitions on a real DAC,
inspect the absence of volume transfers during DSD, and verify a real PCM
SET_CUR/readback sequence in the log.


###### Physical DSD-to-PCM fallback — 2026-12-16

A new UAC1 physical capture in [flowery.log](https://github.com/Waizusora/log/blob/main/flowery.log)
covers a stereo DSD128 source at 5,644,800 Hz. The descriptor snapshot identifies
VID:PID `0x001F:0x0B23` and exposes a 24-bit PCM alternate with discrete
44,100 Hz and 48,000 Hz rates.

The observed Auto selection was PCM because the source was not eligible for
Native DSD and DoP was not available. The PCM planner selected 44,100 Hz;
the DSD decimator also produced 44,100 Hz, so no subsequent PCM resampling
was required. UAC1 SET_CUR and GET_CUR both confirmed 44,100 Hz. Playback
reached natural EOF with 11,775 completed transfers, 4,154,220 played frames,
matching expected/actual byte counts, and zero transfer errors, packet errors,
zero-padded frames, or ring-dry events. This is a physical DSD128-to-PCM
fallback PASS for the 44.1 kHz path only; it is not DoP or Native DSD.

The capture's generic decoder tuple reports a prepared PCM rate of 88,200 Hz.
That is not the original DSD rate and is not the negotiated USB output rate.
Diagnostics now label this tuple `preparedRateHz`, the selected USB tuple
`outputRateHz`, and the DSD USB transport rate separately. The original DSD
rate remains available from `DSD_SOURCE_METADATA.originalDsdRateHz`.

The 48 kHz conversion path remains a separate test requirement. When the DAC
only offers 48,000 Hz, the expected pipeline is DSD decimation to 44,100 Hz
followed by the stateful 44,100 -> 48,000 Hz PCM resampler. A host regression
test does not replace a physical 48 kHz run; capture the final negotiated clock,
resampler input/output rates, and clean natural-EOF transfer summary before
marking that path physically validated.

###### Rate preference for USB DSD-to-PCM

DSD-to-PCM USB rate selection prefers 88.2 kHz when the DAC advertises it, then 44.1 kHz, then 48 kHz.




---

## Migrated source: `docs/GAPLESS_PLAYBACK.md`

##### Gapless Playback — implementation contract

###### Non-negotiable PCM behavior

Gapless playback must not modify decoded PCM samples. No resampling, gain,
normalization, dithering, bit-depth conversion, channel remixing, or inserted
silence may be introduced by the transition layer. USB Direct bit-perfect remains
a separate path and must retain the existing sample-preservation contract.

###### Transition classes

The native transition planner classifies two adjacent track formats:

- **Reuse output**: route, sample rate, channel count, valid bit depth, and decoded
  sample representation are identical. The existing output session can remain
  open while the next decoder is attached to the producer queue.
- **Reconfigure output**: AAudio or USB DSP remains selected but the PCM contract
  changes. The old stream must be drained before reconfiguration. This is not
  sample-continuous and must not be reported as seamless gapless.
- **Renegotiate USB clock**: USB Direct remains selected but its PCM contract
  changes. The USB interface/alternate setting and UAC clock path must be
  revalidated for the next track. Do not reuse the old negotiated clock blindly.
- **Reopen route**: the output route itself changes and the route owner must
  release/reopen the output session.

###### Pipeline requirements for the next implementation phase

1. Keep one output session alive across adjacent tracks with identical PCM
   signatures; swap decoder/producer ownership at the queue boundary.
2. Decode and prebuffer the next track before the current track reaches EOF.
3. Publish the next track's metadata independently from the output-session
   lifetime; do not stop/recreate the output merely to update metadata.
4. Treat CUE segment boundaries as track boundaries, but preserve the exact
   segment start/end frame accounting.
5. If the next track changes sample rate, channel layout, bit depth, or sample
   representation, drain the current queue and perform the transition classified
   above. A DAC clock/interface renegotiation may necessarily create a short
   interruption; do not call it gapless.
6. EOF is not equivalent to an empty queue. The output must continue consuming
   already queued frames until the producer explicitly marks the boundary.
7. Cancellation, seek, pause, route changes, repeat-one, shuffle, and service
   recovery must invalidate stale prefetch work by generation/epoch.


###### Queue-boundary state machine

The native `GaplessBoundary` contract distinguishes decoder EOF from queue EOF:

- `TrackEof` moves the current generation to `AwaitingNext`; it must not finish playback or tear down the output.
- `NextTrackReady` returns either `AttachNextTrack` for an identical PCM signature or `ReconfigureOutput` for a changed route/format contract.
- `QueueEof` is the only event that finishes the queue.
- Events from an older playback generation are ignored. Cancellation makes later events for that generation inert.

The state machine remains a pure, unit-tested contract. Runtime AAudio handoff currently uses the dedicated output-owner and scheduler lifecycle APIs described below; this state machine is not itself the runtime coordinator.


###### Prepared decoder ownership foundation

The Android layer now has a `PreparedPlaybackSlot` ownership primitive for a
single prefetched decoder/session resource bundle. It is generation- and URI-keyed,
transfers ownership exactly once, closes replaced or stale resources, and can be
invalidated on seek/skip/route changes. Unit tests cover stale publication,
generation replacement, one-shot transfer, mismatched keys, and cleanup.

The ownership primitive is integrated into `PlaybackService` and `FloweryPlayer`: the service prepares the next decoder/session asynchronously, then transfers a matching URI/CUE bundle to the player. Output retention and native producer handoff are implemented separately below.

An output-device transition is an intentional discontinuity, not a gapless boundary. The service invalidates any decoder/session prefetched for the previous route, reopens the current track at position zero in a paused state, and waits for explicit user resume. Resume starts a fresh playback generation and schedules next-track prefetch again. The regression test `outputRouteInvalidationDiscardsOldPrefetchAndResumeCanPrepareNextTrackAgain` protects the stale-resource disposal and re-arming behavior. Gapless continuity is evaluated only for subsequent queue boundaries on the newly selected output; it is not promised across the route transition itself.

###### Current scope

The native transition planner, generation-safe prefetch, prepared-resource consumption, persistent AAudio output ownership, and early-boundary producer handoff are implemented. Silence-free continuity is not yet instrumentally certified. The PASS entries in `PHYSICAL_DEVICE_TESTING.md` are tester-reported functional listening results; they do not prove sample-perfect continuity or independently qualify every same-signature AAudio handoff. Physical-device event correlation or loopback validation remains necessary, and changed PCM signatures still require an explicit drain/reopen transition.

##### Same-signature AAudio producer handoff primitive

A native handoff operation now advances the producer epoch while preserving the
existing SPSC ring, queued PCM tail, played-frame counter, and AAudio callback.
It validates the PCM tuple and actual output device/sharing identity. Old
producer writes become stale; the next producer can use the same ring without
replacing its consumer endpoint. The queue output owner now calls this attach
operation instead of resetting the ring.

This primitive is not sufficient by itself for gapless playback. The previous
producer is stopped with its session, track EOF is distinct from queue EOF, and
the next producer is attached to the retained ring under a new epoch. Early
boundary notification and a bounded prebuffer barrier reduce the handoff race;
device-level continuity still requires physical validation.


##### Prepared resource bundle

A prepared decoder/session is represented by `PreparedPlaybackResources`. It
owns the native session handle, decoder handle, and SAF source descriptor as one
transferable unit. Teardown is idempotent and follows dependency order: native
session, decoder, then source descriptor. Each teardown step is attempted even
if an earlier native release fails. Unit tests cover ordering, idempotence, and
best-effort cleanup.

The wrapper is now used by the service's prefetch slot and can be transferred
to `FloweryPlayer`. Output lifetime and producer handoff remain separate
implementation work.


The preparation factory opens the SAF descriptor, creates the native decoder,
primes decoder metadata, creates a native playback session in Prepared phase,
and returns all handles in the owned bundle. Failure at any preparation step
releases every resource already acquired. The factory does not start AAudio or
USB output workers. The generation-keyed slot now publishes and transfers this
bundle to `FloweryPlayer`; if no matching prepared bundle is ready, the player
falls back to its normal open path.

###### Playback prefetch coordinator foundation

Android now has a generation-scoped `PlaybackPrefetchCoordinator<T>` around `PreparedPlaybackSlot<T>`. It schedules one preparation task away from the playback/output thread, accepts results only for the current playback generation and latest prefetch request, and disposes resources produced by superseded or invalidated work. A successful `take(generation, key)` transfers ownership exactly once; closing the coordinator disposes any resource that was never claimed.

Unit tests cover successful ownership transfer, generation invalidation, rejection of stale-generation requests, cleanup on close, and preparation failure. `PlaybackService` now selects the matching prepared URI/CUE resource from the previous generation before advancing the coordinator generation, then passes ownership to `FloweryPlayer`. This removes duplicate decoder/session preparation when prefetch has completed. Persistent AAudio output ownership and producer handoff are implemented in the later sections below; this prefetch stage alone does not prove gapless continuity.

Prefetch preparation failures are reported through an optional callback only while the request is still current. Failures from superseded generations are suppressed, and a failed preparation never publishes a partial resource. Cancellation and thread interruption are treated as normal invalidation rather than user-visible decoder errors.

###### Native queue lookahead

The native playback queue now exposes a non-advancing next-index peek. In shuffle mode, the selected candidate is cached so repeated prefetch checks and the eventual NEXT or natural COMPLETION transition consume the same candidate rather than drawing a different random item. Queue selection, repeat-mode changes, and shuffle changes invalidate the cached candidate. Repeat-One keeps its existing natural-completion behavior (replay current item); peeking does not change that behavior. A queue with no next item returns -1 and is not prefetched.

The queue lookahead is consumed by service-side prefetch scheduling. The selected next URI/CUE key is prepared asynchronously and its resource bundle is transferred to the next player generation when it matches.

###### Service-side decoder prefetch wiring

`PlaybackService` now starts preparation for the native queue's peeked next item when a playback generation is started. It captures the target URI and CUE segment identity, opens and primes a decoder/session on the dedicated prefetch executor, and leaves the prepared resource owned by the generation-scoped slot. Stop, service destruction, output-route changes, and generation replacement cancel or dispose pending/unclaimed resources. Repeat/shuffle changes refresh the selected candidate; clearing a candidate does not invalidate the active generation.

This wiring takes a prepared resource only when its generation and URI/CUE key match the selected queue item. The resource is passed to `FloweryPlayer`, which starts the already-prepared native session and closes the owned session, decoder, and source descriptor together after playback. If the slot is empty, stale, or keyed to another item, the player uses its normal open path. For identical AAudio PCM/device signatures, the existing output is retained and reused; other routes or changed signatures follow their explicit transition path.

###### Prefetched resource consumption in FloweryPlayer

`PlaybackService` now consumes the next-track prefetch by matching the exact URI
and CUE segment key against the previous playback generation. It takes the
resource before starting the new generation, because generation replacement
disposes anything that remains unclaimed in the slot. The resource is then handed
to `FloweryPlayer`; stale requests, audio-focus rejection, call interruption,
and asynchronous metadata cancellation close an unclaimed bundle.

`FloweryPlayer` accepts an optional `PreparedPlaybackResources` bundle. When
present, it reuses the already-created decoder and Prepared native session,
skips reopening the SAF descriptor and recreating decoder/session state, and
starts the prepared session. Its `finally` path delegates teardown to the bundle,
which releases the native session, decoder, and descriptor exactly once. If no
matching prefetch is available, the existing open-and-prepare path remains the
fallback.

This is runtime consumption of prefetched resources, but it does not by itself
guarantee gapless playback. For matching AAudio signatures, persistent output
ownership and producer handoff are implemented in the later sections below.
USB Direct continues to use its independent per-track libusb session. Physical
continuity and underrun validation remain required.

##### Early AAudio track-boundary notification

The native output scheduler now publishes status `3` when the decoder reaches track EOF while buffered PCM remains. This status is non-terminal: the scheduler continues draining the current ring and eventually publishes status `1` when the track is fully drained. Single-track playback ignores status `3` and waits for normal completion. When the queue has a next item, `FloweryPlayer` may exit its current track worker on status `3`, retain the output lease, and let the service begin preparing/attaching the next track while the old PCM tail is still being consumed.

This reduces the handoff delay by the remaining ring-drain interval. It does not guarantee gapless output: service scheduling, metadata work, decoder attachment, and producer refill must all finish before the ring empties. Runtime underrun counters and boundary continuity tests are still required. USB Direct is unchanged.

###### FloweryPlayer persistent AAudio output integration

`FloweryPlayer` now owns an `AAudioQueueOutputOwner` for the active queue. At
normal track completion, it retains the open AAudio device stream only when the
service reports a next queue item. The native session is then closed while the
native persistence lease keeps the AAudio stream and SPSC output ring alive.

When the next track starts, the player compares its requested sample rate,
channel count, sample format, device ID, and sharing mode with the retained
output. An exact match advances the native producer epoch and reuses the
existing stream/ring; the next segmented decoder pump is attached to that
producer before the output scheduler is restarted. A mismatch, failed attach,
route change, queue end, or explicit stop closes the retained output and uses
the normal output-open path.

This is persistent output reuse with an early non-terminal track-boundary signal. When the decoder reaches EOF while PCM remains, the scheduler reports the boundary before the ring drains; the service can start the next player while the callback continues consuming the old tail. The next producer attaches under a new epoch and prebuffers before the scheduler restarts. A dispatch or decode delay can still exhaust the tail, so queued-duration telemetry and physical continuity validation remain necessary. USB Direct remains on its independent libusb lifecycle and is not affected.

###### Persistent output lifetime contract

The native gapless module now models output lifetime separately from decoder lifetime. A track EOF detaches the current producer but keeps the output open. A same-signature next track attaches a new producer epoch without reopening output. A changed PCM signature requires an explicit reconfiguration completion before the next producer is considered attached. Only queue EOF or cancellation closes the output; stale generations cannot attach or close it.

The AAudio lifecycle is now wired to the persistent output ring and scheduler: track EOF detaches the producer without setting queue EOF, and a matching next track attaches a fresh producer epoch. USB Direct remains independent and is not covered by this AAudio handoff implementation.

###### AAudio scheduler teardown separation

The AAudio output scheduler no longer calls `Engine::stop()` when its decoder session reaches the completed phase. Track EOF reports a non-terminal boundary and does not set queue EOF, so the callback remains alive while the current ring tail is consumed. Queue EOF or explicit cancellation remains terminal. This separates output lifetime from decoder-session lifetime; it does not alone guarantee that the next producer arrives before the tail drains.

`FloweryPlayer` now retains the output lease for queued playback and reuses the stream/ring for a matching PCM/device signature. This preserves the callback and queued tail across session teardown. It is still not gapless by itself: the next producer must be attached before the tail drains.

###### AAudio persistent-output lease and ring handoff API

The native AAudio layer now exposes two queue-owner APIs through `NativeAudio`:

- `nativeSetOutputPersistence(true)` establishes an explicit lease. Closing a completed decoder session then stops/joins its session scheduler and decoder worker but retains the opened AAudio stream and output allocation. Cancellation/failure and `nativeStopOutput()` still revoke the lease and close output.
- `nativePrepareStreamOutputForNextTrack()` requires that lease and a stopped/open/paused stream. It replaces the SPSC ring endpoints, resets per-track output position and EOF/error state, and leaves the same AAudio stream object available for the next producer. It rejects a running callback rather than mutating a live SPSC consumer.

The scheduler can now request start from AAudio's STOPPED state after the next producer has filled the ring to its low-watermark. This is required because the callback returns its normal stop signal after draining a track EOF.

`FloweryPlayer` now calls the producer-attach API for a retained output only after exact PCM/device signature matching. The ring and already queued PCM are preserved. A mismatch releases the retained output and follows the ordinary output-open path; this does not attempt an in-place format change.

##### PCM signature guard for AAudio handoff

The next-track ring reset now takes the expected sample rate, channel count, and AAudio output format. Native code validates all three against the currently opened stream before replacing either SPSC endpoint. A mismatch returns an explicit invalid-format result and leaves the existing ring untouched; the caller must use the output reconfiguration path instead. Unit tests cover sample-rate, channel-count, and sample-format mismatches.

This prevents a future queue owner from accidentally treating a different PCM signature as a same-format continuation. `FloweryPlayer` invokes the handoff API after a compatible next decoder has been prepared. This is a same-signature producer handoff foundation; continuity is not yet verified.

##### AAudio producer epoch isolation

Each opened AAudio output ring now owns a monotonically advancing producer epoch. A segmented decode worker captures the epoch when it starts. Queue-budget reads, PCM writes, and all track-EOF signals are accepted only while that epoch still owns the ring.

Replacing the ring for a same-signature next track advances the epoch before a new producer starts. Stale workers detect the mismatch and exit; a late PCM chunk or EOF notification from an older track is rejected and cannot contaminate or prematurely finish the next track's ring. Closing output also invalidates the previous epoch.

This is the native race-safety foundation used by the Kotlin queue owner: retained output attachment advances the producer epoch, and stale workers cannot write into or finish the next track's ring.

##### AAudio output identity guard

The persistent same-format handoff API now also requires the expected AAudio device ID and sharing mode. Native code reads both values from the still-open stream and rejects a handoff if either differs. This prevents a queue owner from reusing an output opened for another Android device or silently changing between EXCLUSIVE and SHARED operation.

The identity guard is in addition to the existing sample-rate, channel-count, and output-format checks. Tests cover matching identity, device mismatch, sharing-mode mismatch, invalid sharing mode, and invalid expected device ID. `FloweryPlayer` now uses this identity guard before reusing a retained output.

##### Kotlin queue-level AAudio lease coordinator

`AAudioQueueOutputOwner` now models the queue's ownership of an already-open AAudio stream. It adopts the opened output signature, enables the native persistence lease at a track boundary, advances the producer epoch without replacing the ring only for an identical sample-rate/channel/format/device-ID/sharing-mode signature, and confirms producer attachment as a separate transition. A native attach failure leaves the owner retained but not prepared; a PCM or device mismatch does not touch the ring and must be handled by an explicit output reconfiguration path. Queue completion or cancellation revokes persistence and stops output exactly once.

Unit tests use a fake native bridge to cover same-signature handoff, PCM/device/sharing mismatches, native attach failure, duplicate adoption, and idempotent close. `FloweryPlayer` now uses this coordinator to retain and reuse a compatible AAudio output across sessions. Runtime gapless remains unverified until the early boundary signal results in a new producer being attached and refilling the ring before its tail drains. The player now records AAudio pipeline snapshots at both the early boundary and drained boundary, including callback underruns, AAudio XRun count, queued frames, ring capacity, stream buffer size/capacity, actual stream rate, device, sharing mode, format, and channel count. Compare the two snapshots for the same physical transition: an underrun or XRun increase, or queued frames reaching zero before the next producer is attached, indicates a continuity failure. These counters are cumulative for the lifetime of the current output and must be compared as deltas; a zero delta alone is not proof of sample-perfect continuity.

##### Queue EOF cleanup

`PlaybackService.finishQueuePlayback()` now invalidates the generation-scoped prefetch coordinator before stopping the player. A prepared decoder/session that was waiting for a next track is therefore closed when the queue actually ends, rather than remaining held by a queue that has no successor. Explicit stop and service destruction continue to invalidate/close the same coordinator.


##### Track EOF versus queue EOF

The AAudio streaming producer signals **track EOF** independently from
**queue/output EOF**. At track EOF, the producer becomes inactive but the
callback remains alive and drains queued PCM. The scheduler now publishes
status `3` as soon as it observes track EOF while buffered PCM remains; this is
non-terminal and remains visible until the scheduler publishes status `4`
after the tail drains. Status `1` remains ordinary terminal completion when no
early boundary was observed. Queue EOF remains terminal and is still the
condition that lets the callback stop after draining.

When the queue has a successor, `FloweryPlayer` exits its current worker on
status `3`, retains the output lease, and notifies the service while the PCM
tail is still being consumed. Without a successor it waits for terminal
completion. This moves queue advancement earlier, but service dispatch,
metadata work, decoder setup, and producer refill can still exceed the
remaining buffered duration. Silence-free continuity is not yet verified.

##### AAudio producer handoff telemetry

The player now emits three additional snapshots for same-signature queue reuse:

- `AAUDIO_NEXT_PRODUCER_ATTACH_COMPLETE`: after the native producer epoch is attached, before the next decode pump starts.
- `AAUDIO_NEXT_PRODUCER_PUMP_STARTED`: after the segmented decode pump starts and the queue owner confirms the producer handoff.
- `AAUDIO_NEXT_PRODUCER_SCHEDULER_STARTED`: after the output scheduler is restarted for the next track.

Each record includes the same output diagnostics as the boundary snapshots, including queued frames, callback underruns, XRun count, output format, stream rate, and device identity. For physical validation, correlate these records by playback generation with `AAUDIO_EARLY_TRACK_BOUNDARY` and `AAUDIO_TRACK_BOUNDARY_DRAINED`. The attach and pump records are lifecycle timestamps, not proof that a minimum PCM prebuffer has already accumulated. A valid continuity result still requires queued PCM to remain nonzero across the handoff, no underrun/XRun increase, and listening or captured-loopback verification on a physical Android device.

The AAudio owner tests also cover a thrown exception from the native attach bridge, persistence-enable failure, persistence-revoke failure, and cleanup after producer startup failure. A failed attach must not advance the owner to PREPARED; cleanup must stop the output and clear the owner state even if lease revocation reports an error.

Handoff-stage records now also report cumulative-counter deltas against the early-boundary snapshot: `callbackUnderrunDelta` and `xrunDelta`, plus the current handoff queue depth and duration. Counter resets/decreases are reported as `UNKNOWN`; they are not treated as a clean result. `NO_COUNTER_INCREASE` is only an observation, not proof of continuity, and `QUEUE_EMPTY` marks an empty queue at the sampled handoff stage. The comparison is valid only for the same retained AAudio output generation chain.

The explicit physical-device procedure, including same-signature repetition, changed-signature reopen cases, logcat capture, and acceptance criteria, is maintained in [gapless physical-device validation](PHYSICAL_DEVICE_TESTING.md#gapless-physical-device-validation). AAudio now emits `AAUDIO_OUTPUT_SIGNATURE_READY` after adopting or reusing the output so the actual rate, format, channels, device ID, and sharing mode can be checked against the requested transition.

##### Cross-boundary PCM callback tests

Native tests now enqueue the next track's PCM before the output callback consumes the previous track's tail. A single callback request spans the boundary and must receive the old track bytes followed immediately by the next track bytes, with exact byte ordering. The test matrix covers short and longer prebuffer combinations (1, 2, and 8 frames per side), in addition to the two-frame handoff case.

These tests verify ring preservation and callback ordering when the next PCM is already available. They do not simulate Android decoder startup latency, AAudio scheduling jitter, or a real device callback racing with the next producer. They therefore do not prove that Flowery can always deliver the next PCM before the old tail drains. Device-level continuity remains a required validation gate.



##### Monotonic handoff latency measurements

The early-boundary event now records a monotonic timestamp. The next generation's attach, prebuffer-ready/timeout, pump-started, and scheduler-started records include elapsed milliseconds from that previous boundary. This allows the actual service dispatch plus producer startup interval to be compared with the old track's `queuedDurationMs` runway. Monotonic time is used rather than wall-clock time, so clock corrections do not distort the measurement. The telemetry is observational: it does not yet adapt the low-watermark or claim a guaranteed no-gap transition.

##### Remaining-tail time budget

AAudio boundary snapshots now include `queuedDurationMs`, calculated from queued output frames and the actual AAudio stream rate. This is the remaining PCM runway available while service dispatch, decoder startup, and next-producer prebuffering complete. Compare the value at `AAUDIO_EARLY_TRACK_BOUNDARY` with the elapsed time to `AAUDIO_NEXT_PRODUCER_SCHEDULER_STARTED` for the same generation. If the measured handoff latency approaches or exceeds the available tail duration, that transition is at risk of underrun. The duration is telemetry, not a continuity guarantee; device callback scheduling and concurrent consumption still affect the result. Invalid rate or frame values are reported as unknown.

##### Next-track prebuffer barrier

When reusing a retained AAudio output, Flowery now starts the next segmented decode worker and waits up to 350 ms for the ring to reach the configured low-watermark (currently 100 ms of PCM at common rates) before restarting the output scheduler. A short track is considered ready when its decoder has reached EOF and its remaining PCM is already queued, even if it cannot reach the full watermark. An empty completed track reports zero queued frames. A timeout is logged as `AAUDIO_NEXT_PRODUCER_PREBUFFER_TIMEOUT`; playback continues through the existing output path, but that handoff is not counted as prebuffer-ready. A producer failure aborts the handoff.

This barrier runs on the playback dispatch worker, not the Android UI thread. The old AAudio callback continues draining the previous track while the next producer fills the shared ring. The barrier reduces the race window but cannot guarantee continuity if decoding takes longer than the previous track's remaining buffered duration. Device-level validation must still correlate queued-frame snapshots and underrun/XRun deltas across the boundary.

##### Boundary tail-budget classification

The early-boundary handler now snapshots the queued PCM duration using the actual AAudio output rate and retains that value for the following same-queue generation. Each attach, prebuffer, pump, and scheduler-stage telemetry record compares its monotonic elapsed handoff time against that boundary-time tail budget and reports `tailBudgetStatus=WITHIN_BUDGET`, `EXCEEDED`, or `UNKNOWN`. Equality is classified as within budget; missing/invalid measurements remain unknown rather than being treated as success. This is a diagnostic classifier only: it does not alter the prebuffer watermark or claim that a callback delivered every sample. The scheduler-start comparison is the most useful stage for determining whether producer startup completed before the originally queued tail budget elapsed.

###### Diagnosing retained-output reuse rejection

`AAUDIO_QUEUE_OUTPUT_REUSE_REJECTED` now includes a structured `reason`, the retained output signature, and the requested next-track signature. A `SIGNATURE_MISMATCH` reason identifies each differing field (sample rate, channels, PCM format, device ID, or sharing mode). `NATIVE_PRODUCER_ATTACH_FAILED` means the signatures matched but the native producer-epoch attach returned an error or threw.

When reviewing a device log:
- A same-signature transition should not be rejected. If it is, inspect the field-level mismatch before changing compatibility rules.
- A different sample rate, channel count, PCM format, device ID, or sharing mode must take the explicit output-reopen path.
- Reuse success must be followed by attach, prebuffer, pump, and scheduler events. A retained stream alone is not proof of a continuous PCM handoff.
- Logs captured from an APK built before this diagnostic change will not contain the new `reason` or signature fields; rebuild and install the branch APK before collecting another trace.
- If signatures match but native attach still fails, `reason` now preserves the native result class: `NATIVE_INVALID_STATE(-895)`, `NATIVE_DEVICE_MISMATCH(-897)`, `NATIVE_PCM_FORMAT_MISMATCH(-898)`, `NATIVE_ATTACH_ERROR(code)`, or `NATIVE_ATTACH_EXCEPTION(...)`. This separates Kotlin-side signature mismatch from native stream-lifecycle or identity rejection.



---

## Migrated source: `docs/LIBRARY_AND_METADATA.md`

##### Library, Metadata, and Lyrics

###### Folder access and scanning

Flowery uses the Android Storage Access Framework (SAF), not MediaStore. Users select folder trees through the system document picker. Configured roots can be enabled, disabled, or removed; only enabled roots are scanned. `LibraryScanner` recursively traverses trees through `DocumentFile` and passes a flat document snapshot to the Rust catalog builder, which deduplicates catalog identities.

Rust owns audio classification, same-directory sidecar matching, playlist parsing and association, root-confined path resolution, virtual-track construction, CUE time-range calculation, and catalog deduplication. Kotlin traverses SAF trees, reads playlist text using the selected charset, and maps Rust catalog URI values back to Android `Uri` models. Rust parses CUE/M3U/M3U8/PLS entries, resolves paths within the selected root, and builds virtual playlist tracks; recognizing an extension is only a discovery filter and does not guarantee that Symphonia can decode the file.


###### Local library index

After a successful scan or refresh, Flowery persists its catalog in the app-private
SQLite database (`files/flowery_music_catalog.db`). The indexed records retain
the original SAF document URI, relative folder path, title, artist, album artist,
album, genre, duration, optional cover-cache path, file size, and last-modified
time. Folder/title, artist, album-artist, album, and genre indexes support
catalog lookups without reopening audio documents.

Existing installations are migrated automatically: the previous
`library_index.json` file is read when the SQLite catalog is empty, and legacy
SharedPreferences `scanned_tracks` data remains a fallback migration source.
The original JSON file is retained; it is not deleted during migration.

The Library screen preserves the existing physical folder names, relative
paths, ordering, counts, and selection behavior. Its folder and track rows use
Compose `LazyColumn`, and the screen does not nest inside the app-wide vertical
scroll container. Opening a physical folder loads Songs from SQLite in
keyset-paginated batches of 50 rows (with one look-ahead row to detect another
page); it does not ask SAF to enumerate the folder again. Folder totals are
read with a SQLite count query; the browser does not create an additional
in-memory grouping of every playable track when a folder is opened. The complete
folder playback queue is queried from SQLite only when playback is requested,
so reaching the end of a screen page does not truncate playback.

Within a selected physical folder, Library exposes virtual Songs, Artists,
Albums, and Genres views. Artist grouping prefers album artist and falls back
to track artist; album grouping includes album artist to avoid combining
same-named albums by different artists. Genre, album, and artist entries are
derived from indexed metadata. Selecting a virtual group displays its tracks
and creates a queue scoped to that group. These virtual views do not replace
or reorder the physical folder list. All successfully parsed CUE, M3U, M3U8, and PLS sources are exposed through
one Library destination named **Playlist**. The destination first lists the
originating playlist filenames with their format and resolved track count;
opening a source shows its virtual tracks with title and artist. CUE tracks are
ordered by INDEX 01 and retain their source-file reference and time range, so
multiple tracks in one FLAC remain separate virtual entries without copying or
splitting the audio. M3U/M3U8 entries retain source order, and PLS entries retain
their numeric FileN order. CUE performer metadata is preferred for CUE track
artist display; otherwise virtual playlist rows use the referenced audio
file's indexed artist metadata. M3U8 is decoded as UTF-8. Only sources that
produce at least one resolved audio entry appear in this list; unresolved
playlist references are currently omitted by catalog construction.

Catalog restore and persistence run on the library I/O executor rather than
blocking the UI thread. Normal folder navigation reads the persisted index
snapshot and does not call `DocumentFile.listFiles()` or reopen each audio
file. SAF is used to:

1. Build or refresh the index (full scan / folder refresh)
2. Open a document for playback
3. Read or write tags and sidecar lyrics

A full or folder refresh still traverses SAF to detect added, removed, or
changed documents. Tracks whose size and last-modified time are unchanged reuse
their indexed metadata. The metadata version marker causes existing catalog
entries to be read once for newly indexed album-artist and genre fields, then
reused on later unchanged scans. Tag Editor writes update the in-memory track
and persisted catalog after the edited tags have been read back and verified.

###### Audio tag editor and album artwork

The tag editor can add, replace, or remove embedded album artwork. ADD opens Android's Storage Access Framework document picker and accepts image files; the image is validated before it is passed to Lofty. Remove clears the embedded album-cover picture when the tag changes are saved. Picture types that the format distinguishes (such as ID3v2 back covers) are preserved; formats such as MP4 use a generic picture type, so their existing generic cover is replaced.

Search uses the album title and album artist (falling back to track artist) to query MusicBrainz releases, then checks Cover Art Archive for a front cover. It downloads the original image URL when available and falls back to the largest published thumbnail. Search requires an internet connection and matching release artwork in those services; it is optional and does not block manual artwork selection. Requests send the album and artist metadata to MusicBrainz, and selected artwork is embedded in the audio file only after the user saves the tag editor.

Artwork is written as the front-cover picture through Lofty alongside the edited text tags. The image must be supported by Lofty and no larger than 25 MiB. The editor downsamples only its preview; it does not reduce the image embedded in the audio file. Tag formats that Lofty cannot write continue to be rejected without modifying the original file. Saving is staged in the app-private cache, copied back to the original SAF document, checked for a complete byte-count match, and verified by reading the updated title, artist, and album tags back from the original document. The editor remains open if any write or verification step fails.

###### Sidecar LRC and synchronized lyrics

The lyrics repository searches the audio file's directory for a matching filename stem, ignoring case. Supported sidecar extensions are `.lrc`, `.srt`, `.vtt`, `.ass`, `.ssa`, `.ttml`, `.sami`, `.smi`, and `.txt`; the first non-empty supported file in the repository's extension order is used. LRC parsing accepts line timestamps in `[minutes:seconds]` form with an optional fractional component, multiple timestamps on one line, and the optional `[offset:...]` metadata value. SRT and WebVTT timing blocks, ASS/SSA Dialogue events, TTML timed paragraphs, and SAMI SYNC blocks are normalized into the same lyric-line model. ASS/SSA event field order is read from the Format declaration when present; style override blocks are removed and line-break escapes are converted. Sidecar text decoding recognizes UTF-8 and UTF-16 byte-order marks, detects common BOM-less UTF-16 layouts, and falls back to Windows-1252 when UTF-8 decoding is invalid.

Enhanced LRC word markers in `<minutes:seconds.fraction>` form are also parsed and retained as per-word timing data. The player uses line timestamps to select and scroll to the active line. For enhanced LRC, it also highlights the currently active word using the parsed word timestamps.

The same lyrics panel displays synchronized lines with playback-position tracking and untimed plain-text lines without timing highlights. Enhanced LRC word timestamps are retained in the lyric model and can drive word-level highlighting where enabled by the player UI. When no lyrics are loaded, it offers the LRCLIB search action. The former `LYRICS LRC` and `Synced Lyric` captions have been removed; they were static UI labels, not controls or detection indicators.

The lyrics panel background uses `MaterialTheme.colorScheme.primaryContainer`, so its rose color follows the active light or dark Soft Rose theme. Album artwork no longer determines the lyrics-panel background.

###### Downloaded and embedded lyrics

The player can search LRCLIB and offers available formats in this priority order: Enhanced Synced Lyrics (`.lrc`, word timestamps), Synced Lyrics (`.lrc`, line timestamps), Plain Lyrics (`.lrc`, no timestamps), and Plain Lyrics (`.txt`, no timestamps). Enhanced LRC is converted from LRCLIB's word-synchronized Lyricsfile YAML (or used directly when the synced field contains enhanced word markers). The line-synced LRC variant is derived from the synced field or from timestamped Lyricsfile lines (including the enhanced version), and plain lyrics can be derived from the Lyricsfile when the separate plain field is absent. The search dialog follows the active Material theme for its surface, controls, search icon, result rows, and format actions.

Every downloaded format is saved beside the audio file with the same filename stem (for example, `Track.flac` becomes `Track.lrc` or `Track.txt`). Choosing another `.lrc` variant replaces the same `Track.lrc` sidecar; `.txt` is stored independently as `Track.txt`. Existing matching sidecars are updated rather than creating duplicates. This requires the selected SAF tree to grant Flowery write access. Folder selection persists read access independently from optional write access; if the provider does not grant write access, saving reports an actionable error.

On playback, Flowery reads embedded lyrics from the audio tags through Lofty. Embedded LRC is parsed as synchronized lyrics, including valid timestamps at 00:00; embedded plain text is parsed as untimed lines. A plain-text `.lrc` is accepted as untimed lyrics when it contains no valid timestamps. If no usable embedded lyrics are present, Flowery loads the matching `.lrc` sidecar, then `.txt`. Legacy app-private lyric downloads remain readable for compatibility. Malformed or empty downloads are rejected before saving. Lyrics are not uploaded by Flowery.

The lyric UI anchors the latest authoritative playback position to Android's monotonic elapsed-realtime clock and interpolates it on display frames while playback is active. Periodic engine position updates re-anchor this clock, while pause, seek, and track changes reset it. Line and word highlighting therefore follow the playback clock smoothly instead of waiting for the 500 ms service broadcast interval.

###### Last-selected track restoration

Flowery persists the identity of the last selected track, including playlist or CUE entry details where applicable. On startup, the application resolves that identity against the restored library index and reloads available audio tags, embedded lyrics, and sidecar lyrics. The player displays the embedded title when present, otherwise the indexed track title, and uses `Unknown artist` when artist metadata is absent. This restores track identity and metadata for display; it does not automatically restart audio playback.

###### Audio tags

The Rust layer uses Lofty 0.26.0 to read and write supported tags. This
release adds DSF and DFF/DSDIFF file and native DFF text-tag support, so the
existing generic `read_from_path` metadata path can inspect those DSD container
tags without routing metadata through the DSD audio decoder. The editor exposes
title, artist, album, album artist, genre, year/date, track number, disc number,
comment, composer, and lyrics. Actual write availability remains governed by
Lofty's per-format `tag_support().is_writable()` check. For reads and edits, Kotlin passes a duplicated SAF file descriptor to Rust rather than copying the complete audio file into a JNI `ByteArray`. Rust stages the descriptor contents in the app-private cache and Lofty reads or updates that staged file. The edited staged file is streamed back to the original SAF document and then removed. The provider must grant write access. Text-tag updates do not decode and re-encode the audio stream.

Tag support varies by format and tag type. Unsupported write combinations and provider write failures must be treated as failed edits. Embedded artwork can be read, added, replaced, and removed through the tag editor, subject to Lofty's format support.

Audio files remain in the selected document provider. Temporary metadata-editing files are stored in the application's private cache; the library does not upload audio files to a remote service.

###### Folder-scoped playback

The Library browser scopes playback to the selected physical folder. The Songs view may display its rows in SQLite-backed pages, but selecting a song passes the complete folder track snapshot to the playback service; pagination never truncates the queue. Selecting an Artist, Album, or Genre virtual group passes only that group's tracks as the queue. Removing one or more configured folder roots removes only their entries from Flowery's configured list and releases the associated persisted SAF permission. It does not delete source folders or audio files.

The Android system folder picker returns one tree URI per selection. Multiple folder roots are supported by repeating the Add folder action; the current picker integration does not provide a single multi-tree selection dialog.

###### SQLite catalog performance diagnostics

The Android instrumentation benchmark `LibraryIndexStoreBenchmarkTest` exercises
10,000, 50,000, and 100,000 regular catalog rows. For each size it records the
time for an atomic full-catalog save, a second full-catalog save after metadata
changes (the current persistence path used to publish a refreshed catalog),
an Artist summary query, and the first 64-row Artist page. It also records the
database and WAL file sizes plus SQLite page-count, page-size, and freelist
metrics.

Benchmark timings are diagnostic log output under the
`FlowerySQLiteBench` tag, not CI pass/fail thresholds. Emulator storage,
Android version, and host load make absolute timing thresholds unsuitable for
a correctness CI job. The benchmark does assert row-count and summary-count
consistency and that the indexed page query returns data. It measures SQLite
catalog persistence and indexed reads; it does not claim to measure SAF tree
enumeration, audio metadata extraction, physical-device latency, or power use.

The current catalog write path already wraps full replacement in one SQLite
transaction, so readers do not observe a partially replaced catalog. It still
performs one `insertWithOnConflict` call per row and rebuilds the entire table
for a scan or folder refresh. The benchmark provides a baseline before changing
that write strategy. Do not introduce incremental upserts, chunk commits, or
WAL tuning solely from emulator timing; any later optimization must preserve
atomic publication, stable-key replacement, CUE/playlist identities, and
recovery after a failed scan.

The instrumentation benchmark writes its measurements to
`sqlite_catalog_benchmark.csv` in the target application's private files
directory. The CI emulator step pulls that file with `run-as` and publishes it
as the `flowery-sqlite-benchmark` workflow artifact at
`app/build/reports/sqlite-benchmark/catalog.csv`. This makes the actual
10k/50k/100k measurements available for review without relying on logcat
capture. A missing or empty report fails the CI step rather than silently
publishing a successful benchmark with no measurements.


##### Lyric-format golden fixtures and CI validation

The enhanced LRC at `app/src/test/resources/lyrics/Idol.lrc` is copied from [Waizusora/log](https://github.com/Waizusora/log/blob/main/Idol.lrc) and is the authoritative golden source. It contains 87 timestamped lines and 597 word markers. Generated sidecars cover every supported sidecar extension: SRT, WebVTT, ASS, SSA, TTML, SAMI (`.sami` and its `.smi` alias), and plain text. Synchronized formats are checked against the LRC line timestamps and visible line text; plain text is checked for exact line content and intentionally has no timing. Enhanced per-word timestamps remain exclusive to LRC because the current normalized parsers for other sidecar formats expose line-level timing only.

Run `python3 scripts/generate_lyrics_fixtures.py --check` to verify that generated fixtures have not drifted from the golden LRC. Android JVM tests parse every synchronized exported format and compare all lines against the expected LRC timeline. A Rust native unit test checks the source LRC itself, including all 597 word markers. Both checks run in the normal CI build.

##### Library scan I/O and playlist input bounds

During SAF scans, directory enumeration iterates the provider-returned
`DocumentFile` array directly instead of copying it into an additional Kotlin
list. Playlist text (CUE, M3U, M3U8, and PLS) is read through
`LibraryTextInputLimits`, which caps each playlist at 4 MiB before charset
decoding and native parsing. This prevents an unexpectedly large or malformed
playlist from causing an unbounded byte-array allocation. A playlist that
exceeds the limit is not passed to the catalog parser; other files and roots
continue through the existing scan flow.

JVM tests cover empty input, input exactly at the configured limit, and
rejection immediately above the limit. The cap applies to playlist text only;
it does not truncate audio documents or change playback decoding.

##### MP-7D performance and audio regression benchmarks

The MP-7D Android instrumentation suite records diagnostic CPU, memory, I/O,
and full-stream PCM decode measurements. It is not a performance pass/fail
threshold: results depend on emulator hardware, process scheduling, filesystem
cache state, and Android runtime warm-up.

LibraryIndexStoreBenchmarkTest measures the complete catalog workload at
10,000, 50,000, and 100,000 tracks. In addition to insert, metadata rewrite,
summary, and first-page timings, it records process CPU time, PSS snapshots,
logical process I/O (rchar/wchar), storage I/O (read_bytes/write_bytes),
and SQLite database/WAL size.

The successful CI emulator run produced this single-run sample:

| Tracks | Insert | Metadata rewrite | CPU time | PSS delta | Database |
|---:|---:|---:|---:|---:|---:|
| 10,000 | 2,483 ms | 10,254 ms | 5,312 ms | -1,553 KiB | 6.56 MB |
| 50,000 | 16,237 ms | 26,813 ms | 27,504 ms | +1,677 KiB | 32.53 MB |
| 100,000 | 29,380 ms | 38,510 ms | 54,039 ms | +7,290 KiB | 65.07 MB |

FloweryAudioBenchmarkTest generates deterministic PCM16 stereo
WAV inputs at 48 kHz for 1, 10, and 30 seconds. Each input is decoded completely
three times through Symphonia into a reusable typed PCM destination buffer,
without opening AAudio or a USB output device. The test verifies exact decoded
frame counts, packet production, sample rate, channels, valid bit depth, actual
PCM representation, duration, and reusable-buffer capacity. It records wall
time, process CPU time, PSS before/after/delta, logical and storage read bytes,
decoded frames/packets, and combined typed-buffer capacity.

Median values from the same emulator run:

| WAV duration | Decoded frames | Median wall time | Median CPU time | Median PSS delta | Typed-buffer capacity |
|---:|---:|---:|---:|---:|---:|
| 1 s | 48,000 | 2 ms | 16 ms | +60 KiB | 6,400 samples |
| 10 s | 480,000 | 7 ms | 12 ms | +19 KiB | 6,400 samples |
| 30 s | 1,440,000 | 28 ms | 23 ms | +16 KiB | 6,400 samples |

PSS values are before/after snapshots, not peak-memory measurements. rchar
and wchar are logical process byte counts; read_bytes and write_bytes reflect
storage I/O and can be zero when data is served from the page cache. Process
counters include the instrumentation process and should be compared only under
equivalent conditions. The first short-file run also includes runtime warm-up,
so medians are more representative than that cold sample.

The historical MP-7 benchmark run used the earlier `flowery-mp7-audio-benchmark` artifact name. The current workflow publishes the audio CSV as `flowery-audio-benchmark` and the catalog CSV as `flowery-sqlite-benchmark`. The measurements above are emulator diagnostics,
not physical-device performance claims. They do not measure USB transport
throughput, DAC behavior, AAudio callback deadline/jitter, or sustained
hardware playback. Those remain part of MP-9 physical validation.

###### MP-8 regression and benchmark validation

MP-8 validates the completed MP-7 changes against the branch CI pipeline. The
successful CI run on 2026-12-18 (workflow run 50331794545, commit
3172e1ee033327d6698ffec5dfa4c2f2c165c7f7) completed all build jobs:

- 501 Rust unit tests passed; 0 failed.
- Android JVM unit tests, Kotlin/JNI declaration checks, native Android target
  compilation, Android ABI/libusb checks, Rust Clippy, APK builds, and Android
  lint completed successfully.
- Android emulator instrumentation completed 24 tests; 0 skipped and 0 failed.
- The benchmark-report collection verified 9 audio-decode rows (three
  durations multiplied by three repetitions) and 3 SQLite catalog rows.
- Debug and release APK assembly completed successfully.

This is a regression/CI result for the tested commit, not a guarantee of
physical USB compatibility. Emulator tests do not validate a real USB host
controller, USB DAC firmware, isochronous transport timing, or analog output.
Compiler warnings remain non-fatal and should be reviewed separately from
test failures.

###### MP-9 physical Android and USB DAC validation

MP-9 must be performed on physical Android hardware with the target USB DAC.
Record the Android device/model, Android version/build, DAC manufacturer/model,
USB bus speed, firmware (if available), cable/adapter, power arrangement, and
the exact Flowery commit/APK under test. Preserve logs and descriptor snapshots
for every failure.

Run the following checks in order:

1. Connect and disconnect the DAC repeatedly. Verify USB permission prompts,
   interface discovery, clean session teardown, and recovery after reconnect.
2. Capture the raw configuration descriptors. Verify the selected AudioControl
   and AudioStreaming interfaces, alternate settings, endpoint addresses,
   endpoint attributes/lengths, and feedback endpoint association.
3. Exercise UAC1 and UAC2 devices separately where available. Verify clock
   source/selector/multiplier topology and that unsupported or malformed
   descriptor graphs are rejected without starting playback.
4. Test each DAC-advertised PCM format, valid bit depth, channel count, and
   sample rate. Confirm that the selected alternate setting and packet sizing
   match the negotiated stream configuration.
5. Test asynchronous feedback operation where the DAC advertises it. Record
   feedback values, underruns/overruns, playback status, and any USB transfer
   errors; verify stable long-duration playback.
6. Exercise start, pause, resume, seek, stop, track change, app backgrounding,
   screen lock/unlock, route changes, unplug during playback, and reconnect.
   Verify that resources are released and playback state remains coherent.
7. Run sustained playback for at least 60 minutes for each representative
   device/format combination. Record dropouts, audible glitches, disconnects,
   CPU/memory observations, and device temperature if available.
8. Repeat after a cold app launch and after Android process recreation. Confirm
   that no stale USB session or descriptor state is reused.

A physical test record is complete only when the device/DAC details, selected
UAC version, descriptors, format/rate/channel matrix, test duration, observed
errors, and pass/fail outcome are attached. Do not mark MP-9 passed based on an
emulator run or a successful build alone. The physical validation remains
pending until these records are collected and reviewed.



---

## Migrated source: `docs/REPLAYGAIN.md`

##### ReplayGain processing contract

Flowery applies ReplayGain to decoded PCM on the Android-managed AAudio playback path. USB Direct deliberately bypasses ReplayGain processing so the decoded samples are not modified before they are sent to the USB audio device.

###### Session lifecycle

ReplayGain settings are process-wide native playback configuration. The application reads the persisted preferences and applies them to the native engine:

- when a prefetched decoder/session is prepared;
- again when a playback worker adopts either a newly opened or prefetched decoder/session.

The second application is intentional. A prepared resource may have been created before a route transition or before the user resumes playback, so the playback owner must refresh the native configuration immediately before adopting it. The normal, non-prefetched decoder path follows the same rule.

An output-device transition restarts the current track at position zero and requires an explicit user resume. The reopened session reapplies the current ReplayGain preferences. A transition to USB Direct still bypasses gain processing; a transition back to AAudio applies the persisted settings again.

Applying preferences during session startup does not change ReplayGain metadata parsing, gain planning, peak limiting, PCM arithmetic, or the USB Direct bit-perfect contract.

###### Regression coverage

- `ReplayGainPreferencesTest` verifies safe preference bounds, forwarding of the selected mode/preamp/clipping configuration, and propagation of native application failures.
- Native `replay_gain` and PCM tests cover metadata planning, track/album selection, preamp, peak prevention, integer/float PCM scaling, saturation, and invalid input handling.

CI tests validate configuration and deterministic processing. They do not replace listening/loopback validation on the target Android device and DAC.



---

## Migrated source: `docs/UAC1_AB13X_CLOCK_CONTROL_AUDIT.md`

##### UAC1 AB13X endpoint clock-control audit

###### Scope

Audit the UAC1 endpoint sampling-frequency control path against the AB13X playback descriptor evidence and USB Audio Class 1.0. This document records Flowery implementation and test evidence only.

###### Descriptor evidence and fixture boundary

The physical AB13X capture identifies VID:PID `001f:0b21`, USB Full-Speed, and UAC1. Its complete raw descriptor set is 239 bytes: an 18-byte device descriptor plus a 221-byte configuration descriptor. The playback alternate is interface 1 / alternate 1, endpoint OUT `0x03`, adaptive synchronization, 384-byte maximum packet, stereo PCM with a 2-byte subslot and 16-bit resolution, and discrete 44,100/48,000 Hz rates. Its class-specific endpoint descriptor advertises Sampling Frequency Control. Interface 2 / alternate 1 is a separate capture path on endpoint IN `0x83`; it is not the playback endpoint and must not be used for the rate request.

The capture is preserved as `native/tests/fixtures/uac1_dac_001f_0b21.hex`. The existing `native/tests/fixtures/uac1_dac_001f_0b23.hex` remains the separate AB17X fixture. The two devices must not be conflated.

###### UAC1 request audit

The current `UsbLibusbSession.setUac1SampleRate()` implementation sends endpoint-recipient class requests:

| Field | SET_CUR | GET_CUR |
|---|---:|---:|
| bmRequestType | `0x22` | `0xA2` |
| bRequest | `0x01` | `0x81` |
| wValue | `0x0100` | `0x0100` |
| wIndex | endpoint address | endpoint address |
| wLength | 3 | 3 |

For AB13X playback endpoint `0x03`, `wIndex=0x0003`. The three-byte Sampling Frequency Control parameter is encoded as unsigned 24-bit little-endian Hz. The implementation's byte order and request recipient/type match USB Audio Class 1.0 §5.2.3.2.1–§5.2.3.2.3: SET/GET endpoint controls use class-specific endpoint requests; the control selector is in the high byte of wValue; the endpoint address is in wIndex.

The inspected implementation also:
- rejects invalid endpoint addresses and frequencies above the UAC1 23-bit limit;
- requires the SET data stage to transfer all three bytes;
- issues GET_CUR after a complete SET_CUR;
- decodes the three-byte readback as little-endian;
- rejects a valid but different active rate instead of starting playback at the wrong clock.

A transfer count of three proves only that the control data stage transferred three bytes. It does not prove that the device accepted the requested frequency. GET_CUR is the decisive verification.

###### Regression coverage

Added `parses_and_plans_the_captured_physical_ab13x_uac1_descriptor` to `native/src/usb_audio.rs` tests. It validates the exact fixture length and VID:PID, UAC1 identification, playback and capture endpoint separation, PCM16 layout, discrete rates, adaptive synchronization, packet size, and Sampling Frequency Control. It also verifies that the PCM16 44.1/48 kHz plans select OUT endpoint `0x03`, while 24-bit planning is rejected because this capture advertises only 16-bit playback.

Added `rejectsAb13x44100SetCurWhenGetCurRemainsAt48000` to `UsbLibusbSessionTest`. It models the observed AB13X case:
- SET_CUR requests 44,100 Hz on OUT endpoint 0x03;
- SET_CUR reports a complete three-byte transfer;
- GET_CUR reports 48,000 Hz;
- negotiation must fail with an explicit clock-mismatch diagnostic;
- the clock snapshot must remain `unconfirmed`, with requested 44,100 Hz and active 48,000 Hz.

The regression also asserts the complete raw control request fields, including `wIndex=0x0003` and `wLength=3`. Existing tests continue to cover successful 48 kHz negotiation, other mismatched readback, unavailable GET_CUR, and out-of-range requests. The descriptor regression fix and full CI passed on branch `try` at commit `4d73c76032a433918880167368647fe0ae7b6bb0` (CI run #4032).

###### Physical evidence and interpretation

The additional physical log `ab13x-mp9d.log` was captured on 2026-12-22. It records four 44,100 Hz attempts on playback endpoint `0x03`. Every SET_CUR transferred all three bytes, but every GET_CUR returned 48,000 Hz, followed by `PLAYBACK_START_FAILED` and the explicit endpoint clock-mismatch exception. No 44.1 kHz stream was started.

The same log records two successful 48,000 Hz negotiations where SET_CUR and GET_CUR both reported 48,000 Hz. Both playback sessions reached natural EOF. Transfer summaries show matching expected and actual byte counts, zero transfer errors, zero packet errors, zero zero-padded frames, and zero ring-dry events.

The device path changed from `/dev/bus/usb/001/005` to `/dev/bus/usb/001/006`; Flowery re-probed the 239-byte descriptor set after the change and again selected interface 1 / alternate 1 / endpoint `0x03`. The subsequent 44,100 Hz attempt still read back 48,000 Hz, and a following 48,000 Hz attempt succeeded. All seven native sessions recorded in this log reached the native-drained close path. The log does not contain a kernel-level physical detach event, so the path change supports re-enumeration but does not independently prove the exact unplug timing.

These results establish that 44.1 kHz is not currently usable on this AB13X unit through the tested Flowery path, including after re-enumeration. They do not by themselves distinguish a DAC firmware limitation from a device-specific control implementation quirk. The inspected Flowery request fields match the UAC1 endpoint-control layout, so there is no evidence at present to justify changing the request constants or bypassing readback verification.

###### Remaining work

- Keep rejecting 44,100 Hz for this device while GET_CUR reports 48,000 Hz; do not force the stream or mark the requested rate verified.
- If hardware-level diagnosis is required, capture USB bus transactions (setup packet and data-stage response) with a USB protocol analyzer to distinguish the device's control response from Android/libusb logging.
- Physical analog/bus-level validation remains separate from host-side request tests.



---

## Migrated source: `docs/UAC2_NATIVE_DSD_INTEGRATION.md`

##### UAC2 Native DSD Android Integration

###### Scope and safety boundary

This document describes the schema-v2 UAC2 Native DSD path from the Android
planner to the native libusb isochronous producer. It covers software
integration and synthetic regression coverage; it does not certify a physical
DAC or enable arbitrary UAC2 RAW_DATA alternates.

The production UAC2 Native DSD profile registry in
`native/src/dsd_uac2_profiles.rs` is intentionally empty. A UAC2 RAW_DATA
descriptor identifies uninterpreted data, but does not define DSD word packing,
bit order, or the relationship between the DSD source rate and USB transport
clock. The planner must therefore refuse live Native DSD unless an exact
VID/PID/interface/alternate profile has been independently validated.

The existing physical USB Direct UAC2 playback results in
[physical-device test record](PHYSICAL_DEVICE_TESTING.md) covers the tested UAC2
playback path; they do not establish UAC2 Native DSD packing or profile
compatibility.

###### Session-to-transfer contract

1. The Rust planner resolves an exact device profile against the parsed UAC2
   RAW_DATA alternate, endpoint geometry, feedback association, and descriptor
   clock topology. It emits a schema-v2 metadata object only after the profile
   and descriptor candidate validate.
2. Android validates schema version 2 and passes the metadata through the USB
   session. It checks the metadata clock path against the exact clock path used
   by Android's negotiation code; a mismatch rejects the plan.
3. Immediately before clock negotiation, Android rechecks the connected
   device identity and rereads the raw configuration descriptor snapshot.
   VID/PID and descriptor bytes must match the session's original snapshot.
4. The native start boundary receives the schema-v2 JSON, descriptor snapshot,
   and connected VID/PID. It revalidates the schema against descriptors, resolves
   the exact production profile, and compares the endpoint, packet size,
   interval, feedback endpoint tuple, transport rate, channels, valid bits, and
   subslot width with the requested transfer.
5. libusb independently reads the opened device descriptor and checks its live
   VID/PID against the profile before creating the stream worker.

The internal JNI transport discriminator for profile-driven UAC2 Native DSD is
`6`. It is a Flowery implementation detail, not a USB Audio descriptor value.
It is deliberately distinct from the existing UAC3 Native DSD and DoP
discriminators.

###### Clock negotiation

The Android session uses the clock path represented by the validated schema-v2
metadata. Before any isochronous transfer is enabled, negotiation:

- queries Clock Source GET_RANGE and requires the requested source frequency
  to be advertised;
- reads Clock Selector GET_CUR and changes the selected pin only when the
  selected path cannot produce the requested rate and the selector is
  host-programmable;
- reads Clock Multiplier numerator and denominator and verifies that the
  requested transport rate maps exactly to a source clock rate;
- reads the Clock Source current rate, writes SET_CUR only when permitted and
  required, then verifies the resulting rate with GET_CUR;
- records the prior selector/source state and restores it if native stream
  startup fails.

The UAC2 descriptor parser rejects reserved Clock Selector and Clock Multiplier
control encodings. The metadata validator also rejects unsupported Clock Source
frequency-control encodings. An absent Type I sample-rate list is not treated as
proof that a rate is supported: UAC2 rate authority is deferred to the live
Clock Source GET_RANGE request.

If clock rollback fails, the failure is marked fatal. Automatic PCM fallback is
then blocked so the application does not continue on a device whose clock state
could not be restored.

###### Serializer and producer

The validated profile configures the DSD decoder's UAC2 output plan. The
bounded USB producer then uses the profile-selected serializer:

- ByteInterleaved
- Word16Le
- Word32Le
- Word32Be
- MostSignificantBitFirst or LeastSignificantBitFirst bit order

The serializer preserves incomplete subslot groups across producer chunks and
rejects truncated groups at EOF. The decoder setup checks the actual DSD source
rate against the profile clock divisor and the negotiated transport rate, as
well as channels, bit resolution, subslot width, and a non-zero OUT endpoint.
A PCM source is rejected on Native DSD or DoP transport modes.

The native worker reports startup success only after producer/serializer
configuration, transfer-ring setup, and initial transfer preparation have
completed. If startup fails after any transfer was submitted, the worker
continues through its cancellation and drain path before returning the error
to JNI. This makes the clock rollback and Auto-mode PCM fallback transaction
synchronous with the actual producer setup rather than merely with thread
creation.

In Auto mode, a recoverable Native DSD start failure may fall back to the DSD
to PCM path after the source position is restored. A fatal clock rollback
failure never falls back. Explicit Native DSD selection and explicit DoP
selection do not silently change transport modes.

###### Device-specific profile qualification manifest (Stage 38)

Stage 38 adds a strict JSON manifest contract in
`schemas/uac2-native-dsd-profile-v1.schema.json` and the Rust validator in
`native/src/dsd_uac2_profile_manifest.rs`. The manifest records the exact
VID/PID, AudioStreaming interface and alternate, channel/subslot/bit geometry,
packing, bit order, clock divisor, qualification status, and evidence
references. Unknown fields are rejected, the input is bounded to 16 KiB, and
the descriptor digest must be a lowercase 64-character SHA-256 value.

Only `physical_verified` manifests are eligible for resolution;
`bench_only` manifests are rejected. The resolver compares the manifest
digest with the live descriptor digest supplied by its caller, then delegates
to the existing descriptor/clock profile resolver. The caller must calculate
that digest from the exact raw configuration-descriptor snapshot being
validated; a digest copied from manifest input is not sufficient. Evidence
references are identifiers for the qualification artifacts and still require
independent human review—they are not cryptographic proof of the packing,
bit-order, clock-ratio, or physical-test claims.

This validator is qualification infrastructure, not a production profile
registry entry or a device authorization mechanism. It is not yet wired into
the production planner, and the production UAC2 Native DSD registry remains
empty. No device is enabled merely by supplying a manifest.

Regression tests cover successful matching resolution, bench-only and missing
evidence rejection, invalid schema/digest/packing and unknown-field rejection,
descriptor and live-clock mismatch, and the 16 KiB input bound. CI run
[#49096820739](https://github.com/Waizusora/Flowery/actions/runs/49096820739)
passed on branch `try` at commit
`7d88aafed4c39722c553c52f800c8094eafe649d`.

###### Regression coverage

Synthetic tests cover:

- schema-v2 metadata arithmetic and exact profile tuple matching;
- rejection of mismatched packing, bit order, clock divisor, VID/PID, and
  descriptor topology;
- serializer output for byte-interleaved, 16-bit little-endian, 32-bit
  little-endian, 32-bit big-endian, and both bit orders;
- producer setup rejecting a mismatched transport rate and an invalid IN
  endpoint;
- UAC2 Clock Selector and Clock Multiplier reserved control encodings;
- equality between schema-v2 clock-path entities/steps and the Android
  negotiation topology;
- recoverable PCM fallback versus fatal rollback behavior;
- worker startup/transfer-drain handling and existing USB producer regressions.

CI run [#49085199058](https://github.com/Waizusora/Flowery/actions/runs/49085199058)
passed on branch `try`: native Rust unit tests, Android-target Clippy,
Android native compilation, JNI declaration checks, Kotlin/JVM unit tests,
debug/release APK builds, Android lint, and emulator instrumentation tests.

###### Remaining validation

- [ ] Add a device-specific production profile only after obtaining and
      independently verifying the DAC's packing, bit order, clock divisor,
      descriptor association, and supported rates.
- [ ] Run UAC2 Native DSD playback on that physical DAC. Capture the descriptor
      set and clock-control exchange, then verify bitstream continuity and
      transport error counters.
- [ ] Confirm Auto-mode PCM fallback and fatal rollback behavior on hardware
      where clock negotiation can be safely exercised.

Host CI and Android emulator tests do not replace these physical USB DAC tests.



---

## Migrated source: `docs/USB_BIT_PERFECT_PATH_AUDIT.md`

##### USB DAC bit-perfect path audit

This audit covers Flowery's native USB Audio playback path on the `try` branch.
It describes transformations performed by Flowery before submitting isochronous
USB transfers. It does not certify the DAC hardware, USB host controller, or
analog output.

###### Data path

1. `StreamDecoder` records the source sample rate, channel count, precision,
   and Symphonia sample representation when opening the track.
2. Decoded audio enters the producer as typed `UsbPcmSamples`. Exact matching
   integer output tuples can retain this typed representation without
   normalization.
3. The descriptor-driven compatibility planner selects the output PCM tuple.
   The producer's `UsbPcmOutputPipeline` accepts the source tuple and selected
   output tuple; the output sample rate is therefore allowed to differ from
   the decoder's source rate.
4. When conversion is required, the producer converts normalized high-precision
   samples, applies the stateful resampler for rate changes and TPDF dither for
   integer precision reduction, then encodes the selected USB subslot format.
   Exact matching tuples bypass these conversions.
5. `fill_and_submit` copies the already encoded output bytes into isochronous
   packet buffers and submits them through libusb. This transfer worker does not
   apply software volume, normalization, EQ, mixing, or sample conversion. The
   adaptive PCM processing occurs upstream in the producer.

###### Format behavior

- Exact matching integer PCM 16/24/32-bit remains on integer sample variants
  through packing. A tuple mismatch routes through the adaptive conversion
  pipeline and must not be described as typed integer passthrough.
- Symphonia FLAC/ALAC output represented as left-aligned `i32` is packed to
  the source valid-bit width, including 24-bit data in either 3-byte or
  4-byte subslots.
- The selected USB endpoint rate is the output-pipeline target, not necessarily
  the decoder's source rate. When they differ, the producer resamples before
  packing; the packet scheduler then changes packet frame counts to follow the
  negotiated USB service interval and clock. Packet scheduling itself does not
  resample audio.
- `f64` used by USB feedback handling is clock-rate arithmetic only, not an
  audio sample representation.
- Native `F32` source audio has a separate USB IEEE-float packing path. It is
  selected only for Float32 source samples and must match a DAC descriptor that
  advertises the corresponding IEEE-float format; it is not an integer-PCM
  conversion. `F64` source audio is not supported by the exposed USB data-format
  contract and must not be treated as standard USB Audio Type I PCM.
- `f64` in the feedback controller represents clock feedback / packet scheduling
  values. It is deliberately separate from the audio sample buffer and does not
  imply Float64 PCM support.

###### UAC1 continuous sample rates

When a UAC1 alternate advertises a continuous sample-rate range, Flowery selects
a rate inside that range only if endpoint sampling-frequency control is present,
issues UAC1 endpoint `SET_CUR` for that rate, and schedules isochronous packets
at the selected rate. This path does not resample inside the USB transport; any
source-to-output rate change is performed by the adaptive PCM pipeline before
packing.

###### USB format and clock negotiation

- UAC1 format tags are treated as a single advertised Type I format. UAC2
  `bmFormats` is treated as a bitmask, so one alternate may advertise PCM,
  PCM8, and/or IEEE Float32 simultaneously. The planner selects only the
  requested format when its bit is present.
- UAC2 playback resolves the selected streaming terminal's clock topology,
  reads Clock Source `GET_RANGE` before changing frequency, checks selector
  and multiplier paths, verifies `GET_CUR` after `SET_CUR` when the source is
  host-programmable, and restores the previous clock/selector state if native
  stream startup fails.
- Clock Source frequency control (`bmControls` bits 1:0) follows the UAC2
  bit-pair encoding: `0b00` absent, `0b01` present and read-only, and
  `0b11` present and host-programmable. The specification reserves `0b10`;
  Flowery deliberately tolerates it as writable for compatibility with the
  Linux USB audio driver's high-bit test. This compatibility exception applies
  to Clock Source frequency control only; it must not be generalized to other
  descriptor controls.
  - Host-programmable (`0b11`, or compatibility-tolerated `0b10`): `SET_CUR` is issued whenever
    `GET_CUR` differs from the required rate and the result is verified with
    `GET_CUR`. A failed write or verification rejects the clock path and
    triggers rollback. This prevents a DAC from retaining a stale rate (for
    example 384 kHz while 96 kHz PCM is streamed), which would consume samples
    at the wrong speed and shift the pitch by the ratio of the two rates.
  - Read-only (`0b01`): `GET_RANGE` is the capability gate. If the requested
    rate is advertised, negotiation succeeds without requiring `GET_CUR` to
    already match and without issuing `SET_CUR`; the active rate is expected to
    follow the chosen AudioStreaming alternate setting.
  - Absent (`0b00`): no Clock Frequency control exists, so Flowery must not send
    `GET_RANGE` or `GET_CUR`. Because UAC2 AudioStreaming descriptors do not
    provide a substitute discrete-rate list, the engine fails closed rather than
    claiming that the requested rate is supported.
  - `UAC2_CLOCK_READY` logs `sourceCurrentHz` (before negotiation) and
    `sourceActiveHz` (after negotiation). A `sourceActiveHz` that differs from
    `sourceRequiredHz` indicates the clock was not aligned.
  - The same bit-pair rules apply to Clock Selector controls.
- These control-transfer checks are covered by Kotlin fake-control tests;
  actual DAC behavior and host-controller timing still require hardware tests.

###### UAC2 Native DSD profile boundary

UAC2 RAW_DATA is not a complete Native DSD transport contract. Flowery requires
an exact device-specific VID/PID/interface/alternate profile for channels,
subslot width, valid bits, word packing, bit order, and DSD-to-transport clock
divisor. The profile must match the descriptor-validated schema-v2 metadata and
the clock topology used by Android negotiation.

Before transfer, the Android session rechecks the connected identity and raw
descriptor snapshot. The native JNI boundary repeats schema/descriptor/profile
validation, compares endpoint, packet size, interval, feedback association,
transport rate, and sample geometry, and libusb checks the opened device's
VID/PID. The UAC2 serializer then applies only the profile-declared packing and
bit order; it does not infer either from RAW_DATA.

The production profile registry is currently empty. The software integration
and synthetic tests therefore do not authorize a physical DAC for UAC2 Native
DSD. Existing physical USB Direct UAC2 playback results cover the previously
tested playback path, not UAC2 Native DSD packing.

###### Isochronous service interval

- The runtime and pure packet scheduler share one USB 2.0 `bInterval`
  conversion: the period is `2^(bInterval-1)` bus intervals.
- Full-Speed uses 1 ms frames; High-Speed uses 125 μs microframes. Therefore,
  Full-Speed `bInterval=3` is 4 ms, not 3 ms. Values outside 1–16 are rejected.
- Regression tests cover the Full-Speed exponent (including the upper descriptor
  value) and the High-Speed microframe period. This is descriptor/scheduler
  validation; actual controller scheduling still requires hardware testing.

###### Asynchronous playback feedback association

- UAC1 asynchronous OUT uses its 9-byte standard data endpoint descriptor's
  `bSynchAddress`. The referenced IN synch endpoint must have the exact
  endpoint address and reside in the same alternate setting. UAC1 data and
  synch endpoint descriptors are 9 bytes. The synch endpoint uses isochronous
  transfer type, no synchronization, `bInterval=1`, a `bRefresh` exponent
  in the defined 1..9 range, and zero `bSynchAddress`. UAC1 usage-type bits
  are reserved and must be zero.
- UAC2 asynchronous OUT uses 7-byte standard endpoint descriptors and has no
  `bSynchAddress` field. The parser prefers the opposite-direction feedback IN
  endpoint with the same endpoint number in the same alternate setting. For
  compatibility with devices that expose one feedback IN endpoint at a
  different endpoint number, the current implementation also accepts that
  sole opposite-direction candidate. This is a bounded compatibility rule,
  not an explicit descriptor address association; alternates with multiple
  candidates remain rejected as ambiguous. The feedback endpoint must
  advertise isochronous transfer, no synchronization, and Feedback usage type
  `01`.
- An asynchronous OUT endpoint with no protocol-valid explicit feedback
  association or invalid feedback parameters is rejected. UAC1 and UAC2
  association rules are not interchangeable. Implicit feedback is not
  implemented and is not advertised as supported.
- The feedback endpoint's address, maximum packet size, and protocol-specific
  cadence field are carried into the stream plan only after that association
  succeeds. For UAC1, the parser carries `bRefresh` (1..9), not `bInterval`
  (which must be 1); the feedback-value freshness threshold uses
  `2^bRefresh` ms (2..512 ms). Transfer completion deadlines and callback
  cadence diagnostics continue to use the 1 ms endpoint polling interval.
  UAC2 uses `bInterval` for both polling and freshness, converted with the
  USB 2.0 service interval encoding and detected bus speed (Full-Speed frames
  or High-Speed microframes). The JNI boundary carries an explicit cadence
  mode so these descriptor fields cannot be interpreted interchangeably.
- Merely finding an IN feedback endpoint in the same alternate setting is not
  sufficient. Regression coverage includes a UAC1 descriptor where `bRefresh=4`
  while `bInterval=1`, plus the UAC1 refresh exponent conversion boundaries.
- Parser/planner regression tests cover UAC1 exact-address association,
  UAC2 endpoint-number association, mismatched and duplicate feedback
  candidates, unreferenced feedback, and malformed protocol-specific endpoint
  lengths. These tests validate descriptor handling, not feedback timing on a
  physical DAC or host controller.

###### Explicit feedback transfer lifecycle

- The feedback IN transfer is kept in flight independently of the audio OUT
  ring. The worker consumes its completion signal, validates transfer status,
  packet status, and exact packet length, decodes one clock sample, then
  resubmits the feedback transfer. Only the worker thread resubmits; callbacks
  publish completion state and do not mutate the estimator.
- The first valid feedback sample is required before asynchronous audio OUT
  packets are submitted. The parser carries the associated feedback endpoint's
  own `bInterval` into the playback plan. Runtime converts it with the USB 2.0
  isochronous service-interval rule for the negotiated bus speed; it does not
  substitute the audio OUT endpoint interval or guess from device identity.
- Feedback clock staleness is evaluated after at least two advertised feedback
  polling periods (with a 250 ms minimum). The feedback transfer deadline is
  at least three polling periods (with a 500 ms minimum). This avoids treating
  a descriptor-advertised slow feedback endpoint as stalled merely because
  its next legal poll is later than a fixed timeout.
- If a valid clock sample becomes stale while the feedback transfer itself is
  still completing normally, the worker enters `Quiescing`: it stops new audio
  OUT submissions and lets every already-submitted audio transfer complete.
  Only after the audio ring is empty does it reset the packet scheduler's
  fractional phase and enter `AwaitingFreshFeedback`.
- Feedback samples observed during `Quiescing` are validated but not used to
  seed the new clock epoch. The first valid sample after the ring drains
  initializes a reset estimator; `Repriming` then allows the audio ring to be
  filled again. The first successful audio submission returns the lifecycle
  to `Running`. No stale estimate or old fractional scheduler phase is reused.
- A failed feedback transfer, invalid sample, repeated abrupt clock outliers,
  or event-loop failure remains fail-closed. The reacquisition lifecycle has an
  absorbing `Failed` state: the worker latches it whenever the stream status
  becomes terminal, and ring-drain notifications or late feedback cannot move
  it back to `AwaitingFreshFeedback`, `Repriming`, or `Running`. Audio
  submission is permitted only in `Running` or `Repriming`, in addition to
  the worker's independent stop/error/EOF gates. Cancellation/drain ownership
  rules are unchanged; if draining times out, callback-visible buffers and
  the libusb session are retained to prevent use-after-free.
- Pure tests cover the reacquisition transitions, estimator and scheduler
  reset, interval-derived deadlines, packet completion validation, and
  feedback sample validation. Deterministic integration simulations additionally
  cover a delayed-but-not-stale sample, stale feedback followed by ring drain
  and successful fresh-clock recovery, out-of-order audio transfer completion,
  and a disconnected feedback transfer that latches the absorbing terminal
  state and refuses further audio submissions even after ring drain and a
  late valid-looking feedback sample. The
  simulations inject transfer events without USB hardware; they do not replace
  timing validation with physical DACs and Android host controllers.

###### Hardware volume (UAC Feature Unit)

- Volume is read and written only through a descriptor-advertised Feature Unit
  volume control. For UAC2, the per-channel `bmaControls` bit pair uses the same
  encoding as above (`0b01` read-only, `0b11` programmable). No VID/PID
  heuristics are used.
- Request codes are protocol-specific. UAC1 uses `GET_CUR=0x81` and discrete
  `GET_MIN/MAX/RES` (`0x82`–`0x84`). UAC2 uses `CUR=0x01` and `RANGE=0x02`
  (the same codes as Clock Source negotiation). Sending UAC1 codes to a UAC2
  Feature Unit causes every volume transfer to fail (`transferred=-1`).
- Two control paths are supported:
  1. **USB Direct session** (`UsbLibusbSession` / `UsbNativePlaybackSession`):
     Feature Unit transfers share the open libusb connection. Multi-channel
     writes are transactional: a failed `SET_CUR` verification rolls back
     channels already changed.
  2. **Standalone control** (`UsbDacHardwareVolume`): short-lived
     `UsbDeviceConnection` control transfers on the Audio Control interface
     only. No AudioStreaming interface is claimed. This path enables Settings →
     Volume when a permitted USB DAC is present even if USB Direct playback is
     not active (including AAudio USB routing). Physical DAC keys, when present,
     typically adjust the same Feature Unit; the host reads the current level
     via `GET_CUR`.
- Path selection in `FloweryPlayer.setVolume`: USB Direct session when active;
  otherwise standalone Feature Unit control when a writable unit is detected;
  otherwise Android `STREAM_MUSIC` system volume.
- Auto-detection: `PlaybackService` periodically calls
  `refreshStandaloneUsbVolumeDetection()` so attach/detach of a permitted DAC
  updates Settings without requiring playback start. Detection requires USB
  Host permission for the device.
- Every `SET_CUR` is verified with `GET_CUR`. On the USB Direct path a mismatch
  rolls back the channels already written and is reported as a failed command;
  the UI then shows the value the device actually reports.
- `GET_RANGE` is preferred. Some DAC firmware advertises a programmable volume
  control but STALLs `GET_RANGE` while honouring `GET_CUR`/`SET_CUR`. On the
  USB Direct path only, an attenuation-only range may be assumed: the maximum
  is the greater of 0 dB and the current value (the host never boosts above
  unity gain) and the minimum is -90 dB. The assumption is logged as
  `USB_VOLUME_RANGE_ASSUMED`, and the refusal is cached for the session so that
  periodic polling does not repeat a request known to STALL.
- If `GET_CUR` is also unavailable, the volume control is reported as
  unavailable and no write is attempted.
- Actual DAC behavior still requires hardware validation.

###### Android routing and volume isolation

- `FloweryPlayer` routes a detected USB output to `UsbNativePlaybackSession`
  and returns before opening the AAudio stream. AUX, speaker, and Bluetooth
  continue through Android-managed AAudio output.
- The USB route does not call the AAudio output-volume callback. System media
  volume changes and software ducking are bypassed while direct USB playback is
  active; the reported USB volume is unity gain.
- Unit tests cover the route-aware volume policy, including unity gain during
  ducking on USB and the existing ducking behavior on Android-managed routes.

###### Scope and remaining verification

The code audit finds no software gain, EQ, normalization, or mixing stage in the
USB Direct path. It does, however, contain an adaptive PCM format-conversion
stage in the producer before USB packing. Exact matching integer tuples bypass
that conversion and retain the typed integer path. When the negotiated output
rate differs from the source rate, the producer uses the stateful 64-tap
windowed-sinc resampler; when integer precision is reduced, it applies TPDF
dither. Conversion paths use normalized high-precision samples, so they are not
bit-perfect relative to the decoded source PCM. The USB transfer worker itself
only transports the already encoded output buffers.

This is not yet a complete end-to-end bit-perfect certification. Remaining
work includes:

- Software CI is green on commit `87f509a3414033cb422879f3e81c359b098eeb7a`
  (GitHub Actions run `46608756783`): native Rust tests, Kotlin/JNI contract
  validation, Android native target compilation, Android unit tests, and debug /
  release APK builds all passed.
- Exercise real UAC1/UAC2 DACs at multiple rates and bit depths, including
  asynchronous feedback, and capture/compare USB payloads against source PCM.
- Confirm the DAC's negotiated clock, accepted format, and downstream DSP
  configuration. Flowery cannot guarantee processing performed inside the DAC.

A strict bit-perfect claim should be made only for supported integer source
formats after those software and hardware checks pass.


##### Pause/stop concurrency

Pause requests release the lifecycle gate while waiting for submitted audio
transfers to drain, allowing stop or close to proceed. The waiter observes the
worker status as well as the drain acknowledgement: a worker that fails or
stops before acknowledging pause now terminates the wait with an explicit
error instead of waiting until the pause deadline. Each pause/resume transition advances a request generation. The worker
acknowledges only a stable generation observed with the paused flag, and the
waiter accepts only the acknowledgement for its exact generation. A resume
therefore invalidates an older pause acknowledgement, including a delayed
acknowledgement published after resume. After drain acknowledgement, the
waiter reacquires the lifecycle gate and verifies the same worker, request
generation, acknowledgement generation, and paused state before reporting
success. This covers pause/resume supersession and pause-versus-stop/close
ordering at the state-machine level; device-level concurrency stress testing
remains outstanding.

##### Transfer allocation ownership and cleanup

`TransferSlot` and `FeedbackSlot` are the single owners of their
`libusb_transfer` allocations. Their destructors now apply one invariant:
an unsubmitted transfer is freed together with its slot-owned buffer, callback
signal, and session reference; a submitted transfer is not freed, and its
callback-visible buffer, signal, and session reference are deliberately
retained until callback completion has been observed. Explicit free calls were
removed from startup-error, normal-shutdown, and timeout cleanup paths so a
transfer cannot be freed twice or leak merely because a worker unwinds before
reaching its normal cleanup block. Timeout teardown still intentionally retains
submitted slots and the session. The pure ownership-policy test covers both
submitted and unsubmitted states; Android/libusb runtime behavior still
requires device-level validation.

##### Cancellation callback drain ordering

The runtime now uses one shared `all_transfer_callbacks_observed` gate before treating the audio/feedback transfer set as drained. A successful `libusb_cancel_transfer` request and `LIBUSB_ERROR_NOT_FOUND` are both requests/results, not proof that the callback has been observed. Each slot remains marked submitted until its callback signal is consumed by the worker. The drain gate therefore remains closed while any audio or feedback slot is still submitted, independent of callback completion order. Deterministic unit tests cover out-of-order audio completions, a pending feedback callback after all audio callbacks, and cancellation results that must not be mistaken for completion. This is software-level lifecycle validation, not physical USB hardware validation. The worker now classifies the drain as `Draining`, `Drained`, or `TimedOutRetain`; observing every callback takes precedence even if the deadline has elapsed. A timeout with any callback outstanding enters a distinct terminal status and exits through slot drop guards, which intentionally retain the transfer allocation, callback-visible buffer and signal, and an `Arc` reference to the libusb session. Tests cover the timeout boundary, callback completion at/after the deadline, and drop probes proving those allocations remain alive after the timeout decision. This validates the software ownership policy only; it does not emulate a real libusb host-controller callback that never arrives. The lifecycle guard is sticky: a worker join timeout, worker panic, transfer-drain timeout, or previously unsafe session all classify the Android USB connection as requiring retention. `stop_worker_locked` keeps the libusb registry entry and Java-owned fd in that state; repeated `close_session` calls continue to fail without removing the session, and restart/seek are rejected. Unit tests exercise the sticky classification across initial stop and repeated close conditions. This remains a pure lifecycle-policy test rather than an Android fd or physical-device integration test.


###### Stage 35 software verification snapshot

The USB software validation suite is green on branch `try` at commit
`87f509a3414033cb422879f3e81c359b098eeb7a` (Actions run
`46608756783`). This includes Full-Speed / High-Speed service interval and
wMaxPacketSize boundaries, explicit-feedback packet lengths, UAC1 bRefresh
cadence, UAC1 / UAC2 feedback association, UAC2 clock topology and control
negotiation tests, native stream lifecycle tests, Kotlin control-transfer
fakes, JNI contract checks, and Android debug / release builds.

This snapshot is software-CI evidence only. At the time of this Stage 35
snapshot, physical UAC1 testing, UAC2 Native DSD testing, USB bus capture and
PCM payload comparison, negotiated-clock observation, and Android
host-controller stress testing remained outstanding. The previously recorded
UAC2 PCM playback tests do not certify UAC2 Native DSD. Implicit feedback is
not implemented in the implementation represented by this snapshot;
asynchronous OUT alternates without a valid explicit feedback association are
rejected. SuperSpeed uses the dedicated SuperSpeed schedule and companion
interval budget when present.

##### Subsequent physical validation update — 2026-12-15

Physical USB Direct UAC1 playback has since passed on the DAC identified by
VID:PID `0x001f:0x0b23` and the captured 295-byte descriptor blob. The tested
configuration is Full-Speed, stereo PCM, 44.1/48 kHz, with synchronous OUT
alternates for 16-bit and 24-bit output and no explicit feedback endpoint.
UAC1 `SET_CUR` plus clock readback succeeded; seven playback starts were
successful and 87 transfer-summary snapshots reported zero transfer errors,
packet errors, zero-padded frames, and ring-dry events. Audible output was
confirmed by the tester.

This closes only the physical UAC1 gate for that DAC descriptor. UAC2 Native
DSD, cross-device UAC1 compatibility, USB bus capture, PCM payload comparison,
and host-controller stress testing remain separate validation items. See
`docs/PHYSICAL_DEVICE_TESTING.md` and the exact descriptor fixture at
`native/tests/fixtures/uac1_dac_001f_0b23.hex`.


###### Stage 36 descriptor parser hardening

The descriptor parser is covered by prefix-truncation checks for UAC1 and UAC2
fixtures, malformed descriptor-length mutations, and deterministic malformed
byte sequences. The parser must return a result or warning without panicking.
UAC1 AudioStreaming class-specific endpoint descriptors (EP_GENERAL) are
required to use their canonical seven-byte length; oversized descriptors are
rejected instead of being partially interpreted. These are host-side software
regressions and do not replace testing against physical DAC descriptors.

###### Stage 37 UAC2 Native DSD clock-topology metadata

The UAC2 Native DSD candidate metadata contract is schema version 2. In
addition to the ordered clock entity IDs and terminal Clock Source controls,
it carries every Clock Selector step (entity ID, control bits, input clock
IDs, and the one-based input pin represented by that candidate path) and every
Clock Multiplier step (entity ID, control bits, and upstream clock ID).
The selector pin is a path candidate derived from the descriptor graph; it is
not asserted to be the device's currently selected pin. Runtime selector
readback/selection remains a separate control-transfer operation.

Rust deserializes these topology records and compares the complete selector
and multiplier sequences against the exact parsed descriptor snapshot. The
Android session requires the metadata path to match the exact path used for
GET_RANGE/GET_CUR/SET_CUR negotiation. The native start boundary revalidates
the descriptor snapshot, VID/PID, endpoint/feedback tuple, transport geometry,
and exact profile before enabling the profile-selected UAC2 serializer.
Producer setup is synchronized with worker startup; any submitted transfers
are drained before a failed startup returns to clock rollback. Fatal rollback
failure blocks automatic PCM fallback.

This completes the software session-to-transfer integration, but not device
authorization: the production VID/PID profile registry remains empty until a
physical DAC's packing, bit order, clock divisor, and descriptor behavior have
been independently validated. See
[UAC2 Native DSD Android integration](ARCHITECTURE.md#uac2-native-dsd-android-integration).



---

## Migrated source: `docs/USB_LIBUSB_LIFECYCLE_VALIDATION.md`

##### USB libusb transfer lifecycle validation

This document records host-testable lifecycle policy and the remaining Android/hardware validation.

###### Implemented behavior

- Each asynchronous audio/feedback transfer owns its libusb transfer object, backing buffer, and callback signal for the entire submitted lifetime.
- The callback only publishes completion through an atomic signal. The worker validates results and controls resubmission.
- Audio completion validation checks the overall transfer status and every isochronous packet status and exact byte count (`actual_length == length`). This is strict for every transfer-ring depth: equal aggregate byte totals do not make mismatched packet regions valid, and no packet-length mismatch is tolerated. An invalid completion is terminal for the stream, is not resubmitted, and contributes no frames to `played_frames`. Transfer status diagnostics distinguish timeout, cancellation, stall, device disconnect, and overflow. A short or overlength OUT packet is a transfer integrity error and is not counted as played audio. libusb event-loop disconnect errors are also reported explicitly rather than as an opaque numeric code.
- Decoder EOF is handled separately: the final scheduled packet is zero-padded to its declared payload length. Only decoded PCM frames are added to the played-frame counter.
- Pause stops refilling the audio ring. The pause API now waits for an explicit worker acknowledgement that all already-submitted audio transfers have completed, with a 750 ms bound; only then does it report pause success and expose the paused state through status polling. While draining, status continues to report playing. Resume clears the acknowledgement and permits ring refill. This is a bounded-drain pause, not an instantaneous USB bus halt.
- The first stream failure is retained as the primary diagnostic; later cancellation/cleanup failures do not overwrite the root cause. Error publication uses a state compare-exchange so a late diagnostic cannot downgrade the terminal unsafe-teardown state.
- Audio and feedback `libusb_submit_transfer` failures now report the numeric libusb code and symbolic error name together with endpoint, interface, sample rate, channel count, and service interval. This makes `LIBUSB_ERROR_NO_DEVICE` distinguishable from timeout, busy, invalid-parameter, and other submit failures without retrying a possibly detached device or weakening the terminal-session policy.
- Stop, seek replacement, and session close request cancellation and keep pumping libusb events until submitted transfers have delivered callbacks. Cancellation return codes are checked: `LIBUSB_ERROR_NOT_FOUND` is treated as an already-inactive transfer whose callback signal must still be observed; other errors are recorded while the worker continues the bounded callback drain. No cancellation return code clears the submitted state by itself.
- Session close, start, seek, and bus-speed queries are serialized by the stream lifecycle gate. Start resolves the session only after acquiring the gate; close drains/removes the worker and removes the session registry entry before releasing it. The bus-speed query also resolves and inspects the libusb device under this gate, preventing the Java-owned fd from being released during the query. This prevents a new start or metadata query from racing session close.
- Pause serializes its state transition with stop/close under the lifecycle gate, then releases both lifecycle and registry locks before waiting for the drain acknowledgement. It revalidates the same worker identity and running state under the lifecycle gate before reporting success, so a concurrent close cannot produce a false successful pause. Status polling and worker registry operations therefore are not blocked for the full pause timeout.
- If cancellation callbacks cannot be drained within two seconds, outstanding transfer slots and the libusb session/context are intentionally retained. This fail-safe leak prevents callbacks from dereferencing freed transfer buffers or user data. The worker enters a distinct unsafe-teardown state; seek/restart on that session is rejected, and the USB session must be closed and reopened.

###### Host CI tests

The `native/src/usb_isochronous.rs` tests cover:
- successful transfer completion across multiple packets;
- symbolic libusb submit-error mapping and preservation of endpoint/interface/stream context in failure diagnostics;
- failed transfer status;
- failed per-packet status;
- short packet detection;
- pause blocks audio-ring refill and resume permits it;
- pause acknowledgement remains false while any audio transfer is outstanding and becomes true only after the ring drains;
- cancellation drain timeout boundary;
- final short decoder chunk is silence-padded without changing frame alignment.

###### Resubmission after pause and Android lifecycle gaps

- The libusb callback remains publication-only: it records completion, while the worker consumes the signal, validates every packet, and alone decides whether a transfer may be resubmitted.
- A successful USB pause is a drain acknowledgement, not just a paused flag. The native pause call returns success only after all submitted audio OUT transfers have delivered callbacks. If the drain times out, fails, or is superseded by resume/stop, pause does not report success; the service therefore does not publish a paused state from that failed request.
- On resume, a ring that drained while paused is treated as dry once the worker is active again. The worker enters PCM rebuffering before it refills the ring and waits for the configured recovery watermark (or terminal EOF) before the next OUT submission. This prevents a delayed decoder/lifecycle wake-up from immediately submitting an undersized or stale buffer.
- Regression test `pause_resume_after_long_lifecycle_gap_rebuffers_before_resubmission` models a 30-second lifecycle/scheduler gap without a wall-clock sleep. It verifies callback drain acknowledgement, no submission while paused, recovery gating below the watermark, and FIFO payload submission at the exact watermark.
- `PlaybackService` intentionally treats ordinary application audio-focus loss as non-blocking (Flowery's documented mixing policy); focus callbacks only schedule call-mode checks. A call-mode interruption is handled separately and does not auto-resume on focus gain. Explicit Play is required after the interruption.
- The partial wake lock is held while the service state is `STATE_PLAYING`. For USB Direct pause, that state changes only after `player.pause()` succeeds, and the native pause succeeds only after submitted audio transfers drain. A rejected or timed-out pause leaves playback state and the wake lock unchanged.
- `PlaybackCoordinator.close()` performs engine teardown asynchronously and calls its completion callback only after `stopAndJoin()` confirms the playback worker has exited. `PlaybackService.onDestroy()` now captures the wake-lock reference and releases it from that completion callback, rather than releasing it immediately after scheduling close. This keeps the CPU awake while the worker pumps libusb cancellation callbacks and closes the native session. If teardown cannot be confirmed, the lock is intentionally not released by the callback path; safety takes precedence over a premature release.

###### Not yet established

- Host tests do not execute Android-gated libusb event handling or callback scheduling.
- The MP-9C physical capture in `PHYSICAL_DEVICE_TESTING.md` records eight USB Direct playback starts (four AB17X UAC1 and four JA11 UAC2, PCM24/48 kHz). All eight sessions reached `SESSION_CLOSE_NATIVE_DRAINED` after active disconnect or route-transition stop; no `SESSION_CLOSE_UNSAFE` or fatal teardown event was logged. Reconnects were followed by successful device re-enumeration and playback starts. This is physical evidence for the exercised close/drain path on these two DACs.
- The capture does not expose per-transfer callback counts or timing, and no USB bus analyzer was used. Measured pause latency and explicit physical Pause/Resume cycle traces remain unverified.
- The 750 ms pause timeout returns an error rather than claiming that pause completed while audio packets remain queued.
- The unsafe-teardown state is terminal for that session; a new stream cannot be started on a context with outstanding callbacks.
- The two-second timeout path is a safety fallback, not a successful teardown: it deliberately retains native resources if libusb cannot prove that callbacks are drained.
- Exact underrun behavior under real host-controller load and all DAC feedback implementations remains hardware-unverified.

The active-unplug/reconnect path has physical evidence for the tested AB17X and JA11 configurations. Remaining Android acceptance covers repeated play/pause/resume/seek/stop cycles, measured pause latency, forced non-disconnect transfer errors, and instrumentation that correlates submitted transfers with callback-drain completion before any buffer/user-data/session memory is released.

###### libusb 1.0.30 upgrade audit

- Android runtime library source is the official upstream libusb release archive, built by `scripts/build_android_libusb_shared.sh`; the default release is pinned to `1.0.30`.
- The Android build produces shared `libusb-1.0.so` libraries for `arm64-v8a` and `x86_64`. The Rust `libusb1-sys 0.7` crate supplies FFI bindings; it does not replace the separately packaged Android shared library.
- Android USB access continues to use the permission-authorized file descriptor owned by `UsbDeviceConnection`. Flowery sets `LIBUSB_OPTION_NO_DEVICE_DISCOVERY` before initialization and wraps the supplied descriptor with `libusb_wrap_sys_device()`. The Java connection must remain open until native transfers are drained and the libusb session is closed.
- No Rust FFI signatures or UAC transport semantics are changed by this version bump. UAC1/UAC2 descriptor interpretation, clock negotiation, alternate-setting selection, isochronous scheduling, feedback handling, and PCM conversion remain Flowery responsibilities.
- Upstream 1.0.30 includes an Android fix for intermittent `get_usbfs_fd()` failures and improved descriptor-parsing memory safety. These release notes do not establish that Flowery's supplied-fd path or every Android vendor kernel is free of access failures; device testing remains required.
- CI verifies the pkg-config version, shared-object SONAME, and ELF machine for both Android ABIs, then compiles the Rust native targets and packages the libraries in the APK.

###### Remaining validation after the version bump

Host unit tests and Android emulator tests cannot establish physical USB host-controller behavior. On real Android hardware, validate permission grant/revoke, open and close using the supplied descriptor, repeated reconnects, UAC1/UAC2 enumeration, active-stream unplug, cancellation callback draining, and sustained isochronous playback with feedback-enabled DACs. Record Android model, OS build, DAC identity, ABI, and logs for every result.



---

## Migrated source: `docs/UI_THEME.md`

##### UI Theme

Flowery uses a Soft Rose theme with simple list-based navigation and flat surfaces. The palette is applied at the application navigation root so the player, library, lyrics, settings, welcome screen, and dialogs share the same appearance. Light and dark color schemes provide corresponding rose tones.

The application navigation exposes the player, folders, lyrics, and settings. Audio settings expose three Android-managed output targets: AUX, built-in speaker, and Bluetooth.

###### Now-playing lyrics panel

When the lyrics panel is visible, its card background uses `MaterialTheme.colorScheme.primaryContainer` rather than sampling the current album artwork. This means the panel follows the active Soft Rose light/dark palette. Lyric text uses `onPrimaryContainer` for contrast.

The player renders timestamped LRC lines, visually emphasizing the active line and dimming surrounding lines.

###### Typography

Flowery bundles the Inter variable font from a pinned Google Fonts revision and applies it to all Material 3 typography roles and the Compose default text style. Android font fallback remains enabled for scripts and glyphs not covered by Inter, including CJK and other non-Latin writing systems. The font is generated into the build resources by the `downloadInter` Gradle task; builds require access to the pinned upstream font source unless the Gradle task output is already cached.

