# Adaptive DAC Compatibility

## Scope of the first implementation stage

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

## Selection policy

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

## Preserve the source sample rate before converting precision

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

## Bit-perfect assessment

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

## UAC2/UAC3 clock multiplier control validation

Clock Multiplier numerator and denominator controls accept only readable
UAC2/UAC3 encodings: `0b01` (read-only) and `0b11` (read/write). Absent
(`0b00`) and reserved (`0b10`) encodings are rejected before any `GET_CUR`
request. UAC3 uses its 32-bit `bmControls` layout and UAC3 entity descriptor
subtypes while retaining the corresponding clock request semantics.

## Validation and follow-up

### Android AAudio negotiated stream contract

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

## Rate authority and confirmation

The compatibility planner records a `rate_authority` for the selected output rate:

| Authority | Meaning |
| --- | --- |
| `descriptor_discrete` | The rate appears in a UAC1 discrete sample-rate list or an equivalent advertised list. |
| `descriptor_continuous` | The rate lies in a UAC1 continuous sample-rate range. |
| `provisional_uac2_clock` | UAC2 AudioStreaming descriptors do not carry sample rates. The planner accepts the source rate provisionally; USB Direct startup must confirm it through the resolved Clock Source `GET_RANGE` (and `SET_CUR`/`GET_CUR` when the source is host-programmable). |
| `provisional_uac3_clock` | UAC3 AudioStreaming descriptors do not carry sample rates. The planner accepts the source rate provisionally; startup must confirm it through the resolved UAC3 Clock Source path. |
| `uac3_clock_range` | The selected rate was confirmed by the UAC3 Clock Source range/clock negotiation path. |

A UAC2 or UAC3 provisional plan may still report `bit_perfect=candidate` when channels, valid bits, and sample representation match. After clock negotiation completes, the session status demotes the candidate when the active source rate does not equal the selected output rate or when confirmation did not reach a verified or read-only-matched confidence level.

## Session confidence model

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


## UAC1 continuous sample-rate ranges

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

## Feedback association scope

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

### Asynchronous feedback priming

UAC1/UAC2 asynchronous OUT with an explicit feedback endpoint may begin isochronous
OUT transfers at the negotiated nominal sample rate while the feedback clock is
still acquiring. Packet sizing switches to the measured feedback estimate once the
tracker locks. Feedback completion failures before lock are retried without failing
the stream; failures after lock remain terminal.

## SuperSpeed USB Audio (P3)

When the negotiated libusb bus speed is SuperSpeed or SuperSpeed Plus, the
isochronous scheduler uses 125 µs service-interval units and four-byte
high-speed-style feedback packets. Configuration parsing records SuperSpeed
Endpoint Companion (`bDescriptorType = 0x30`) `wBytesPerInterval` values and
prefers them as the per-interval payload budget so burst capacity is not
under-counted relative to the base endpoint `wMaxPacketSize`.

## USB Audio Class 3.0 (UAC3)

Configuration parsing recognizes Audio class protocol `0x30`. UAC3
AudioStreaming alternates use the 23-byte AS_GENERAL descriptor for Type I
PCM geometry (`bmFormats`, `bSubslotSize`, `bBitResolution`) and resolve
channel counts from Cluster high-capability headers (`bDescriptorSubtype =
0x47`) referenced by `wClusterDescrID`. Endpoint and explicit/implicit
feedback association follow the UAC2 rules. Sample rates remain clock-sourced;
planning accepts the host rate without issuing UAC2-layout clock controls
until a dedicated UAC3 control path exists.

## UAC3 clock control runtime

UAC3 Clock Source, Selector, and Multiplier entities are resolved from the
AudioControl interface (protocol `0x30`). Frequency CUR/RANGE transfers reuse
the UAC2 request codes (`0x01` / `0x02`) with entity-indexed `wIndex` layout.
Descriptor subtypes differ from UAC2 (`0x0B` source, `0x0C` selector, `0x0D`
multiplier) and `bmControls` fields are 32-bit; the host programmability bits
for sample frequency remain in the low pair and drive the existing negotiation
path (`negotiateUac2Clock`).


## UAC1 AudioStreaming IN data endpoints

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
