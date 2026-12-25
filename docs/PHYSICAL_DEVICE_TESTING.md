# Physical Device Testing

## Tested

Physical-device results updated through 2026-12-24 (phase checklist 1–8 and DSD D1–D3 closed for the tested DACs).

### Speaker

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### Wired (AUX)

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### Bluetooth

- Playback: PASS
- Pause and Resume: PASS
- ReplayGain: PASS
- Gapless playback: PASS

### USB Direct — UAC2

- Playback: PASS
- Play and Pause: PASS
- Pause/Resume repeated-cycle test: PASS (6 cycles; 2026-12-07)
- Next/Previous track navigation: PASS (8 NEXT and 8 PREVIOUS actions; 16 track transitions; 2026-12-07)
- Gapless playback: PASS
- ReplayGain bypass: PASS

ReplayGain bypass is the expected USB Direct behavior and preserves the unmodified audio path.

#### Pause/Resume test record — 2026-12-07

The tester completed six consecutive Pause/Resume cycles during USB Direct UAC2 playback and reported normal audible playback without noise. The test was reported complete; no repeat was requested.

The result is a physical-device functional PASS. The exact device/DAC model, Android build, per-cycle timestamps, and a dedicated pause/resume-only diagnostic extract were not preserved in the current log repository snapshot. Therefore this record does not claim a measured pause latency or independently quantified transfer count during the paused intervals.

#### Next/Previous test record — 2026-12-07

The tester exercised track navigation with eight NEXT actions and eight PREVIOUS actions (16 transitions) over USB Direct UAC2. The tester reported uninterrupted normal playback without audible noise.

The earlier navigation diagnostic review recorded 17 playback starts, zero fatal/native/packet errors, locked feedback, a maximum `submitGapMaxUs` of 8,235 µs, and a maximum `callbackToResubmitMaxUs` of 6,758 µs.

The subsequently uploaded diagnostic extract is available in the companion log repository:

