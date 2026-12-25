# DSD physical test plan

## Scope and current gate

DSD-to-PCM USB rate selection prefers 88.2 kHz when the DAC advertises it, then 44.1 kHz, then 48 kHz.


This plan covers DSD playback on the UAC2 DAC separately from the completed PCM
validation. The DAC's stated DSD capability is DSD128; the available sample
library contains only three free sample files. Test only a source that Flowery
identifies as DSD128. Do not infer support for DSD256 or other rates.

The current UAC2 Native DSD production profile registry is deny-by-default and
empty (`VALIDATED_PROFILES`). A UAC2 RAW_DATA descriptor is not sufficient to
select Native DSD: it does not define bit order, channel packing, word alignment,
or the DSD-to-USB-clock ratio. The native transfer boundary requires an exact
validated VID/PID/interface/alternate profile and rechecks the descriptor
snapshot and clock metadata.

Therefore, **do not treat Auto-mode DSD-to-PCM fallback as Native DSD success**.
If the diagnostic reports `USB_DSD_DIRECT_PIPELINE mode=native-uac2-profile`,
the native UAC2 transport path was selected. If it reports `mode=pcm`, only
DSD decoding and PCM fallback were exercised.


## D3 explicit Pcm rate preference — 2026-12-18

After preferring 88.2 kHz when the DAC advertises it (then 44.1 kHz, then 48 kHz):

- JadeAudio JA11 (UAC2): `USB_DSD_PCM_RATE_PREFERENCE preferredHz=88200 selectedHz=88200`
  with stable 88.2 kHz 24-bit USB PCM, verified clock, and zero transfer errors.
- AB17X (UAC1): DSD→PCM at 44.1 kHz through EOF.

This closes the DSD-to-PCM physical matrix for the tested devices. Native DSD
remains gated by an empty production profile registry.

## AAudio DSD→PCM (phase D1) — 2026-12-15

Reconfirmed on the host speaker path without a USB DAC. Diagnostics reported
`backend=AAudio`, decoded and output rate 88.2 kHz, signed PCM 24-bit, and zero
callback underruns / xruns during continuous play across track changes. This
satisfies the non-USB DSD decode gate before USB Auto evaluation.

## Latest physical DSD log baseline — 2026-12-15

