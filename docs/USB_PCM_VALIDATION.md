# USB PCM validation matrix

This document separates byte-exact software evidence from formats and transport behavior that have not yet been verified.

### Streaming interface endpoint-layout validation

For each AudioStreaming alternate, the parser compares the interface
descriptor's `bNumEndpoints` value with the number of standard endpoint
descriptors observed in that alternate. A truncated endpoint descriptor
invalidates that alternate. A playback alternate must resolve to exactly one
isochronous OUT data endpoint; duplicate playback OUT endpoints and duplicate
feedback endpoint addresses are rejected rather than silently overwriting or
ambiguously pairing endpoints.

Feedback association is protocol-specific:

- **UAC1:** AudioStreaming data and synch endpoint descriptors use the 9-byte
  standard form. For asynchronous OUT, `bSynchAddress` must be nonzero and
  exactly match one IN synch endpoint address in the same alternate. The
  synch endpoint must be isochronous, use no synchronization type, have
  `bInterval=1`, a `bRefresh` exponent in the defined 1..9 range, and a zero
  `bSynchAddress`. UAC1 usage-type bits are reserved and must be zero.
- **UAC2:** AudioStreaming data and explicit-feedback endpoint descriptors
  use the 7-byte standard form. UAC2 has no `bSynchAddress`; explicit
  feedback is paired using USB endpoint-number matching (same endpoint
  number, opposite direction) within the same alternate. The feedback
  endpoint must be isochronous, have no synchronization type, and use
  Feedback usage type `01`.

For either protocol, asynchronous OUT must resolve to exactly one explicit
feedback endpoint. Dangling, mismatched, duplicate, or unreferenced feedback
endpoints invalidate the alternate. Adaptive and synchronous OUT endpoints
cannot carry an explicit feedback endpoint in that alternate. Reserved
endpoint attribute bits are rejected. Implicit feedback is not implemented
and is not advertised as supported.

These checks are structural parser validation and do not replace device-level
descriptor or USB bus-trace verification.

## Evidence levels

- **CI byte-exact (previous passing test run):** the decoder-to-PCM-encoder test completed successfully in GitHub Actions. This is software evidence only; it is not a physical DAC or USB bus capture.
- **Pending CI:** a test or implementation was added after the last completed test run, or a previous test failed and has since been corrected. Do not treat it as verified until CI passes on the current commit.
- **Not verified:** no end-to-end byte-exact test currently proves the complete path.
- **Hardware unverified:** no physical DAC validation or USB bus capture has been performed.

## USB Audio descriptor parser hardening

The UAC1/UAC2 AudioStreaming parser fails closed for malformed format
descriptors. UAC1 Type I discrete-rate descriptors must have exactly
8 + 3 * bSamFreqType bytes; continuous-rate descriptors must have the
14-byte form and a non-zero minimum not greater than the maximum. A truncated
or overlong rate list invalidates that AudioStreaming alternate rather than
leaving a partially parsed rate set available to the planner.

Truncated UAC1 AS_GENERAL, UAC2 AS_GENERAL, and UAC2 FORMAT_TYPE descriptors
also invalidate the affected alternate. The parser emits a warning and does
not expose that alternate as a playback candidate. Regression tests cover
truncated and overlong UAC1 rate lists, an inverted continuous range, and
truncated UAC2 format descriptors.

These are deterministic host-side parser tests. They do not replace checking
real device descriptors across full-speed, high-speed, and SuperSpeed hardware.

### Fixed-length AudioStreaming format descriptors

The parser requires the canonical fixed lengths for UAC1 AS_GENERAL (7 bytes),
UAC2 AS_GENERAL (16 bytes), and UAC2 FORMAT_TYPE (6 bytes). Both truncated and
overlong instances invalidate the affected alternate; trailing bytes are not
silently ignored as though the descriptor were canonical. Regression coverage
checks each overlong form and verifies that neither parsing nor PCM planning
exposes it as a playback candidate. This is descriptor hardening only and does
not replace inspection of descriptors emitted by physical DACs.

## UAC2 clock topology descriptor validation

The UAC2 clock-entity parser resolves the playback terminal's clock link through
Clock Selector and Clock Multiplier entities to candidate Clock Sources. It
rejects cycles, duplicate or zero clock entity IDs, dangling references,
unreadable multiplier controls, and selectors whose input control encoding is
absent or reserved. Selector control encodings are limited to 01 (read-only)
and 11 (host-programmable); 10 is reserved and is not treated as usable.

Clock Source and Clock Multiplier descriptors must have their defined fixed
lengths; Clock Selector length must match its advertised input-pin count.
Malformed short or overlong clock-entity descriptors fail closed. When a
selector exposes multiple legal inputs, the parser preserves each possible
clock path rather than silently selecting the first source. Runtime selection
and GET_CUR/GET_RANGE/SET_CUR behavior must still be validated against the
device's actual control responses.

These are host-side descriptor and topology tests. They do not prove that a
physical DAC's clock controls behave correctly or that a selected clock is
stable during playback.

