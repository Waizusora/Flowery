# USB DAC bit-perfect path audit

This audit covers Flowery's native USB Audio playback path on the `try` branch.
It describes transformations performed by Flowery before submitting isochronous
USB transfers. It does not certify the DAC hardware, USB host controller, or
analog output.

## Data path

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

## Format behavior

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

## UAC1 continuous sample rates

When a UAC1 alternate advertises a continuous sample-rate range, Flowery selects
a rate inside that range only if endpoint sampling-frequency control is present,
issues UAC1 endpoint `SET_CUR` for that rate, and schedules isochronous packets
at the selected rate. This path does not resample inside the USB transport; any
source-to-output rate change is performed by the adaptive PCM pipeline before
packing.

## USB format and clock negotiation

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

## UAC2 Native DSD profile boundary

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

## Isochronous service interval

- The runtime and pure packet scheduler share one USB 2.0 `bInterval`
  conversion: the period is `2^(bInterval-1)` bus intervals.
- Full-Speed uses 1 ms frames; High-Speed uses 125 μs microframes. Therefore,
  Full-Speed `bInterval=3` is 4 ms, not 3 ms. Values outside 1–16 are rejected.
- Regression tests cover the Full-Speed exponent (including the upper descriptor
  value) and the High-Speed microframe period. This is descriptor/scheduler
  validation; actual controller scheduling still requires hardware testing.

## Asynchronous playback feedback association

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

## Explicit feedback transfer lifecycle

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

## Hardware volume (UAC Feature Unit)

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

## Android routing and volume isolation

- `FloweryPlayer` routes a detected USB output to `UsbNativePlaybackSession`
  and returns before opening the AAudio stream. AUX, speaker, and Bluetooth
  continue through Android-managed AAudio output.
- The USB route does not call the AAudio output-volume callback. System media
  volume changes and software ducking are bypassed while direct USB playback is
  active; the reported USB volume is unity gain.
- Unit tests cover the route-aware volume policy, including unity gain during
  ducking on USB and the existing ducking behavior on Android-managed routes.

## Scope and remaining verification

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


### Pause/stop concurrency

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

### Transfer allocation ownership and cleanup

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

### Cancellation callback drain ordering

The runtime now uses one shared `all_transfer_callbacks_observed` gate before treating the audio/feedback transfer set as drained. A successful `libusb_cancel_transfer` request and `LIBUSB_ERROR_NOT_FOUND` are both requests/results, not proof that the callback has been observed. Each slot remains marked submitted until its callback signal is consumed by the worker. The drain gate therefore remains closed while any audio or feedback slot is still submitted, independent of callback completion order. Deterministic unit tests cover out-of-order audio completions, a pending feedback callback after all audio callbacks, and cancellation results that must not be mistaken for completion. This is software-level lifecycle validation, not physical USB hardware validation. The worker now classifies the drain as `Draining`, `Drained`, or `TimedOutRetain`; observing every callback takes precedence even if the deadline has elapsed. A timeout with any callback outstanding enters a distinct terminal status and exits through slot drop guards, which intentionally retain the transfer allocation, callback-visible buffer and signal, and an `Arc` reference to the libusb session. Tests cover the timeout boundary, callback completion at/after the deadline, and drop probes proving those allocations remain alive after the timeout decision. This validates the software ownership policy only; it does not emulate a real libusb host-controller callback that never arrives. The lifecycle guard is sticky: a worker join timeout, worker panic, transfer-drain timeout, or previously unsafe session all classify the Android USB connection as requiring retention. `stop_worker_locked` keeps the libusb registry entry and Java-owned fd in that state; repeated `close_session` calls continue to fail without removing the session, and restart/seek are rejected. Unit tests exercise the sticky classification across initial stop and repeated close conditions. This remains a pure lifecycle-policy test rather than an Android fd or physical-device integration test.


## Stage 35 software verification snapshot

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

### Subsequent physical validation update — 2026-12-15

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


## Stage 36 descriptor parser hardening

The descriptor parser is covered by prefix-truncation checks for UAC1 and UAC2
fixtures, malformed descriptor-length mutations, and deterministic malformed
byte sequences. The parser must return a result or warning without panicking.
UAC1 AudioStreaming class-specific endpoint descriptors (EP_GENERAL) are
required to use their canonical seven-byte length; oversized descriptors are
rejected instead of being partially interpreted. These are host-side software
regressions and do not replace testing against physical DAC descriptors.

## Stage 37 UAC2 Native DSD clock-topology metadata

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
[UAC2_NATIVE_DSD_INTEGRATION.md](UAC2_NATIVE_DSD_INTEGRATION.md).