- [next-prev-usb-diagnostics.log](https://github.com/Waizusora/log/blob/main/next-prev-usb-diagnostics.log)
- [next-prev-recovery.log](https://github.com/Waizusora/log/blob/main/next-prev-recovery.log)

The USB diagnostic extract contains 41 `TRANSFER_SUMMARY` snapshots, 20 `PLAYBACK_START_SUCCESS` records, 20 `USB_STREAM_END` records, and 20 `SESSION_CLOSE_NATIVE_DRAINED` records. Across the transfer-summary snapshots, `transferErrors=0`, `packetErrors=0`, `zeroPaddedFrames=0`, and `ringDryEvents=0`; every snapshot with byte counters had matching `expectedBytes` and `actualBytes`. The 20 stream-end records reported `status=0` and `error=none`.

The extract also covers multiple stream sample rates, including 44.1 kHz, 96 kHz, and 192 kHz. These aggregate records are supporting transport evidence; they must not be interpreted as 20 independently verified navigation transitions. The diagnostic file does not contain explicit Pause/Resume event markers.

#### Interpretation and limits

- Audible continuity and the requested control actions were confirmed by the tester.
- The Next/Previous diagnostic extract supports clean USB transfer completion and native session draining during the captured playback sessions.
- A zero error count in the captured interval does not prove the absence of every possible race, underrun, or device-specific failure outside that interval.
- These are physical-device functional and runtime-diagnostic results, not a USB bus analyzer capture or an electrical/analog loopback measurement.

#### UAC2 PCM transport log review — 2026-12-15

Evidence sources:
- [flowery-uac2-test.log](https://github.com/Waizusora/log/blob/main/flowery-uac2-test.log)
- Completed physical test matrix and follow-up results in the conversation
  **Klarifikasi Pengujian UAC2**.

**Correction to the earlier snapshot-only assessment:** the uploaded log file
is not the complete evidence set for the PCM test series. The complete physical
matrix was executed and closed in the prior test conversation. The matrix below
records that completed result; transfer-count/EOF details are included only
where preserved in the captured log evidence.

| PCM format | 44.1 kHz | 48 kHz | 96 kHz | 192 kHz |
|---|---:|---:|---:|---:|
| 16-bit | PASS | PASS | PASS | PASS |
| 24-bit | PASS | PASS | PASS | PASS |
| 32-bit | PASS | PASS | PASS | PASS |

All twelve advertised PCM tuples were physically exercised. Do not downgrade
the four 24/32-bit combinations or other earlier sessions to “not tested”
because they are absent from the latest log snapshot.

**Long-run evidence preserved in the current log**

- PCM16 / 96 kHz: 60,000 transfers, 5,760,000 frames, expected and actual
  bytes both 23,040,000; natural EOF; zero transfer errors, packet errors,
  zero-padded frames, and ring-dry events.
- PCM16 / 192 kHz: 60,000 transfers, 11,520,000 frames, expected and actual
  bytes both 46,080,000; natural EOF; zero transfer errors, packet errors,
  zero-padded frames, and ring-dry events.
- PCM16 / 44.1 kHz clean retest: prior test conversation recorded about
  71 seconds and 70,017 transfers, with exact byte count and zero transfer,
  packet, padding, and ring-dry errors. The current uploaded snapshot also
  contains a clean 5,001-transfer retest, but that capture ends before its
  matching `USB_STREAM_END`.
- Other tuples passed their physical playback checks in the completed test
  series; do not infer a 60,000-transfer endurance run for every tuple.

The captured 506-byte USB descriptor snapshot identifies VID:PID
`0x2972:0x0102`. UAC2 playback uses AudioStreaming interface 2: alternate 1
is stereo PCM16 in a 2-byte subslot, alternate 2 is stereo PCM24 in a 3-byte
subslot, and alternate 3 is stereo PCM32 in a 4-byte subslot. All three
alternates advertise Type I PCM; no UAC2 RAW_DATA/Native DSD alternate appears
in this snapshot. The asynchronous data OUT endpoint is `0x04`; its sole
feedback IN endpoint is `0x85` (4-byte feedback packet, `bInterval=4`).
These endpoint numbers differ, and the parser's sole-opposite-direction
compatibility association is the path exercised by this DAC. The clock source
is entity 6 on control interface 0; `clockControls=7` means the frequency
control pair is host-programmable (`0b11`), and recorded
`UAC2_CLOCK_READY` entries report the active clock equal to the requested
rate.

The log records verified UAC2 clock negotiation and locked feedback during the
captured sessions. Each captured stream start logged a zero-length first
feedback packet (`received=0, expected=4`) and entered the non-terminal
`USB_FEEDBACK_ACQUIRE_RETRY` path; subsequent samples locked and playback
continued. This repeatable startup transient is not a steady-state transfer
failure and remains a tracked diagnostic. Bit-perfect-candidate diagnostics
and clean transfer counters are transport evidence; they do not prove analog
output fidelity.

#### DSD qualification status

DSD is evaluated separately from the completed UAC2 PCM matrix. The latest
[flowery-dsd.log](https://github.com/Waizusora/log/blob/main/flowery-dsd.log)
contains the same 506-byte descriptor snapshot and VID:PID
`0x2972:0x0102`; the user confirmed this is the same DAC.

The DSD128 source `decaud-goldberg-var5-dsd128.dsf` completed through
DSD-to-PCM fallback:

- USB output: PCM 24-bit / 88.2 kHz, stereo, alternate 2, 3-byte subslot.
- Clock Source entity 6 was verified at 88.2 kHz; feedback became locked.
- Natural EOF: `status=0`, `error=none`, 94,307 completed transfers and
  8,308,440 played frames (about 94.2 seconds).
- Captured transfer summaries reported exact expected/actual byte counts,
  zero transfer errors, zero packet errors, zero zero-padded frames, and zero
  ring-dry events.
- `bitPerfectCandidate=false`, correctly reflecting DSD-to-PCM conversion.

The same log also contains DSD256 and DSD64 sample sessions routed to PCM
24-bit / 88.2 kHz fallback and ending at EOF. These are decoder/fallback
observations only; DSD256 is outside this DAC's stated DSD128 capability.
There is no `USB_DSD_DIRECT_PIPELINE` event in the log.

The captured descriptor exposes only Type I PCM alternates and no RAW_DATA
alternate. The DAC's documented PCM ceiling is 192 kHz, while DoP128 requires
an exact 352.8 kHz PCM carrier. Therefore neither Native UAC2 DSD128 nor
DoP128 is established as available on this DAC's captured USB configuration.
The DSD128 PCM fallback test is PASS; Native DSD and DoP remain NOT SUPPORTED
by the currently captured descriptor/capability combination, not failed
playback tests.

See [DSD physical test plan](DSD_PHYSICAL_TEST_PLAN.md) for the evidence and
transport gate.
 
### USB Direct — UAC1 physical DAC validation (2026-12-15)

**Result: PASS — tested configuration only.**

The tester confirmed audible playback from the USB DAC (not the phone speaker). The exact product/model name was not captured; the hardware identity below is limited to the USB device descriptor.

**Captured device characteristics**

- USB VID:PID: `0x001f:0x0b23`.
- USB version: 2.00; negotiated bus speed: Full-Speed.
- Raw descriptor blob: 295 bytes (18-byte device descriptor plus a 277-byte configuration descriptor).
- Configuration: value 1, four interfaces, `bMaxPower=0x32` (100 mA).
- UAC1 AudioControl interface: 0; USB Direct playback AudioStreaming interface: 1.
- Playback alternate 1: stereo PCM, 24 valid bits in a 3-byte subslot; 44.1/48 kHz; OUT endpoint `0x02`; isochronous synchronous; `bInterval=1`; `wMaxPacketSize=576`.
- Playback alternate 2: stereo PCM, 16 valid bits in a 2-byte subslot; 44.1/48 kHz; OUT endpoint `0x02`; isochronous synchronous; `bInterval=1`; `wMaxPacketSize=384`.
- Both tested playback alternates have no explicit feedback endpoint. This is expected for the synchronous data endpoint in this descriptor; it is not a general rule for asynchronous UAC1 endpoints.
- UAC1 endpoint sampling-frequency control was advertised. Clock `SET_CUR` and readback were confirmed at the selected 44.1/48 kHz rate.

**Physical playback and transport results**

- Seven successful playback-start records across 44.1 and 48 kHz.
- Audible playback confirmed at 44.1/48 kHz, including 24-bit output.
- 96/192 kHz source material was played after resampling to the DAC's 48 kHz maximum output rate; native 96/192 kHz DAC output is not claimed.
- 87 `TRANSFER_SUMMARY` snapshots: 56 at 44.1 kHz and 31 at 48 kHz.
- Across the captured summaries: `transferErrors=0`, `packetErrors=0`, `zeroPaddedFrames=0`, and `ringDryEvents=0`.
- The tester confirmed the sound was produced by the USB DAC.

The raw configuration descriptor is preserved as [uac1_dac_001f_0b23.hex](../native/tests/fixtures/uac1_dac_001f_0b23.hex) and is used by a native parser/planner regression test. The original runtime capture is [flowery-uac1-test.log](https://github.com/Waizusora/log/blob/main/flowery-uac1-test.log).

**Diagnostic exception and limits**

The Android `dumpsys usb` command raised `IllegalArgumentException` inside the framework descriptor-dump path (`ByteStream` / `UsbDescriptorParser`). Flowery's own parser and USB Direct playback succeeded in the same test. This is recorded as an Android diagnostic-dump issue, not as a Flowery playback failure.

The result closes physical UAC1 validation only for this captured descriptor and DAC configuration. The exact product model, Android build, USB bus-analyzer capture, electrical/analog loopback, and measured audio quality were not recorded. It does not certify all UAC1 DACs or all host controllers.

### Output transitions

Output-transition behavior was tested across Speaker, Wired (AUX), Bluetooth, and USB Direct:

- Playback pauses when the output route changes: PASS
- Playback waits for an explicit manual Resume: PASS
- Playback restarts from the beginning of the track (0:00): PASS

### Not tested

- UAC2 Native DSD — not tested. The production device-profile registry is
  intentionally empty; the existing USB Direct UAC2 PASS above covers the
  tested UAC2 playback path, not Native DSD packing, bit order, or clock-divisor
  compatibility.
- SuperSpeed USB — not tested because compatible hardware was unavailable.
- UAC3 DAC — not tested because compatible hardware was unavailable.

### Lyrics files

- ASS sidecar parsing and display: PASS
- SSA sidecar parsing and display: PASS

ASS and SSA results were confirmed by the tester from the uploaded Flowery diagnostics log. This confirms that the files were discovered and parsed into lyric lines; it is not a claim that every ASS/SSA feature or styling directive is rendered.


## USB Direct phase checklist (2026-12-14 – 2026-12-18)

Structured functional phases exercised on two physical DACs. These results
complement the narrative USB Direct sections above; they do not expand the
claim beyond the named devices and captured descriptors.

### Devices under test

| Role | Identity | Protocol |
|------|----------|----------|
| UAC2 DAC | JadeAudio JA11 (`VID:PID 0x2972:0x0102`) | UAC2, High-Speed |
| UAC1 DAC | AB17X USB Audio (`VID:PID 0x001f:0x0b23`) | UAC1, Full-Speed |

### Phase results

| Phase | Scope | UAC2 (JA11) | UAC1 (AB17X) |
|-------|--------|-------------|--------------|
| 1 | Descriptor probe, alternate selection, transport plan | PASS | PASS |
| 2 | Exact-match PCM / bit-perfect candidate when the DAC advertises the rate and depth | PASS (44.1 / 48 / 96 / 192 kHz within advertised capability) | PASS (44.1 / 48 kHz) |
| 3 | Adaptive conversion when the source exceeds DAC capability | Partial (format conversion paths observed; rate conversion rarely required at a 192 kHz ceiling) | PASS (96 / 192 kHz sources resampled to 48 kHz; not bit-perfect) |
| 4 | Continuous play, pause/resume, seek, same-rate and cross-rate track changes | PASS | PASS (covered by UAC1 playback validation and prior navigation records) |
| 5 | USB Feature Unit volume from the in-app slider (`SET_CUR` verified) | PASS (`unit=7`, writable channels 1–2) | PASS (`unit=2`, writable channels 1–2) |
| 6 | DSD Auto / Native / DoP | D1–D3 PASS. After the 88.2 preference fix, UAC2 DSD→PCM selects 88.2 kHz; UAC1 selects 44.1 kHz. Native DSD remains profile-gated | DSD→PCM PASS at 44.1 kHz |
| 7 | Unplug / replug recovery and output-route transition | PASS (session closed cleanly; replug re-probed and restarted) | PASS for route transition policy |
| 8 | AAudio regression (non-USB path) | PASS (2026-12-15) | PASS (same host path) |

### Phase 5 evidence (volume)

On both DACs, slider commits produced `USB_VOLUME_CONTROL_TRANSFER` `SET_CUR`
operations on each writable channel, followed by `USB_VOLUME_SET_VERIFIED` and
`USB_VOLUME_COMMAND_COMPLETE … verified=true`. Startup applied a safe Feature
Unit level before the isochronous stream (`USB_VOLUME_SAFE_STARTUP_COMPLETE`).
Audible level tracking was confirmed by the tester while the USB stream
remained free of transfer and packet errors in the captured windows.

### Phase 7 evidence (recovery)

Unplug and route-change handling follows the current output-transition policy:

- Playback pauses when the active output changes.
- Resume requires an explicit user action.
- Playback restarts from the beginning of the track (0:00).

After the JadeAudio JA11 was reattached, Flowery re-opened the device, rebuilt
the UAC2 plan, completed clock verification, and resumed a clean
`PLAYBACK_START_SUCCESS` path with locked feedback. This is recorded as a
functional recovery PASS under the existing transition policy, not as
gapless position continuity across disconnect.



### DSD phase D1 evidence (AAudio, 2026-12-15)

Without a USB DAC, DSD sources decoded to PCM on AAudio at 88.2 kHz signed
24-bit (`sourceRate=88200`, `backend=AAudio`). Continuous snapshots reported
`callbackUnderruns=0` and `xrunCount=0` across multiple track generations. This
reconfirms the non-USB DSD→PCM path required before USB Auto DSD checks. It is
not a Native DSD or DoP result.


### DSD phase D2–D3 evidence (USB, 2026-12-17 – 2026-12-18)

**D2 (Auto):** On the JadeAudio JA11, Auto selected a stable DoP carrier when the
clock range advertised 352.8 kHz / 176.4 kHz. Playback completed with locked
feedback and zero transfer errors. At the time of this historical run, the
legacy **Allow DoP in Auto** setting had to be enabled. That separate control
has since been removed: current Auto mode attempts descriptor-validated DoP
after Native DSD capability detection fails for DSD64/128. This remains a
functional Auto DoP PASS for this DAC/configuration only; it does not expand
the empty Native DSD profile
registry. The raw Clock Source GET_RANGE response and exact source-rate detail
were not preserved in this report, so do not treat it as independent DoP128
qualification.

**D3 (explicit Pcm mode, post rate-preference fix):**

- JA11 (UAC2): `USB_DSD_PCM_RATE_PREFERENCE preferredHz=88200 selectedHz=88200`,
  `USB_DSD_PCM_PLAN` / pipeline at 88.2 kHz 24-bit, clock verified, feedback locked,
  `transferErrors=0`.
- AB17X (UAC1): DSD→PCM at **44.1 kHz** with `UAC1_SET_CUR` verified and clean EOF.
- Preference order confirmed in the field: 88.2 kHz when advertised, else 44.1 kHz,
  else 48 kHz.

Together with D1 (AAudio), DSD-to-PCM validation for the tested host and DACs is
complete. UAC3, SuperSpeed, and Native DSD on other hardware remain out of scope.

### Phase 8 evidence (AAudio regression)

Without a USB DAC attached, AAudio playback remained stable across PCM rates
including 44.1 kHz, 48 kHz, 88.2 kHz, and 192 kHz. Pipeline snapshots reported
`backend=AAudio`, `callbackUnderruns=0`, and `xrunCount=0` during continuous
play and track changes. DSD sources on AAudio decoded to PCM (for example
DSD64 → 88.2 kHz signed PCM 24-bit) without selecting a USB Native or DoP
transport. Android `MediaMetadataRetriever` may still fail on pure DSD
containers for side metadata; that is recorded as a metadata limitation, not an
AAudio transport failure.

### Limits

- Results apply only to the two DACs and host phone used in these sessions.
- Phase 3 rate conversion is proven on the UAC1 AB17X path; the JA11 path is
  primarily exact-match within a 192 kHz ceiling.
- Phase 6 DSD D1–D3 are PASS on the tested host (AAudio, USB Auto, USB Pcm). UAC2 DSD→PCM uses 88.2 kHz when advertised; UAC1 uses 44.1 kHz. Native DSD stays deny-by-default without a validated profile.
- Phase 8 (AAudio regression) is PASS, including DSD→PCM on the speaker path.
- No further functional physical phases are open for the JA11 and AB17X configurations under test.
- No electrical loopback, THD, or bus-analyzer capture is claimed.


## Test notes

- Results above reflect the physical tests reported by the tester.
- ADB log capture was performed for the 2026-12-07 USB Direct UAC2 Next/Previous test and the 2026-12-15 UAC1 test; both were reviewed from the companion log repository. The Pause/Resume six-cycle result is recorded as tester-confirmed; the current log snapshot does not contain a dedicated Pause/Resume event trace.
- Device model, Android version, DAC model, source-file formats, and exact repetition counts were not recorded for the 2026-12-04 tests.
- Gapless results are the reported listening-test outcome. This report does not claim instrumented loopback/waveform verification or exhaustive coverage of every format/signature transition.


## MP-9A — AB17X UAC1 descriptor and complete-track log audit (2026-12-19)

The captured descriptor fixture `native/tests/fixtures/uac1_dac_001f_0b23.hex`
was re-audited against the latest physical playback log. The fixture is 295 bytes
(18-byte device descriptor plus a 277-byte configuration descriptor), VID:PID
`0x001f:0x0b23`, USB Full-Speed, UAC1.

**Descriptor and endpoint findings**

- AudioControl interface 0; AudioStreaming playback interface 1.
- Alternate 1: stereo PCM, 24 valid bits in a 3-byte subslot, discrete rates
  44.1/48 kHz, OUT endpoint `0x02`, `wMaxPacketSize=576`.
- Alternate 2: stereo PCM, 16 valid bits in a 2-byte subslot, discrete rates
  44.1/48 kHz, OUT endpoint `0x02`, `wMaxPacketSize=384`.
- Both data endpoints are isochronous synchronous: `bmAttributes=0x0D`,
  synchronization type 3, `bInterval=1`, `bRefresh=0`, and
  `bSynchAddress=0`.
- The seven-byte UAC1 class-specific endpoint descriptor advertises sampling
  frequency control. Runtime `SET_CUR` and readback were confirmed for the
  selected 44.1/48 kHz rates.
- Neither alternate has an explicit feedback endpoint. This is correct for
  these synchronous endpoints; an explicit feedback endpoint is not required
  for this descriptor. Do not generalize this to asynchronous UAC1 endpoints.

**Latest complete-track log evidence**

Source: [Waizusora/log commit 5b3296e](https://github.com/Waizusora/log/commit/5b3296e1fc638db757d30e4ca9706c3bf1032c455c6eac1a8daa5e6ea5fd02a9)
(`log.txt`). The log records natural track completion for all four native
AB17X PCM combinations:

| Source PCM | USB output | Resampling / conversion | Clock readback | Track completion |
|---|---|---|---|---|
| 16-bit / 44.1 kHz | 16-bit / 44.1 kHz | None | Verified | PASS |
| 16-bit / 48 kHz | 16-bit / 48 kHz | None | Verified | PASS |
| 24-bit / 44.1 kHz | 24-bit / 44.1 kHz | None | Verified | PASS |
| 24-bit / 48 kHz | 24-bit / 48 kHz | None | Verified | PASS |

The corresponding pipeline snapshots report `backend=USB_DIRECT`,
`status=0`, an empty error string, and `bitPerfectCandidate=true`. The log
also records `GAPLESS_PREFETCH_CONSUMED` at the observed track transitions.
This establishes the app pipeline's exact-format candidate and complete-track
playback for the four tested tuples. It is not an electrical/analog loopback,
USB bus-analyzer capture, or independent proof of bit-perfect samples at the
DAC output. The latest snapshot does not provide transfer-error counters for
these four tracks, so no zero-transfer-error claim is added here.

**Telemetry correction**

For an alternate with no configured feedback endpoint, `feedbackStale` is now
reported as false: feedback is not applicable, rather than stale. Staleness
continues to be evaluated when an explicit feedback endpoint is configured.
This does not change the synchronous endpoint's nominal-rate packet schedule.

The result applies only to the captured AB17X descriptor and the tested host;
it does not certify other UAC1 DACs or USB host controllers.


## MP-9B — Ten complete-track USB Direct sessions (2026-12-20)

Source: [flowery-usb-sync.log](https://github.com/Waizusora/log/blob/main/flowery-usb-sync.log).
The capture contains ten complete physical playback sessions on the Redmi 12C:

| DAC / protocol | PCM output | Result |
|---|---|---|
| AB17X / UAC1 | PCM16, 44.1 kHz | PASS |
| AB17X / UAC1 | PCM16, 48 kHz | PASS |
| AB17X / UAC1 | PCM24, 44.1 kHz | PASS |
| AB17X / UAC1 | PCM24, 48 kHz | PASS |
| JA11 / UAC2 | PCM24, 44.1 kHz | PASS |
| JA11 / UAC2 | PCM24, 48 kHz | PASS |
| JA11 / UAC2 | PCM24, 88.2 kHz | PASS |
| JA11 / UAC2 | PCM24, 96 kHz | PASS |
| JA11 / UAC2 | PCM24, 176.4 kHz | PASS |
| JA11 / UAC2 | PCM24, 192 kHz | PASS |

Every session contains both `TRACK_COMPLETION` and `USB_STREAM_END` with
natural EOF (`eof=true`), `stopRequested=false`, `status=0`, and
`error=none`. Pipeline diagnostics match source/output rate and PCM format;
clock verification succeeds and no resampling or sample-format/bit-depth
conversion is reported for these ten tuples.

Periodic `TRANSFER_SUMMARY` observations report zero transfer errors, packet
errors, ring-dry events, PCM queue waits, and zero-padded frames. Every observed
summary with byte counters has `expectedBytes == actualBytes`, and the recorded
minimum PCM queue occupancy remains positive. These are periodic snapshots;
the final snapshot is not simultaneous with each stream-end record, so byte
counter equality is not claimed as a separately emitted end-of-stream counter
for every session.

For the six UAC2 sessions, the explicit feedback endpoint is configured and
feedback samples are acquired. The first poll can return a zero-length packet
(`received=0, expected=4`); the retry path subsequently obtains valid samples.
One early 88.2 kHz sample was rejected as a stale neighbouring 48 kHz value,
after which the estimator converged. All six sessions completed normally.

This is physical playback and runtime transport evidence for the named host,
DACs, descriptors, and PCM tuples. It is not a USB bus-analyzer capture or an
electrical/analog loopback measurement and does not independently prove
bit-perfect samples at the DAC output.

## MP-9C — Active USB disconnect and native teardown (2026-12-21)

Source: [Waizusora/log commit 49a9059](https://github.com/Waizusora/log/commit/49a90590c13de2e992f704d9ee98bfe9b0e314cf86722404b6b80a93cb897cfd) (`log.txt`).
The capture records eight successful USB Direct playback starts on the Redmi 12C,
all at stereo PCM24/48 kHz:

| DAC / protocol | Playback starts | Disconnect / stop observation |
|---|---:|---|
| AB17X / UAC1 | 4 | Three active-stream disconnects reported transfer status 5 (device disconnected); one stream ended cleanly with `stopRequested=true` during an output-route transition. |
| JA11 / UAC2 | 4 | Four feedback-transfer failures reported status 5 (device disconnected), followed by stream termination and Android detach notification. |

For all eight playback sessions, native close reached
`SESSION_CLOSE_NATIVE_DRAINED` before the retained Android USB connection was
closed. No `SESSION_CLOSE_UNSAFE`, fatal teardown diagnostic, or Android
runtime crash appears in the capture. After reconnect, the DACs were detected
again and subsequent `PLAYBACK_START_SUCCESS` events confirm that the device
could be reopened and streaming restarted.

The non-EOF stream endings and disconnect errors are expected for deliberate
physical removal; they are not natural track-completion passes. For UAC2, the
feedback endpoint detects device removal and terminates the stream before the
Android hotplug notification is logged. This is a disconnect-path result, not
evidence of a feedback-cadence or PCM underrun defect.

This log provides physical evidence that the exercised active-unplug path
reaches the native close/drain completion marker for both tested DACs. It does
not provide per-transfer callback counts, a USB bus capture, or an independent
measurement of callback timing. It also contains no explicit Pause/Resume
cycle trace or measured pause latency. Those checks remain open.


## MP-9E — Interactive USB playback controls and volume validation (2026-12-24)

Source: tester-supplied Android logcat capture `log.log` (2026-12-24),
reviewed together with the tester's listening confirmation. The capture covers
the AB17X UAC1 and JA11 UAC2 DACs on the Redmi 12C.

**Tested playback configurations**

| DAC / protocol | USB output | Clock / transport |
|---|---|---|
| AB17X / UAC1 (VID:PID `0x001f:0x0b23`) | Stereo PCM24, 48 kHz, Full-Speed, endpoint `0x02`; 96 kHz source was resampled to 48 kHz | UAC1 SET_CUR + GET_CUR readback verified at 48 kHz |
| JA11 / UAC2 (VID:PID `0x2972:0x0102`) | Stereo PCM24, 96 kHz, High-Speed, asynchronous endpoint `0x04`, feedback endpoint `0x85` | UAC2 clock source entity 6 verified at 96 kHz |

The log contains four `PLAYBACK_START_SUCCESS` events (two per DAC) and no
playback-start failure. Volume writes were verified by readback on both
channels for each DAC (four channel readback checks, all
`verified=true`).

**Interactive control and audible result**

- Pause/resume activity is visible in the log: 17 paused
  `USB_STREAM_IDLE_WAIT` observations and 10 `USB_RESUME_REBUFFER` plus
  `USB_UNDERRUN_RECOVERY` transitions. These are diagnostic events, not a
  claim of ten independently counted user cycles.
- Stop/stream termination produced 12 normal
  `USB_STREAM_END` records (`stopRequested=true`, `status=0`,
  `error=none`) and one feedback-error termination described below.
- The tester confirmed that playback and the exercised controls functioned
  normally. All audio was reported as smooth, with no audible clicks, dropouts,
  or pauses.

**Transport evidence and diagnostic exception**

The capture contains 25 `TRANSFER_SUMMARY` snapshots: 12 for AB17X endpoint
`0x02` and 13 for JA11 endpoint `0x04`. Across all 25 snapshots:

- `transferErrors=0` and `packetErrors=0`;
- `zeroPaddedFrames=0` and `ringDryEvents=0`;
- `expectedBytes == actualBytes` in every snapshot;
- `pcmQueueWaits=2` in the AB17X snapshots and 0 in the JA11 snapshots.

The JA11 feedback endpoint returned a zero-length packet at startup twice
(`received=0, expected=4)); the existing acquisition-retry path was entered
and subsequent feedback samples were observed. One later stream ended with
`USB_STREAM_ERROR: USB feedback transfer failed with status 5`, followed by
`USB_STREAM_END status=-1` after 6,257 completed transfers. The capture does
not establish the cause of status 5. The tester reported no audible interruption,
but this transport termination remains a diagnostic exception and is not
classified as a clean stream-end pass.

The log records six `SESSION_OPEN_BEGIN` events and five
`SESSION_CLOSE_NATIVE_DRAINED` markers; it ends while the final playback
session is active. No `SESSION_CLOSE_UNSAFE` marker appears. Accordingly,
this capture supports the observed drain behavior for the five recorded
closures but does not establish teardown completion for the final active
session.

This is physical functional and runtime-log evidence for the named host and
DAC configurations. It is not a USB bus-analyzer capture, electrical/analog
loopback measurement, or independent bit-perfect output verification.
