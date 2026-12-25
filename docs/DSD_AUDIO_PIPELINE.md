# Flowery DSD Audio Pipeline

## Scope

This document tracks the native Rust DSD pipeline and its Android USB/AAudio
output integration. Host CI validates software behavior; physical DAC validation
remains outstanding.

## Production dependencies

| Crate | Pinned version | Purpose | License |
| --- | --- | --- | --- |
| `dsd-file` | 0.1.0 | Streaming DSF and DSDIFF/DFF reader | MIT OR Apache-2.0 |
| `dsd-dst` | 0.1.0 | Lossless DST frame decoding to raw DSD | MIT OR Apache-2.0 |
| `dsd-pcm` | 0.1.0 | DSD-to-PCM FIR decimation and DoP 1.1 packing/unpacking | MIT OR Apache-2.0 |

`dsd2pcm` is not a production dependency. It may be consulted as an independent
algorithm/reference implementation during later validation, but it is not part
of the runtime dependency graph.

## Container reader contract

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

## DST decoder contract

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

## Output routing contract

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

### DoP USB planning and compatibility contract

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

## DSD source and UAC2 clock diagnostics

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
## DSD-to-PCM rate selection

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

## USB and Android output integration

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

See [UAC2_NATIVE_DSD_INTEGRATION.md](UAC2_NATIVE_DSD_INTEGRATION.md) for the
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

## Current implementation status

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


## Automatic DoP selection regression contract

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


## USB Feature Unit volume and bit-preserving transports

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


## Physical DSD-to-PCM fallback — 2026-12-16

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

## Rate preference for USB DSD-to-PCM

DSD-to-PCM USB rate selection prefers 88.2 kHz when the DAC advertises it, then 44.1 kHz, then 48 kHz.