## Physical UAC1 DAC descriptor regression fixture

The captured physical UAC1 configuration is preserved at
`native/tests/fixtures/uac1_dac_001f_0b23.hex`. It contains the exact 295-byte
raw descriptor blob captured from USB VID:PID `0x001f:0x0b23`; the test does
not synthesize or normalize the descriptor before parsing it.

The native regression test
`parses_and_plans_the_captured_physical_uac1_dac_descriptor` verifies:

- Device USB version 2.00, VID/PID, total raw descriptor length, and the
  277-byte configuration length.
- UAC1 identification and both stereo playback alternates.
- Alternate 1: 24-bit PCM / 3-byte subslot, 44.1/48 kHz, endpoint OUT
  `0x02`, synchronous isochronous, 576-byte maximum packet.
- Alternate 2: 16-bit PCM / 2-byte subslot, 44.1/48 kHz, endpoint OUT
  `0x02`, synchronous isochronous, 384-byte maximum packet.
- No explicit feedback endpoint on either synchronous playback alternate.
- Planner selection for 44.1 kHz / 16-bit and 48 kHz / 24-bit, including
  UAC1 sample-frequency control and the absence of UAC2 clock negotiation.
- Rejection of direct 96/192 kHz transport plans because those rates are not
  advertised by this descriptor. Higher-rate source playback must be
  resampled to an advertised output rate before USB transport.

This fixture-level regression protects the exact descriptor interpretation and
planner tuple observed during physical testing. It does not simulate USB
control transfers, host-controller scheduling, or audible output. The
corresponding physical result is recorded in
`docs/PHYSICAL_DEVICE_TESTING.md`.

## Format matrix

| Source format | Decoder representation under test | USB subslot | Status |
|---|---|---:|---|
| WAV PCM 16-bit | Symphonia typed output | 2 bytes | CI byte-exact on earlier test run |
| WAV PCM 24-bit | Symphonia typed output | 3 bytes | CI byte-exact on earlier test run |
| WAV PCM 32-bit | Symphonia typed output | 4 bytes | CI byte-exact on earlier test run |
| WAV IEEE Float 32-bit | F32 | 4 bytes | CI byte-exact on earlier test run |
| FLAC 16-bit | S32, valid bits left-aligned | 2 and 4 bytes | Pending CI; prior assertion incorrectly expected S16 |
| FLAC 24-bit | S32, valid bits left-aligned | 3 bytes | CI byte-exact on earlier test run |
| FLAC 24-bit | S32, valid bits left-aligned | 4 bytes | Pending CI |
| FLAC 32-bit | Not applicable to standard FLAC integer stream depth | — | Not a supported FLAC source depth |
| ALAC 16-bit | S32, valid bits left-aligned | 2 and 4 bytes | Pending CI; prior assertion incorrectly expected S16 |
| ALAC 24-bit | S32, valid bits left-aligned | 3 bytes | CI byte-exact on earlier test run |
| ALAC 24-bit | S32, valid bits left-aligned | 4 bytes | Pending CI |
| ALAC 32-bit | Must be confirmed against actual Symphonia decoder output | 4 bytes | Not verified |
| Other Symphonia codecs / sample formats | Must be measured per codec and bit depth | — | Not verified |

## Physical UAC1 DAC regression reference

The captured Full-Speed UAC1 DAC (VID:PID 0x001f:0x0b23) is a byte-exact
regression fixture at `native/tests/fixtures/uac1_dac_001f_0b23.hex`. The
295-byte capture contains an 18-byte device descriptor and a 277-byte
configuration descriptor. It exposes stereo PCM on AudioStreaming interface 1:

| Alternate | Output | Advertised rates | OUT endpoint | Synchronization | Max packet |
|---|---:|---|---|---|---:|
| 1 | 24 valid bits / 3-byte subslot | 44.1, 48 kHz | `0x02` | Synchronous | 576 bytes |
| 2 | 16 valid bits / 2-byte subslot | 44.1, 48 kHz | `0x02` | Synchronous | 384 bytes |

Both alternates use `bInterval=1`, advertise UAC1 endpoint sampling-frequency
control, and have no explicit feedback endpoint. That absence is valid for
these synchronous OUT alternates; it must not be generalized to asynchronous
UAC1 endpoints.