Evidence source: [flowery-dsd.log](https://github.com/Waizusora/log/blob/main/flowery-dsd.log).
The user confirmed that this is the same DAC as the UAC2 PCM log:
VID:PID `0x2972:0x0102`.

### DSD128 sample

- Source: `decaud-goldberg-var5-dsd128.dsf`.
- Actual selected path: `USB_DSD_PCM_PIPELINE` / `dsd_pcm_decimator`.
- USB output: stereo PCM 24-bit / 88.2 kHz, alternate 2, 3-byte subslot.
- Clock Source entity 6: requested and active 88.2 kHz; clock readback verified.
- Feedback: locked after the startup acquire/retry path.
- Natural EOF: `status=0`, `error=none`, 94,307 completed transfers,
  8,308,440 played frames (about 94.2 seconds).
- Captured transfer summaries: expected and actual byte counts match;
  transfer errors, packet errors, zero-padded frames, and ring-dry events are
  all zero.
- `bitPerfectCandidate=false`, as expected after DSD-to-PCM conversion.

This is a successful physical DSD128 decode and PCM fallback playback. It is
not Native DSD128 or DoP128. The latest log contains no
`USB_DSD_DIRECT_PIPELINE` event.

### Other sample files in the same capture

The DSD256 and DSD64 tracks also reached natural EOF through the PCM 24-bit /
88.2 kHz path. These observations validate PCM fallback/decoder playback only.
DSD256 is outside the DAC's stated DSD128 limit and is not a supported direct
transport target for this DAC.

The descriptor snapshot in this DSD log is 506 bytes and identifies the same
VID:PID `0x2972:0x0102`. It exposes three stereo Type I PCM alternates for
16-, 24-, and 32-bit output, but no UAC2 RAW_DATA/Native DSD alternate. This is
consistent with the manufacturer's statement that JA11 supports DoP64/128 but
not Native DSD. The official JA11 FAQ and quick-start guide specify PCM up to
384 kHz/32-bit and DSD up to DoP128:
https://www.jadeaudio.com/details?_l=en&article_id=178

The previous 192 kHz conclusion was incorrect: the physical PCM test matrix
only exercised rates through 192 kHz; it did not establish the DAC's maximum
Clock Source range. The captured playback logs show successful clock
negotiation at requested rates such as 88.2 kHz and 192 kHz, but do not retain
the raw Clock Source GET_RANGE response. Because UAC2 AudioStreaming
descriptors do not enumerate sample rates, DoP128 feasibility remains
unverified until the live Clock Source GET_RANGE confirms exactly 352.8 kHz.
Do not infer the range ceiling from the highest rate previously tested.

The captured high-speed 24-bit alternate has a 294-byte OUT packet budget
(`wMaxPacketSize=0x0126`) and a 125 us service interval. Flowery's packet
capacity rule reserves +10% for explicit feedback. At a 352.8 kHz DoP128
carrier, stereo 24-bit requires exactly 49 frames × 2 channels × 3 bytes =
294 bytes per service interval. A native regression test now verifies that
this exact endpoint budget passes and a one-byte-smaller budget fails. This
establishes packet-scheduler capacity, not Clock Source support or physical
DoP playback.

The DoP encoder, serializer, Rust producer, and production capability gate are
connected. Android calls `nativePlanUsbDop`; the planner requires an exact
descriptor-backed PCM Type I DSD/16 carrier tuple, and startup revalidates the
connected VID/PID and descriptor snapshot before clock negotiation and transfer.
This is implementation evidence, not physical qualification. A later D2
physical test recorded an Auto-selected DoP carrier on the JA11 with locked
feedback and zero transfer errors (see `PHYSICAL_DEVICE_TESTING.md`, DSD phase
D2–D3). That run used the legacy **Allow DoP in Auto** setting, which has since
been removed. The current Auto policy attempts descriptor-validated DoP after
Native DSD capability detection fails for DSD64/128. The prior evidence does not
include the raw 352.8 kHz Clock Source GET_RANGE response or enough source-rate
detail to independently certify DoP128 specifically. Treat it as a limited
functional Auto DoP PASS on the JA11, not a general DoP128 qualification or
physical validation of the revised selection policy.

## Transport feasibility

- **Native UAC2 DSD:** blocked until the DAC's exact profile is qualified and
  deliberately added to the production registry. Required profile fields:
  VID/PID, streaming interface, alternate setting, channels, subslot bytes,
  valid bits, packing, bit order, and clock divisor. The descriptor SHA-256,
  packing evidence, bit-order evidence, clock-ratio evidence, and physical test
  evidence must be retained with the qualification record.
- **DoP128:** requires a 352.8 kHz PCM carrier (`DSD rate / 16`), 24 valid bits,
  a 3- or 4-byte subslot, matching channels, and no resampling or conversion.
  The currently recorded PCM capability ceiling is 192 kHz, so DoP128 is not
  presently established as feasible. Do not force a lower carrier rate.
- **DSD-to-PCM:** supported as a fallback path. Its successful playback is a
  decoder/fallback test and must be labelled PCM output, not DSD transport.

## Stage 1 — evidence capture, no Native DSD claim

1. Connect the DAC and grant USB permission.
2. Clear Logcat:
   ```sh
   adb logcat -c
   ```
3. Open Flowery's USB Direct device information and capture the raw USB
   descriptor snapshot and device identity (VID/PID, interface and alternate
   settings, endpoint attributes, packet size, interval, and clock topology).
4. Select the DSD128 sample and confirm the source information reports the
   expected DSD rate and channel count. Record the filename/container (DSF or
   DFF) and whether the file is DST-compressed.
5. Start playback in Auto mode for a short observation. Capture:
   ```sh
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > flowery-dsd128-auto.log
   ```
6. Record the selected transport mode, output label, negotiated clock rate,
   feedback confidence, transfer counters, and any fallback warning.
7. If Auto falls back to PCM, stop here for transport qualification. Record it
   as DSD-to-PCM fallback only; do not report Native DSD or DoP PASS.

## Stage 2 — explicit DoP128 capability test

The JA11 manufacturer explicitly specifies DoP128 and PCM up to 384 kHz, so
352.8 kHz is a valid target to investigate. However, Flowery's existing
physical logs do not include the raw Clock Source GET_RANGE response. This
stage must establish the live capability instead of inferring it from the
highest PCM rate previously tested. A planner rejection is correct only if the
live range excludes 352.8 kHz; do not force a lower carrier rate.



Auto mode evaluates Native DSD first. If no usable Native DSD candidate is
available, it evaluates DoP only for DSD64/DSD128 and only when **Allow DoP in
Auto** is enabled (disabled by default); otherwise it selects DSD-to-PCM. If a
Native DSD candidate passes planning but its runtime startup later fails
recoverably, the current fallback retries through PCM rather than re-running
DoP selection. The 2026-12-15 DSD128 fallback capture reports the PCM path and contains no
DoP pipeline event, so that capture remains a PCM result only. A later limited
Auto DoP functional PASS on JA11 is recorded separately in
`PHYSICAL_DEVICE_TESTING.md`; it does not retroactively change the earlier log.

1. Confirm that the DSD128 source metadata reports the intended DSD rate and
   channel count.
2. Set the DSD USB output preference explicitly to **DoP** (not Auto or PCM).
3. Clear Logcat, then attempt playback using only the DSD128 sample:
   ```sh
   adb logcat -c
   # Start the DSD128 sample in Flowery with DSD USB output = DoP.
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > flowery-dsd128-dop.log
   ```
4. The planner must find an exact PCM Type I alternate at
   `DSD rate / 16` (352.8 kHz for the usual 5.6448 MHz DSD128 source), 24 valid
   bits, 3- or 4-byte subslot, matching channels, supported explicit feedback,
   and no resampling, bit-depth conversion, sample-format conversion, or
   channel mapping.
5. Require the live Clock Source GET_RANGE to include exactly 352.8 kHz, and
   record the raw response, decoded MIN/MAX/RES subranges, and any multiplier
   ratio. If the range excludes 352.8 kHz, stop and record a capability
   rejection; do not force a lower rate or reinterpret PCM fallback as DoP.
6. If the plan is accepted, verify the output label
   `DoP 1.1 · 24-bit carrier`, diagnostic
   `USB_DSD_DIRECT_PIPELINE mode=dop`, the exact carrier rate, locked feedback,
   and clean transfer counters. Begin with a short run before any longer soak.

A DoP128 PASS requires the exact DoP mode and carrier tuple plus clean physical
playback. A DSD file playing through `USB_DSD_PCM_PIPELINE` is not a DoP result.

## Stage 3 — profile qualification for a DAC exposing Native UAC2 DSD

Do not add a production profile until all of the following are known from
independent evidence:

- Exact connected VID/PID and raw configuration-descriptor SHA-256.
- Exact UAC2 RAW_DATA alternate, channel count, subslot size, valid-bit width,
  endpoint, packet capacity, and service interval.
- Per-channel word packing and byte order.
- DSD bit order.
- DSD-to-transport clock divisor and the expected transport clock.
- Clock Source/Selector/Multiplier path and live GET_RANGE / SET_CUR / GET_CUR
  verification behavior.

The profile manifest's `physical_verified` status is a qualification record,
not a way to bypass the production registry. Keep the profile deny-by-default
until descriptor, serializer, clock, and physical evidence all agree. Never
guess packing, bit order, or clock divisor from a filename or a generic DAC
specification.

## Stage 4 — controlled DSD128 physical test (only after Stage 3)

After the exact Native UAC2 profile is implemented and CI passes:

1. Use one known-good DSD128 sample from the available files. Keep PCM testing
   out of this run so the result remains attributable to the DSD path.
2. Clear Logcat, start playback, and confirm the output label is
   `Native DSD · UAC2 profile`.
3. Confirm the diagnostic reports
   `USB_DSD_DIRECT_PIPELINE mode=native-uac2-profile`, the expected source
   DSD rate, the profile-derived transport rate, and verified clock state.
4. Listen for continuity and artifacts; do not change sample rate, route, or
   output mode during the run.
5. Capture the log with the command from Stage 1. Stop playback normally and
   confirm `USB_STREAM_END status=0 error=none`, no transfer/packet errors,
   no zero-padded frames, and no ring-dry events.
6. Repeat with a longer uninterrupted run only after the short run passes.

A Native DSD128 PASS requires both the expected Native UAC2 mode and clean
physical playback/transport evidence. A PCM fallback, DoP mode, successful file
decode, or an output label alone does not satisfy this criterion.

## CI and regression requirements

Before and after adding a profile, CI must pass:

- Native DSD parser/serializer/profile and metadata tests.
- UAC2 descriptor and clock-topology tests.
- Native Android target compilation and JNI contract validation.
- Android unit tests and lint.

Add regression fixtures for the exact descriptor and profile tuple. Test
negative cases for wrong VID/PID, interface/alternate, descriptor digest,
packing, bit order, clock divisor, feedback association, and clock readback.
Physical tests supplement these checks; they do not replace them.


## Stage 5 — DSD-to-PCM fallback rate qualification (44.1 / 48 kHz)

This stage is separate from Native DSD and DoP qualification. A DSD source
playing through `USB_DSD_PCM_PIPELINE` is a PCM fallback result.

### 5A — 44.1 kHz preferred path

The 2026-12-16 physical capture in
[flowery.log](https://github.com/Waizusora/log/blob/main/flowery.log)
establishes a UAC1 DSD128-to-PCM 24-bit / 44,100 Hz PASS for VID:PID
`0x001F:0x0B23`. The descriptor snapshot offers both 44,100 and 48,000 Hz,
so the planner correctly prefers 44,100 Hz. The capture reached natural EOF
with verified UAC1 SET_CUR/GET_CUR and zero transfer, packet, padding, or
ring-dry errors. Do not use this dual-rate device to claim the 48 kHz-only
fallback path was physically tested.

### 5B — 48 kHz-only fallback path

Use a DAC/alternate whose selected PCM Type I format supports 48,000 Hz but
does not offer 44,100 Hz. Do not force an unsupported rate and do not disable
descriptor validation to manufacture this scenario. If the DAC advertises
both rates, the 44.1 kHz preference should win and that run does not qualify
as a 48 kHz fallback test.

1. Record the exact VID/PID, UAC version, selected streaming interface and
   alternate, endpoint attributes, packet capacity, and the full advertised
   sample-rate list (or UAC2 Clock Source GET_RANGE response).
2. Confirm that the selected stereo PCM alternate supports 24-bit integer PCM
   and 48,000 Hz, and that no selected alternate supports 44,100 Hz.
3. Use the same known-good DSD128 sample used for the 44.1 kHz baseline.
   Record its original DSD rate and channel count before playback.
4. Clear Logcat and start USB Direct playback in Auto or PCM mode:
   ```sh
   adb logcat -c
   # Start the DSD128 sample in Flowery.
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > flowery-dsd128-pcm-48k.log
   ```
5. Require the selected compatibility tuple, USB transport plan, session
   startup, and clock readback all to identify exactly 48,000 Hz. The DSD
   decimator is expected to produce 44,100 Hz and the stateful PCM resampler
   must convert 44,100 -> 48,000 Hz before 24-bit USB packing.
6. Require the output mode to remain PCM. Do not accept
   `USB_DSD_DIRECT_PIPELINE mode=dop` or a Native DSD event as evidence for
   this test.
7. Play to natural EOF. Require `USB_STREAM_END status=0 error=none`,
   matching expected/actual byte counts, and zero transfer errors, packet
   errors, zero-padded frames, and ring-dry events. Inspect the log for
   underruns, clock rollback, endpoint restart, or unexpected rate changes.
8. Repeat with a longer uninterrupted run only after the first run passes.

A 48 kHz physical PASS requires all three rates to be unambiguous in evidence:
original DSD source rate, 44,100 Hz decimator intermediate rate, and exact
48,000 Hz USB/clock output rate. A successful host test or a DAC descriptor
that merely lists 48 kHz is not physical playback qualification.

### 5C — software regression coverage

The Rust regression suite covers DSD64/128/256 decimation to 44,100 Hz,
44,100 -> 48,000 Hz resampling, chunk-boundary invariance, EOF filter flushing,
and the USB byte-producer boundary. The 48 kHz integration test verifies
stereo 24-bit subslot alignment, the exact intermediate/output rates, and
output frame count against the DSD source duration for all three DSD rates.
These tests do not replace Stage 5B physical validation.