The 2026-12-15 physical run confirmed audible USB DAC output, seven successful
playback starts, and matching UAC1 `SET_CUR` / `GET_CUR` clock values at
44.1 and 48 kHz. Across 87 transfer-summary snapshots (56 at 44.1 kHz and 31
at 48 kHz), transfer errors, packet errors, zero-padded frames, and ring-dry
events were all zero. 96/192 kHz source material was converted to the DAC's
maximum supported 48 kHz output rate; native 96/192 kHz DAC output is not
claimed. Full tester notes and limitations are recorded in
[Physical Device Testing](PHYSICAL_DEVICE_TESTING.md#usb-direct--uac1-physical-dac-validation-2026-12-15).

Regression coverage spans descriptor parsing and adaptive planning:
- `usb_audio.rs` parses the captured descriptor and checks both alternates,
  endpoint geometry, synchronous mode, absent feedback, UAC1 rate control,
  exact 44.1/48 kHz 24-bit plans, and rejection of direct 96/192 kHz transport.
- `output_compatibility.rs` parses the same captured descriptor and verifies
  that 96/192 kHz, stereo, 24-bit source material selects the advertised
  48 kHz / 24-bit alternate with resampling required.

These tests protect descriptor interpretation and planner decisions. They do
not simulate physical USB transfers or replace repeat hardware testing.

## Explicit feedback cadence

UAC1 synch endpoints have a 9-byte descriptor with `bInterval=1` and
`bRefresh` in the range 1..9. The parser preserves `bRefresh` as the
feedback update cadence exponent; runtime feedback-value freshness uses
`2^bRefresh` milliseconds (2 ms through 512 ms). Transfer completion
deadlines and callback cadence diagnostics continue to use the endpoint's
1 ms polling interval. These are separate clocks and are not interchangeable.

UAC2 explicit feedback endpoints use their 7-byte descriptor's `bInterval`
instead. Runtime converts that USB 2.0 interval using the detected bus speed:
1 ms frame units at Full-Speed and 125 us microframe units at High-Speed.
The JNI contract carries an explicit protocol cadence mode and rejects
out-of-range or inconsistent mode/value combinations.

Native regression tests verify UAC1 `bRefresh=4` is retained when
`bInterval=1`, reject refresh values outside 1..9, and check conversion
boundaries at 2 ms and 512 ms. These tests validate host-side interpretation;
real feedback cadence still requires a physical DAC and controller test.

## USB 2.0 isochronous endpoint capacity boundaries

The endpoint capacity helpers distinguish USB Full-Speed and High-Speed
encodings. Full-Speed isochronous endpoints are limited to 1,023 payload bytes
per service interval and do not permit transaction-multiplier bits in
`wMaxPacketSize`. High-Speed endpoints permit up to 1,024 bytes per
transaction and encode one, two, or three transactions per microframe in bits
12:11; the reserved multiplier value and reserved upper bits are rejected.
The service period uses the USB 2.0 exponential `bInterval` encoding, with
1 ms frame units for Full-Speed and 125 us microframe units for High-Speed.
Only values 1 through 16 are accepted.

A combined endpoint-capacity validator checks the descriptor-derived interval
and the maximum payload against the required bytes per service interval.
Regression tests cover minimum/maximum interval exponents, reserved bits,
all legal High-Speed transaction multipliers, and exact/over-capacity payloads.

SuperSpeed is not treated as High-Speed. Its isochronous payload budget depends
on the SuperSpeed Endpoint Companion Descriptor, including
`wBytesPerInterval`; the USB 2.0 `wMaxPacketSize` calculation alone is
insufficient. SuperSpeed companion-descriptor parsing and runtime admission validation are now
implemented (Stage 37). This does not by itself establish end-to-end SuperSpeed
isochronous scheduling or physical controller/DAC behavior.

## Compatibility and finalized transport tuple identity

The adaptive USB planner has two distinct decisions: select a DAC-compatible
output PCM tuple, then finalize the USB AudioStreaming transport at the
clock-confirmed UAC2 rate. Before opening the native session, Flowery now
requires the finalized transport plan to match the compatibility plan in all
of these fields:

- AudioStreaming interface number, alternate setting, and OUT endpoint address;
- sample rate and channel count;
- valid bit depth and subslot byte width;
- wire data format.

This prevents a transport planner from silently selecting a different
alternate or endpoint that happens to support the same nominal PCM geometry.
DoP is checked as a 24-bit PCM carrier at the transport boundary while its
compatibility plan remains labelled DoP. Native DSD has its own descriptor and
metadata validation path and is not passed through this PCM invariant.

Kotlin regression tests reject mismatched interface, alternate, endpoint,
sample rate, channel count, bit depth, subslot, and wire format. These tests
validate the software planning contract; they do not prove that a physical DAC
accepts the selected alternate or that the active clock remains stable.

### Regression verification — finalized transport tuple

The regression suite includes explicit positive and negative cases for exact
interface/alternate/endpoint identity, sample rate, channel count, bit depth,
subslot width, and wire-format agreement. It also verifies the DoP boundary:
the compatibility tuple is labelled DoP while the AudioStreaming transport
tuple is validated as a 24-bit PCM carrier. The runtime computes the expected
wire format before invoking this invariant, so the validation receives a
well-defined format for PCM, PCM8, and IEEE-float transport.

After correcting the Kotlin declaration order, GitHub Actions run
`49137502621` on branch `try` completed successfully at commit
`e54abea5b1da888df73dc52d8a1024c701b5e56d`. The run passed native unit tests,
generated lyric-format fixture verification, Kotlin/JNI declaration checks,
Android background-test harness syntax validation, Android libusb 1.0.30
version/SONAME/ELF ABI checks, Rust Clippy for Android targets, native Android
target compilation, Android JVM unit tests, debug and release APK builds,
Android lint, and SQLite emulator instrumentation tests. The Kotlin tuple
regressions above are included in the Android JVM unit-test task.

This CI result verifies the software regression suite and build integration.
It does not replace physical DAC testing, USB bus capture, or confirmation of
the active hardware clock and endpoint behavior.

## USB packet payload path

The native worker now routes each decoded PCM chunk through `copy_pcm_into_packet` before submitting the libusb isochronous transfer. The helper validates whole-frame alignment, rejects chunks larger than the remaining packet capacity, and zero-pads a short final packet.

A host-side test exercises encoder output for WAV PCM 16/24/32 and Float32 through the packet payload helper. This validates the software payload assembly stage; it does not validate libusb URB completion, actual wire contents, endpoint clock behavior, or DAC rendering.

## Explicit-feedback clock acquisition

Asynchronous USB Audio OUT endpoints with an explicit feedback endpoint do
not begin audio submission from a single decoded feedback packet. The worker
requires three consecutive samples that pass packet-completion validation,
feedback decoding, nominal-rate tolerance, and the 2% per-sample stability
guard before treating the clock as locked.

A rejected abrupt sample resets the consecutive-stability count without
mutating the filtered rate estimate. The worker waits for three new stable
samples before initial submission or after stale-clock reacquisition. The
filtered estimate drives packet sizing; the raw decoded sample and packet
bytes remain diagnostic observations, not proof of the DAC's physical clock.

Native unit tests cover lock acquisition, outlier lock loss, and reacquisition.
The reacquisition simulation also requires the same three-sample lock as the
runtime worker; one or two fresh packets must not move the lifecycle into
re-priming or authorize audio submission. This is software policy validation only. Physical endpoint timing and clock
behavior remain hardware-unverified until tested with a USB DAC and, where
available, a USB bus trace.

## Bit-perfect acceptance criteria

Do not label a format or device bit-perfect until all applicable checks pass:

1. The exact source file's decoded sample codes are known and asserted.
2. Symphonia's concrete output variant and alignment are asserted for that codec and bit depth.
3. The USB encoder output matches the expected PCM bytes exactly.
4. The isochronous packet payload preserves those bytes and frame boundaries.
5. Runtime transfer completion reports full packet lengths without underruns or timeouts.
6. A physical DAC / USB bus capture confirms the negotiated format, sample rate, channel layout, and transmitted payload.

Until criteria 5-6 are met, report the result as **software byte-exact**, not end-to-end hardware bit-perfect.

## USB packet scheduling and underrun recovery

The fractional packet-frame scheduler uses a trial copy while preparing a
transfer. Its phase is committed only after the PCM queue supplies the
scheduled frames, so a failed fill attempt cannot consume service-interval
phase for a transfer that was never submitted.

When the isochronous ring becomes completely dry during active playback, the
worker enters a rebuffering state. It does not immediately submit a small
newly-arrived PCM fragment: it waits until the producer queue reaches a
two-transfer conservative watermark, then resumes submission. The watermark
uses the configured nominal sample rate and service interval with a 10%
packet-frame margin. End-of-stream is exempt so a final short tail can drain
without waiting for an unreachable watermark.

Host-side tests cover the rebuffering state transitions, watermark boundary,
idempotent dry notifications, and EOF tail escape. This reduces repeated
submit/empty cycles after a software queue underrun; it cannot eliminate
audible gaps that have already occurred while the USB ring was empty. Runtime
latency, controller scheduling, and DAC behavior still require physical USB
hardware testing.

## USB runtime transfer diagnostics

The periodic transfer summary reports transport-level transfer failures
separately from packet-level errors. `transferErrors` counts completed
libusb transfers with a non-success transfer status; `packetErrors` counts
individual isochronous packets with a non-success status or a length mismatch.
The two counters are intentionally independent because a transfer-level
failure can occur even when packet descriptors do not report packet errors.

Every isochronous OUT packet must report exactly its scheduled length. The
worker does not accept a transfer merely because the sum of actual packet
lengths equals the sum of requested lengths: each packet occupies a fixed
buffer region, so an overlength report in one packet cannot repair a short
neighboring packet. This rule applies regardless of transfer-ring depth.
Host-side regression coverage includes equal aggregate byte totals with
per-packet length mismatches and verifies that the transfer is rejected.

Host-side tests cover transfer-status classification and per-packet integrity.
Runtime counter values still require observation during physical playback
with a USB audio device.

## USB packet/recovery regression matrix

The worker's refill decision is tested as a composition of independent safety
barriers. Rebuffering, pause, cancellation, end-of-stream, stop, and terminal
worker failure must each prevent a new audio submission. Rebuffering is lifted
only by the PCM watermark policy (or the explicit EOF-tail exception).

Isochronous completion validation rejects a successful transfer callback that
contains no packet results. For non-empty results, every packet must report a
successful status and an actual length exactly matching its scheduled length;
a short packet or packet-level error fails the completion. Lazy completion
iteration stops at the first invalid packet and does not allocate a temporary
result vector.

The fractional packet scheduler is copied before a transfer is prepared. Tests
verify that discarding a failed-fill trial leaves the committed phase unchanged,
while committing a successful trial advances phase exactly once. This protects
the long-term service-interval frame sequence from queue starvation retries.

These host-side tests validate policy and arithmetic only. They do not model
USB host-controller scheduling, callback latency, bus contention, or a DAC's
clock implementation; those remain hardware validation requirements.

## USB runtime fault-injection regression

A deterministic host-side fault-injection matrix exercises transfer timeout,
device disconnect, packet timeout, and libusb event-loop failure. Each injected
terminal fault must preserve the first diagnostic when cleanup also fails,
mark the active worker/session as failed, prohibit reuse of that session, and
retain submitted-transfer resources if callback drain reaches its deadline.
An interrupted libusb event wait remains the explicit retryable exception.

This matrix injects failures into the pure lifecycle and completion-policy
helpers; it does not inject faults into a live libusb controller or emulate
Android USB detach timing. Real disconnect, timeout, callback ordering, and
reconnect behavior still require device-level testing.

## USB PCM queue wraparound stress regression

A host-side producer/consumer stress test transfers a deterministic PCM byte
sequence through the bounded SPSC queue using varying producer chunk sizes and
varying consumer read sizes. The sequence is long enough to exercise repeated
ring wraparound. The test checks frame alignment, bounded occupancy, complete
drain at EOF, and exact byte-for-byte ordering with no loss or duplication.

This validates queue transport under concurrent host threads. It does not
measure Android scheduler latency, decoder throughput under real workloads,
or USB endpoint behavior; those remain separate runtime and hardware checks.


## Explicit-feedback callback cadence diagnostics

The worker records the interval between accepted feedback callback completion
timestamps (not worker processing timestamps), the maximum observed interval,
and the count of intervals exceeding four times the descriptor-advertised polling
interval. The periodic transfer summary also reports average and maximum
feedback callback-to-worker dispatch latency and its sample count. This separates
USB callback cadence from delays in the worker event loop. A compact cadence
diagnostic is emitted every 64 accepted samples. The four-period threshold is an observability heuristic
that tolerates ordinary host scheduling jitter; it is not a USB compliance
verdict or proof of DAC clock quality. A zero/unknown expected interval does
not classify a callback as delayed. When the worker detects a stale feedback
clock and begins reacquisition, it clears the previous callback timestamp and
last-interval sample. The first accepted callback in the new clock epoch
establishes a baseline; it is not compared with the long recovery gap. The
maximum interval and delayed-interval count remain cumulative for the lifetime
of the stream, so earlier cadence anomalies are not erased by recovery.

## Explicit-feedback clock-lock submission gate

Both initial ring priming and steady-state refill use the same tested
submission predicate. Endpoints with an explicit feedback pipe require a
finite positive measured rate and a lock formed from three consecutive stable
samples. A measured rate without that lock cannot authorize audio submission.
Endpoints without an explicit feedback pipe continue to use the nominal
stream clock and do not require a feedback lock.

The native regression test covers missing, unlocked, locked, non-finite, and
zero-rate cases. This is a software gate consistency check; it does not
establish the physical DAC clock's stability or endpoint timing.

## Explicit-feedback transfer re-arm policy

The worker re-submits a completed explicit-feedback IN transfer only while the
stream remains active. The shared policy gate rejects re-arming during stream
cancellation, feedback-transfer cancellation, end-of-stream, or after a
terminal worker status. A successful feedback sample may update the clock
tracker before the next transfer is armed; malformed completions and decode or
clock-validation failures set a terminal error and therefore cannot restart
polling. Host-side regression tests exercise each shutdown barrier
independently. This verifies the software re-arm decision, not the physical
endpoint's polling cadence or host-controller behavior.


## Feedback callback dispatch latency validation

Callback-to-worker dispatch latency is computed only when the worker timestamp is not earlier than the callback completion timestamp. Invalid or non-monotonic timestamp pairs are excluded from the average, maximum, and sample count instead of being converted into a misleading zero-latency sample. Host-side tests cover a valid interval, equal timestamps, and reversed timestamps. Runtime values still require measurement on Android hardware under USB playback load.


## Callback timestamp sentinel safety

Transfer callback timestamps use zero as the unset sentinel. The monotonic callback clock therefore normalizes its first possible zero-microsecond reading to one, preventing a valid first completion from being mistaken for a missing timestamp or cadence baseline. This preserves elapsed intervals because the same normalized clock is used for callback and worker observations. A host regression test covers zero and nonzero values.


## Explicit-feedback upper clock bound

The nominal USB PCM format remains limited to 768 kHz. Explicit-feedback
validation permits a measured clock up to 110% of that nominal rate, so the
feedback tracker, packet scheduler, and endpoint-capacity calculation must all
accept and reserve up to 844.8 kHz. Clipping packet capacity or rejecting the
measured rate at the nominal 768 kHz ceiling would make the advertised +10%
tolerance internally inconsistent, especially at the maximum nominal rate.
Host regression tests cover the 844.8 kHz boundary; this is not a claim of
physical DAC validation.

## Transfer-ring and PCM-queue capacity invariant

The in-flight isochronous transfer ring is bounded by both its target buffering
duration and half of the PCM producer queue. The minimum four-transfer ring is
not allowed to override that queue budget. If a descriptor/rate combination
cannot fit four complete transfers within the configured queue budget, stream
startup fails closed before allocating or submitting USB transfers. Checked
arithmetic rejects overflow in transfer-duration and frame-budget calculations.
This prevents the ring planner from reporting a nominal queue bound that its
minimum-depth fallback would silently violate. The frame budget uses the
maximum accepted explicit-feedback rate (110% of nominal), rather than nominal
sample rate alone, because feedback validation permits that upper bound to
influence packet sizing. Host regression tests cover queue-budget conflicts,
the feedback-rate margin, and arithmetic overflow; physical endpoint scheduling
still requires DAC testing.


## Explicit-feedback packet-size boundary regression

The negotiated USB bus speed determines the exact explicit-feedback payload
size: 3 bytes at Full-Speed and 4 bytes at High-Speed. The runtime validates
this independently of the playback OUT endpoint's packet capacity and rejects
mismatched sizes, including High-Speed transaction-multiplier encodings. The
same pure validator is covered by native unit tests so the Android-only stream
startup path does not contain an untested duplicate rule. SuperSpeed playback admission now requires validated endpoint companion
metadata and a service-interval payload within the runtime's supported bound.
This companion gate is not a claim that SuperSpeed scheduling or physical DAC
playback has been validated.


## Stage 35 CI verification

The current software baseline on branch `try` is commit
`87f509a3414033cb422879f3e81c359b098eeb7a`. GitHub Actions run
`46608756783` completed successfully: native unit tests, Kotlin/JNI contract
validation, Android native target compilation, Android unit tests, and debug /
release APK builds all passed. This result does not substitute for physical
UAC1/UAC2 DAC testing or USB payload capture. At this Stage 35 baseline,
SuperSpeed companion handling had not yet been implemented; Stage 37 below
records the subsequent implementation and its current hardware-validation limits.


## Stage 36 malformed descriptor regression

Native tests exercise every truncated prefix of representative UAC1 and UAC2
descriptor streams, mutated descriptor length fields, and deterministic
malformed byte sequences. They assert parser panic-safety. UAC1 EP_GENERAL
class-specific endpoint descriptors must have exactly seven bytes; oversized
forms are rejected and cannot produce a playback plan. CI validates this
software behavior only; physical-device descriptor captures remain outstanding.

## Stale explicit-feedback tolerance after a sample-rate change

An asynchronous DAC may keep reporting the feedback value it measured during
the previous stream until it observes the new clock through incoming audio.
After a sample-rate change, the first feedback packets can therefore carry the
previous rate. Field logs from a UAC2 DAC showed 192 kHz and 96 kHz values
reported for a 44.1 kHz stream, which the nominal-rate tolerance (±10%)
correctly classifies as out of range.

Previously, the first such sample was terminal and the stream ended before any
audio packet was submitted. Because no audio was sent, the DAC never updated
its feedback value, and every later start at the same rate failed identically.

The worker now applies the following policy:

- An out-of-range sample is ignored, not fatal, while the clock is not locked
  and the stream is within `FEEDBACK_ACQUISITION_GRACE` (2 seconds) of its
  start. Audio continues to be primed at the nominal rate, which allows the
  DAC to measure the new clock and report a valid value.
- During the same grace period, a step change larger than the 2% stability
  guard resets the estimator instead of counting toward the abrupt-change
  limit. This covers a stale in-range value from a neighbouring rate, such as
  44.1 kHz followed by 48 kHz.
- After the clock is locked, or once the grace period has elapsed, an
  out-of-range sample remains a terminal error, so a DAC that permanently
  reports an unrelated rate is still rejected.

The first ignored sample is logged once per stream as
`USB_FEEDBACK_ACQUIRE_RETRY` with the rejection reason. Native unit tests cover
the grace-period boundary, the locked-clock exception, the stale-rate
signature, and estimator re-seeding. Behavior on physical hardware requires
re-testing with the DAC after each sample-rate change.

## PCM queue back-pressure

`PcmQueue` keeps two views of occupancy: the SPSC ring, which determines free
space, and an atomic frame counter used for capacity accounting and EOF
detection. The consumer releases ring space before it decrements the counter,
so the producer can briefly observe free ring space while the counter still
includes already-consumed frames. A strict push treated this window as a
capacity violation and ended playback with
`PCM producer exceeded the bounded queue capacity`. The failure was observed
after about one minute of 192 kHz / 24-bit playback.

`PcmQueue::try_push` now returns `Ok(false)` when the queue lacks room, and
`push_pcm_bytes_with_backpressure` waits one millisecond and retries the same
chunk. Misaligned input and writes after the terminal state remain errors. The
strict `push` wrapper still reports a full queue as an error for callers that
cannot wait. Native tests cover the full-queue result and a producer that
completes only after the consumer releases space.


## Stage 37 SuperSpeed isochronous companion validation

For SuperSpeed isochronous playback alternates, the parser now requires the
six-byte USB SuperSpeed Endpoint Companion Descriptor (descriptor type 0x30).
It validates the burst and Mult fields, rejects reserved bits and the
SuperSpeedPlus companion extension (not supported), and requires a non-zero
`wBytesPerInterval`. The endpoint's `wMaxPacketSize` must be in the legal
SuperSpeed range. The advertised service-interval payload must not exceed
`wMaxPacketSize * (bMaxBurst + 1) * (Mult + 1)`; malformed or over-capacity
companions invalidate the alternate rather than being silently ignored.

Runtime admission repeats the relevant metadata checks after the native
session reports SuperSpeed or SuperSpeedPlus. Missing or invalid companion
metadata causes the native session to be closed and playback admission to
fail closed. The runtime currently caps `wBytesPerInterval` at 48,000 bytes;
this is an application support limit, not the USB specification's theoretical
maximum. SuperSpeedPlus companion metadata is not supported.

Regression tests cover descriptor length/type, burst and Mult bounds,
reserved/unsupported fields, zero and over-capacity interval payloads,
oversized endpoint packet values, valid companion metadata, and runtime
admission boundaries.

CI run 47836068090 on branch `try` completed successfully, including native
tests, Kotlin/JNI validation, Android native compilation, and the Android
build/test workflow. This verifies the software parser and admission policy.
No physical SuperSpeed DAC/controller test or USB bus capture has yet been
performed, so SuperSpeed playback remains hardware-unverified.

## DAC-clock-confirmed PCM resampler regression

The compatibility planner now treats UAC2 and UAC3 AudioStreaming alternates
without descriptor sample-rate lists as provisional clock candidates. The
AudioControl Clock Source GET_RANGE remains authoritative; a provisional rate
must not be treated as a confirmed hardware rate. When a confirmed rate is
provided, the planner preserves it as the PCM output rate and records the
protocol-specific clock authority.

Regression coverage includes:

- A 44.1 kHz source on a 48 kHz-only UAC2 DAC: the compatibility plan selects
  48 kHz, marks resampling required, and the PCM output pipeline emits complete
  stereo 24-bit frames at the 48 kHz output timeline.
- A multi-rate DAC supporting 44.1 kHz and 48 kHz: a confirmed 44.1 kHz clock
  preserves the native source rate without resampling; a confirmed 48 kHz clock
  selects 48 kHz and requires resampling.
- UAC3 provisional and confirmed clock-rate planner cases, including the
  protocol-specific rate-authority labels.
- Existing reference-DAC tests continue to check bit-depth selection and
  output-frame / byte-count consistency.

The Android runtime probes the active UAC2/UAC3 clock path, closes the
provisional session, and re-enters planning with the confirmed output rate.
The rebuilt compatibility plan is required to preserve that exact rate; the
transport plan is then checked against the compatibility tuple (interface,
alternate, endpoint, rate, channels, bit depth, subslot, and wire format).
Final startup probes the clock again and rejects a changed rate rather than
starting a transport/resampler mismatch.

GitHub Actions run 49224469210 completed successfully on commit
`a3541471a52fd5bb89e67dc3e672cd78e6a7f9db`. Native unit tests, Android JVM
unit tests, Rust Clippy diagnostics, Android native compilation, debug/release
APK builds, lint, and SQLite emulator instrumentation tests passed.

This verifies the software planner, resampler output framing, runtime planning
guards, and Android build/test integration. It does not verify a physical DAC's
clock transition, actual endpoint timing, analog output, or USB bus payload.
Physical tests with a 48 kHz-only DAC and a multi-rate DAC, plus a USB bus
capture, remain required before declaring USB Direct hardware-ready.

## USB PCM startup prebuffer

The USB streaming worker now waits for the PCM decoder/resampler queue to
reach the same conservative reserve used by underrun recovery before it submits
the initial isochronous playback ring. This prevents playback from starting
while the producer is still priming its first output frames. The wait is
bounded to two seconds, observes stream cancellation and producer errors, and
fails startup rather than submitting an empty ring after a timeout. Short
streams are allowed to start with their available frames once the producer
reports EOF; an empty stream at EOF is rejected.

Regression tests cover reaching the prebuffer watermark, short-stream EOF,
empty EOF, timeout, and cancellation. These are software tests only: physical
validation must confirm that ordinary playback starts without
`USB_RING_DRY`, including resampled 96/192 kHz sources routed to a 44.1/48 kHz
UAC1 DAC. The change does not alter UAC1 descriptor parsing, endpoint
synchronization, clock negotiation, or UAC2 behavior.


## Feedback status semantics when an endpoint is not configured

The runtime status field `feedbackStale` now applies only when the selected
stream has an explicit feedback endpoint. If `feedbackEndpointConfigured=false`,
then `feedbackStale=false`: the absence of feedback samples is expected and is
not a stale-clock condition. This covers synchronous and adaptive endpoint
modes that do not use explicit feedback. For streams with an explicit feedback
endpoint, the existing 500 ms freshness threshold and feedback reacquisition
behavior are unchanged.

Native regression tests cover both cases: an absent endpoint never reports
stale, while a configured endpoint preserves the tracker's stale/fresh result.
The change affects diagnostics only; it does not alter endpoint selection,
clock negotiation, or packet scheduling. On the captured AB17X descriptor,
both playback alternates are synchronous (sync type 3) and have no feedback
endpoint, so `feedbackStale` is not applicable to those streams.


## MP-9B physical feedback and callback cadence observations (2026-12-20)

Source: [flowery-usb-sync.log](https://github.com/Waizusora/log/blob/main/flowery-usb-sync.log).
Six UAC2 JA11 sessions (PCM24 at 44.1, 48, 88.2, 96, 176.4, and 192 kHz)
used the configured explicit feedback endpoint. All six acquired feedback and
completed playback with natural EOF and successful stream-end status.

At stream startup, the first feedback poll sometimes returned a zero-length
payload (`received=0, expected=4`). The worker entered the existing
non-terminal `USB_FEEDBACK_ACQUIRE_RETRY` path and later accepted feedback.
One early 88.2 kHz sample was a stale neighbouring 48 kHz estimate and was
rejected during acquisition; subsequent samples converged. This is an observed
startup transient, not a steady-state transport error in this capture.

| Nominal rate | Last observed estimate | Maximum callback interval | Delayed intervals |
|---:|---:|---:|---:|
| 44.1 kHz | 44,058.656 Hz | 5.037 ms | 3 |
| 48 kHz | 48,000.000 Hz | 4.056 ms | 1 |
| 88.2 kHz | 88,105.144 Hz | 9.217 ms | 14 |
| 96 kHz | 96,000.000 Hz | 5.658 ms | 13 |
| 176.4 kHz | 176,260.269 Hz | 7.016 ms | 1 |
| 192 kHz | 192,000.000 Hz | 3.802 ms | 0 |

The descriptor-advertised feedback polling interval is 1 ms. The current
`feedback_interval_is_delayed` classification marks an interval delayed only
when it exceeds four descriptor periods (>4 ms); equality is not delayed.
The observed callback maxima and delayed counts therefore describe occasional
late observations, especially at 88.2/96 kHz. The capture does not establish
why those callbacks were late. Importantly, the corresponding transfer
summaries show zero transfer/packet errors, zero ring-dry events, zero PCM
queue waits, and zero-padded frames; all six streams reached successful EOF.
There is no evidence in this log that the delayed feedback callbacks caused
audio loss.

UAC1 AB17X uses synchronous data endpoints with no explicit feedback endpoint.
For those streams, `feedbackStale=false` means feedback is not configured and
not applicable; it must not be interpreted as a measured feedback lock.

No scheduler or delayed-interval threshold change is justified by this capture
alone. Keep the existing four-period classification and continue monitoring
callback cadence under additional host load. These observations are physical
runtime diagnostics, not a USB bus trace or analog measurement.


## MP-9E physical interactive-control transport observations (2026-12-24)

Source: tester-supplied Android logcat capture `log.log`, reviewed with the
physical listening result. The tested paths were AB17X UAC1 at PCM24/48 kHz
(Full-Speed, synchronous endpoint `0x02`; 96 kHz source resampled to 48 kHz)
and JA11 UAC2 at PCM24/96 kHz (High-Speed, asynchronous endpoint `0x04`,
feedback endpoint `0x85`). Clock readback was verified on both paths.

The capture contains 25 transfer-summary snapshots (12 UAC1 and 13 UAC2).
Every snapshot reports zero transfer errors, packet errors, zero-padded
frames, and ring-dry events; all 25 have matching expected and actual byte
counts. PCM queue waits were 2 in the UAC1 snapshots and 0 in the UAC2
snapshots. Volume writes were read back successfully for both channels on
both DACs.

Pause/resume telemetry includes 17 paused idle-wait observations and 10
resume-rebuffer/recovery pairs. The event counts are log observations, not a
verified count of independent manual control cycles. The tester reported
smooth audible output without clicks, dropouts, or pauses.

**Do not interpret the log as entirely error-free.** The JA11 feedback
endpoint returned two zero-length startup packets and entered the retry path;
later feedback samples were observed. One subsequent JA11 stream terminated
with feedback transfer status 5 after 6,257 completed transfers
(`USB_STREAM_END status=-1`). The cause is not established by this capture.
The tester did not hear an interruption, but the event remains a tracked
transport diagnostic rather than a clean stream-end pass.

The capture records 12 normal stop endings (`status=0`, `error=none`),
one feedback-error ending, six session-open events, and five native-drain
markers; the final playback session is still active at the end of the capture.
No unsafe-close marker appears. These observations support the tested
interactive behavior and the five recorded native drains, but they do not
prove teardown completion for the final active session.

This evidence is limited to the captured physical sessions. It does not
replace USB bus analysis, electrical/analog loopback, or independent
bit-perfect output verification.
