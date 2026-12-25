# Physical Device Test

## Quick status

| Area | Result | Scope |
|---|---|---|
| AAudio speaker | PASS | Playback, pause/resume, ReplayGain, gapless, and tested PCM/DSD-to-PCM paths |
| Wired audio (AUX) | PASS | Playback, pause/resume, ReplayGain, and gapless |
| Bluetooth | PASS | Playback, pause/resume, ReplayGain, and gapless |
| Synchronized lyrics | Software PASS | Parsing and synchronization regression coverage; physical timing-error bound not measured |
| Plain lyrics | Software PASS | Plain-text parsing and display; no timing claim |
| USB Direct — UAC1 | PASS | Captured AB17X/AB13X descriptor and tested PCM configurations only |
| USB Direct — UAC2 | PASS | Captured JA11 descriptor and tested PCM configurations only |
| USB DAC lifecycle | PASS | Tested pause/resume, route changes, disconnect, teardown, and reconnect; device-specific |
| DSD-to-PCM | PASS | Tested AAudio and USB fallback paths |
| Native DSD | NOT TESTED / profile-gated | No production UAC2 Native DSD profile is enabled |
| SuperSpeed / UAC3 | NOT TESTED | Compatible physical hardware unavailable |

## Contents

- [Test results](#test-results)
- [USB Direct validation matrix](#usb-direct-validation-matrix-2026-12-14--2026-12-18)
- [Physical test procedures](#physical-test-procedures-and-technical-acceptance-criteria)
- [DSD test plan](#dsd-physical-test-plan)
- [Gapless playback](#gapless-device-validation)
- [Lyrics and typography](#lyrics-and-typography-validation)
- [SQLite lyrics index](#sqlite-lyrics-index)
- [USB PCM validation](#usb-pcm-validation)
- [AAudio and USB lifecycle](#usb-pcm-aaudio-hardware-validation)
- [ADB capture procedure](#standard-adb-capture-procedure)
- [Coverage index](#physical-test-category-coverage-index)

Physical-device results updated through 2026-12-24. Results are grouped by output path and feature; the scope and limitations of each test remain explicit.

## Consolidated test results

Use this matrix as the current index. Detailed observations below retain distinct test dates only where they add new coverage or change the interpretation of a result.

| Category | Device / path | Latest recorded result | Coverage and limits |
|---|---|---|---|
| AAudio speaker | Built-in Android speaker | PASS — 2026-12-15 | PCM playback, track changes, ReplayGain, gapless, DSD-to-PCM; no analog loopback measurement |
| Wired audio | AUX / wired headset | PASS — date not preserved | Playback, pause/resume, ReplayGain, gapless; functional result only |
| Bluetooth | Android-managed Bluetooth route | PASS — date not preserved | Playback, pause/resume, ReplayGain, gapless; device-specific |
| Synchronized lyrics | LRC and timed formats | Software PASS | Parsing and playback synchronization regressions; physical timing-error bound not measured |
| Plain lyrics | Untimed text | Software PASS | Parsing and display; no timing-accuracy claim |
| USB Direct UAC1 | AB17X, VID:PID 0x001f:0x0b23 | PASS — 2026-12-24 | PCM16/24 at 44.1/48 kHz, 96 kHz source conversion to 48 kHz, clock readback, volume and interactive controls; one separate transport-error termination is retained below |
| USB Direct UAC1 DSD fallback | AB17X | PASS — 2026-12-16 | DSD128 to PCM24/44.1 kHz, natural EOF and verified SET_CUR/GET_CUR; does not test 48 kHz-only fallback |
| USB Direct UAC2 | JA11, VID:PID 0x2972:0x0102 | PASS — 2026-12-24 with diagnostic exception | PCM rates and bit depths, clock/feedback, volume, pause/resume, reconnect; one feedback transfer ended with status 5 |
| USB DAC lifecycle | AB17X and JA11 | PASS — 2026-12-21 | Active disconnect, native transfer drain and reconnect; disconnect errors are expected and not clean EOF |
| DSD-to-PCM | AAudio and USB PCM fallback | PASS — 2026-12-18 | Tested source/device combinations only; Native DSD and DoP128 are not generally qualified |
| Native DSD / SuperSpeed / UAC3 | No production-qualified physical profile | NOT TESTED | Hardware/profile qualification remains required |

A PASS applies only to the named route, device, format and evidence level. A later diagnostic exception does not erase an earlier successful test, and an audible pass does not convert a non-zero transport termination into a clean transport pass.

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

- USB transfer diagnostic capture
- USB recovery diagnostic capture

The USB diagnostic extract contains 41 `TRANSFER_SUMMARY` snapshots, 20 `PLAYBACK_START_SUCCESS` records, 20 `USB_STREAM_END` records, and 20 `SESSION_CLOSE_NATIVE_DRAINED` records. Across the transfer-summary snapshots, `transferErrors=0`, `packetErrors=0`, `zeroPaddedFrames=0`, and `ringDryEvents=0`; every snapshot with byte counters had matching `expectedBytes` and `actualBytes`. The 20 stream-end records reported `status=0` and `error=none`.

The extract also covers multiple stream sample rates, including 44.1 kHz, 96 kHz, and 192 kHz. These aggregate records are supporting transport evidence; they must not be interpreted as 20 independently verified navigation transitions. The diagnostic file does not contain explicit Pause/Resume event markers.

#### Interpretation and limits

- Audible continuity and the requested control actions were confirmed by the tester.
- The Next/Previous diagnostic extract supports clean USB transfer completion and native session draining during the captured playback sessions.
- A zero error count in the captured interval does not prove the absence of every possible race, underrun, or device-specific failure outside that interval.
- These are physical-device functional and runtime-diagnostic results, not a USB bus analyzer capture or an electrical/analog loopback measurement.

#### UAC2 PCM transport review — 2026-12-15

Evidence sources:
- the UAC2 test capture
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
because they are absent from the latest capture snapshot.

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

The capture records verified UAC2 clock negotiation and locked feedback during the
captured sessions. Each captured stream start logged a zero-length first
feedback packet (`received=0, expected=4`) and entered the non-terminal
`USB_FEEDBACK_ACQUIRE_RETRY` path; subsequent samples locked and playback
continued. This repeatable startup transient is not a steady-state transfer
failure and remains a tracked diagnostic. Bit-perfect-candidate diagnostics
and clean transfer counters are transport evidence; they do not prove analog
output fidelity.

#### DSD qualification status

DSD is evaluated separately from the completed UAC2 PCM matrix. The latest
physical DSD test record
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

The same capture also contains DSD256 and DSD64 sample sessions routed to PCM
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

See [DSD physical test plan](#dsd-physical-test-plan) for the evidence and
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

The raw configuration descriptor is preserved as [uac1_dac_001f_0b23.hex](../native/tests/fixtures/uac1_dac_001f_0b23.hex) and is used by a native parser/planner regression test. The runtime capture confirmed the same descriptor and playback configuration.

**Diagnostic exception and limits**

The Android `dumpsys usb` command raised `IllegalArgumentException` inside the framework descriptor-dump path (`ByteStream` / `UsbDescriptorParser`). Flowery's own parser and USB Direct playback succeeded in the same test. This is recorded as an Android diagnostic-dump issue, not as a Flowery playback failure.

The result closes physical UAC1 validation only for this captured descriptor and DAC configuration. The exact product model, Android build, USB bus-analyzer capture, electrical/analog loopback, and measured audio quality were not recorded. It does not certify all UAC1 DACs or all host controllers.

### Seek and playback position

The existing USB Direct feature matrix records functional seek coverage as PASS, but the original test date, repetition count, and measured position error were not preserved. The 2026-12-07 Next/Previous record is track-navigation evidence, not a measured seek-accuracy test. The 2026-12-24 interactive-control capture does not establish a seek-specific event count or position-accuracy result.

Therefore, retain seek as **functional PASS (reported; precision unmeasured)** rather than claiming frame-accurate seek. The procedure below is the current repeatable qualification method. When a new dated seek test is run, update this single record with the latest date, device/route, number of seeks, requested and decoder-returned positions, and measured error; keep older dates only when they add distinct coverage or document a regression.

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

These results confirm discovery and parsing into lyric lines. They do not claim that every ASS/SSA feature or styling directive is rendered.

### Synchronized lyrics

LRC parsing and timed-line handling are covered by parser fixtures and playback
synchronization regression tests. The physical test procedure covers track
changes, seeking, pause/resume, and active-line updates. The current physical
record does not establish a separately measured synchronization error bound.

### Plain lyrics

Plain-text lyric (`.txt`) parsing and display are covered by parser and UI tests. The
physical procedure checks loading, scrolling, and track changes. No timing
accuracy claim applies to untimed lyrics.


## USB Direct validation matrix (2026-12-14 – 2026-12-18)

The following feature checks were exercised on two physical DACs. Results apply only to the named devices and captured descriptors.

### Devices under test

| Role | Identity | Protocol |
|------|----------|----------|
| UAC2 DAC | JadeAudio JA11 (`VID:PID 0x2972:0x0102`) | UAC2, High-Speed |
| UAC1 DAC | AB17X USB Audio (`VID:PID 0x001f:0x0b23`) | UAC1, Full-Speed |

### Feature validation results

| Test area | Coverage | UAC2 (JA11) | UAC1 (AB17X) |
|-------|--------|-------------|--------------|
| Descriptor and transport planning | Descriptor probe, alternate selection, transport plan | PASS | PASS |
| Exact-match PCM | Bit-perfect candidate when the DAC advertises the rate and depth | PASS (44.1 / 48 / 96 / 192 kHz within advertised capability) | PASS (44.1 / 48 kHz) |
| Adaptive conversion | Conversion when the source exceeds DAC capability | Partial (format conversion paths observed; rate conversion rarely required at a 192 kHz ceiling) | PASS (96 / 192 kHz sources resampled to 48 kHz; not bit-perfect) |
| Playback controls | Continuous play, pause/resume, seek, same-rate and cross-rate track changes | PASS | PASS (covered by UAC1 playback validation and prior navigation records) |
| USB hardware volume | Feature Unit volume from the in-app slider (`SET_CUR` verified) | PASS (`unit=7`, writable channels 1–2) | PASS (`unit=2`, writable channels 1–2) |
| DSD modes | DSD Auto / Native / DoP | PASS for tested DSD-to-PCM fallback and limited Auto DoP observation. Native DSD remains profile-gated | DSD→PCM PASS at 44.1 kHz |
| USB recovery | Unplug / replug recovery and output-route transition | PASS (session closed cleanly; replug re-probed and restarted) | PASS for route transition policy |
| AAudio regression | Android-managed output path, independent of USB | PASS (2026-12-15) | PASS (same host path) |

### USB hardware volume validation

On both DACs, slider commits produced `USB_VOLUME_CONTROL_TRANSFER` `SET_CUR`
operations on each writable channel, followed by `USB_VOLUME_SET_VERIFIED` and
`USB_VOLUME_COMMAND_COMPLETE … verified=true`. Startup applied a safe Feature
Unit level before the isochronous stream (`USB_VOLUME_SAFE_STARTUP_COMPLETE`).
Audible level tracking was confirmed by the tester while the USB stream
remained free of transfer and packet errors in the captured windows.

### USB stream recovery validation

Unplug and route-change handling follows the current output-transition policy:

- Playback pauses when the active output changes.
- Resume requires an explicit user action.
- Playback restarts from the beginning of the track (0:00).

After the JadeAudio JA11 was reattached, Flowery re-opened the device, rebuilt
the UAC2 plan, completed clock verification, and resumed a clean
`PLAYBACK_START_SUCCESS` path with locked feedback. This is recorded as a
functional recovery PASS under the existing transition policy, not as
gapless position continuity across disconnect.



### AAudio DSD-to-PCM validation (2026-12-15)

Without a USB DAC, DSD sources decoded to PCM on AAudio at 88.2 kHz signed
24-bit (`sourceRate=88200`, `backend=AAudio`). Continuous snapshots reported
`callbackUnderruns=0` and `xrunCount=0` across multiple track generations. This
reconfirms the non-USB DSD→PCM path required before USB Auto DSD checks. It is
not a Native DSD or DoP result.


### USB DSD-to-PCM validation (2026-12-17 – 2026-12-18)

**Auto DoP observation:** On the JadeAudio JA11, Auto selected a stable DoP carrier when the
clock range advertised 352.8 kHz / 176.4 kHz. Playback completed with locked
feedback and zero transfer errors. At the time of this historical run, the
the then-current Auto authorization preference was enabled. That historical
preference is no longer part of the current settings model: current Auto mode
evaluates descriptor-validated DoP after Native DSD capability detection fails
for DSD64/128. This remains a
functional Auto DoP PASS for this DAC/configuration only; it does not expand
the empty Native DSD profile
registry. The raw Clock Source GET_RANGE response and exact source-rate detail
were not preserved in this report, so do not treat it as independent DoP128
qualification.

**Explicit PCM mode (after rate-preference correction):**

- JA11 (UAC2): `USB_DSD_PCM_RATE_PREFERENCE preferredHz=88200 selectedHz=88200`,
  `USB_DSD_PCM_PLAN` / pipeline at 88.2 kHz 24-bit, clock verified, feedback locked,
  `transferErrors=0`.
- AB17X (UAC1): DSD→PCM at **44.1 kHz** with `UAC1_SET_CUR` verified and clean EOF.
- Preference order confirmed in the field: 88.2 kHz when advertised, else 44.1 kHz,
  else 48 kHz.

Together with the AAudio test, DSD-to-PCM validation for the tested host and DACs is
complete. UAC3, SuperSpeed, and Native DSD on other hardware remain out of scope.

### AAudio regression validation

Without a USB DAC attached, AAudio playback remained stable across PCM rates
including 44.1 kHz, 48 kHz, 88.2 kHz, and 192 kHz. Pipeline snapshots reported
`backend=AAudio`, `callbackUnderruns=0`, and `xrunCount=0` during continuous
play and track changes. DSD sources on AAudio decoded to PCM (for example
DSD64 → 88.2 kHz signed PCM 24-bit) without selecting a USB Native or DoP
transport. Android `MediaMetadataRetriever` may still fail on pure DSD
containers for side metadata; that is recorded as a metadata limitation, not an
AAudio transport failure.

### AAudio speaker output

The built-in speaker uses the Android-managed AAudio route. Physical playback,
pause/resume, ReplayGain, gapless playback, and track changes were reported as
PASS. The separate AAudio regression capture confirmed the negotiated backend
and reported zero callback underruns and zero XRuns during the tested runs.
This is functional playback evidence, not analog loopback or sample-perfect
continuity measurement.

### Limits

- Results apply only to the two DACs and host phone used in these sessions.
- Rate conversion is proven on the UAC1 AB17X path; the JA11 path is
  primarily exact-match within a 192 kHz ceiling.
- DSD-to-PCM validation are PASS on the tested host (AAudio, USB Auto, USB Pcm). UAC2 DSD→PCM uses 88.2 kHz when advertised; UAC1 uses 44.1 kHz. Native DSD stays deny-by-default without a validated profile.
- AAudio regression validation is PASS, including DSD→PCM on the speaker path.
- No further functional physical checks are open for the JA11 and AB17X configurations under test.
- No electrical loopback, THD, or bus-analyzer capture is claimed.


## Test notes

- Results above reflect the physical tests reported by the tester.
- ADB log capture was performed for the 2026-12-07 USB Direct UAC2 Next/Previous test and the 2026-12-15 UAC1 test; both were reviewed from the companion log repository. The Pause/Resume six-cycle result is recorded as tester-confirmed; the current log snapshot does not contain a dedicated Pause/Resume event trace.
- Device model, Android version, DAC model, source-file formats, and exact repetition counts were not recorded for the 2026-12-04 tests.
- Gapless results are the reported listening-test outcome. This report does not claim instrumented loopback/waveform verification or exhaustive coverage of every format/signature transition.


## USB Direct UAC1 descriptor and complete-track validation (2026-12-19)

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

Test record (2026-12-19). The log records natural track completion for all four native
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


## USB Direct complete-track validation matrix (2026-12-20)

Test record (2026-12-20).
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

## USB Direct disconnect and native teardown validation (2026-12-21)

Test record (2026-12-21).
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

This capture provides physical evidence that the exercised active-unplug path
reaches the native close/drain completion marker for both tested DACs. It does
not provide per-transfer callback counts, a USB bus capture, or an independent
measurement of callback timing. It also contains no explicit Pause/Resume
cycle trace or measured pause latency. Those checks remain open.


## USB Direct interactive controls and volume validation (2026-12-24)

Test record from tester-supplied Android ADB capture (2026-12-24),
reviewed together with the tester's listening confirmation. The capture covers
the AB17X UAC1 and JA11 UAC2 DACs on the Redmi 12C.

**Tested playback configurations**

| DAC / protocol | USB output | Clock / transport |
|---|---|---|
| AB17X / UAC1 (VID:PID `0x001f:0x0b23`) | Stereo PCM24, 48 kHz, Full-Speed, endpoint `0x02`; 96 kHz source was resampled to 48 kHz | UAC1 SET_CUR + GET_CUR readback verified at 48 kHz |
| JA11 / UAC2 (VID:PID `0x2972:0x0102`) | Stereo PCM24, 96 kHz, High-Speed, asynchronous endpoint `0x04`, feedback endpoint `0x85` | UAC2 clock source entity 6 verified at 96 kHz |

The capture contains four `PLAYBACK_START_SUCCESS` events (two per DAC) and no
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


---

# Physical test procedures and technical acceptance criteria

The following sections preserve the detailed test plans, device observations, regression matrices, and diagnostic criteria formerly maintained in separate files. A reported PASS remains scoped to its named device, configuration, and evidence level.


---

## Dsd Physical Test Plan

##### DSD physical test plan

###### Scope and current gate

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


###### Explicit PCM rate preference — 2026-12-18

After preferring 88.2 kHz when the DAC advertises it (then 44.1 kHz, then 48 kHz):

- JadeAudio JA11 (UAC2): `USB_DSD_PCM_RATE_PREFERENCE preferredHz=88200 selectedHz=88200`
  with stable 88.2 kHz 24-bit USB PCM, verified clock, and zero transfer errors.
- AB17X (UAC1): DSD→PCM at 44.1 kHz through EOF.

This closes the DSD-to-PCM physical matrix for the tested devices. Native DSD
remains gated by an empty production profile registry.

###### AAudio DSD→PCM (AAudio DSD validation) — 2026-12-15

Reconfirmed on the host speaker path without a USB DAC. Diagnostics reported
`backend=AAudio`, decoded and output rate 88.2 kHz, signed PCM 24-bit, and zero
callback underruns / xruns during continuous play across track changes. This
satisfies the non-USB DSD decode gate before USB Auto evaluation.

###### Latest physical DSD test baseline — 2026-12-15

Test record (2026-12-15).
The user confirmed that this is the same DAC as the UAC2 PCM log:
VID:PID `0x2972:0x0102`.

##### DSD128 sample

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
not Native DSD128 or DoP128. The latest capture contains no
`USB_DSD_DIRECT_PIPELINE` event.

##### Other sample files in the same capture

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
This is implementation evidence, not physical qualification. A later physical test recorded an Auto-selected DoP carrier on the JA11 with locked
feedback and zero transfer errors (see `PHYSICAL_TEST.md`, USB DSD-to-PCM validation). That run used the legacy **Allow DoP in Auto** setting, which has since
been removed. The current Auto policy attempts descriptor-validated DoP after
Native DSD capability detection fails for DSD64/128. The prior evidence does not
include the raw 352.8 kHz Clock Source GET_RANGE response or enough source-rate
detail to independently certify DoP128 specifically. Treat it as a limited
functional Auto DoP PASS on the JA11, not a general DoP128 qualification or
physical validation of the revised selection policy.

###### Transport feasibility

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

###### Step 1 — evidence capture, no Native DSD claim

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
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > capture
   ```
6. Record the selected transport mode, output label, negotiated clock rate,
   feedback confidence, transfer counters, and any fallback warning.
7. If Auto falls back to PCM, stop here for transport qualification. Record it
   as DSD-to-PCM fallback only; do not report Native DSD or DoP PASS.

###### Step 2 — explicit DoP128 capability test

The JA11 manufacturer explicitly specifies DoP128 and PCM up to 384 kHz, so
352.8 kHz is a valid target to investigate. However, Flowery's existing
physical captures do not include the raw Clock Source GET_RANGE response. This
stage must establish the live capability instead of inferring it from the
highest PCM rate previously tested. A planner rejection is correct only if the
live range excludes 352.8 kHz; do not force a lower carrier rate.



Auto mode evaluates Native DSD first. If no usable Native DSD candidate is
available, current Auto mode evaluates descriptor-validated DoP for DSD64/DSD128
before selecting DSD-to-PCM. The current settings model has no separate
Allow DoP in Auto preference; explicit DoP remains a separate output mode. If a
Native DSD candidate passes planning but its runtime startup later fails
recoverably, the current fallback retries through PCM rather than re-running
DoP selection. The 2026-12-15 DSD128 fallback capture reports the PCM path and contains no
DoP pipeline event, so that capture remains a PCM result only. A later limited
Auto DoP functional PASS on JA11 is recorded separately in
`PHYSICAL_TEST.md`; it does not retroactively change the earlier test record.

1. Confirm that the DSD128 source metadata reports the intended DSD rate and
   channel count.
2. Set the DSD USB output preference explicitly to **DoP** (not Auto or PCM).
3. Clear Logcat, then attempt playback using only the DSD128 sample:
   ```sh
   adb logcat -c
   # Start the DSD128 sample in Flowery with DSD USB output = DoP.
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > capture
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

###### Step 3 — profile qualification for a DAC exposing Native UAC2 DSD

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

###### Step 4 — controlled DSD128 physical test (only after Step 3)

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
5. Capture the log with the command from Step 1. Stop playback normally and
   confirm `USB_STREAM_END status=0 error=none`, no transfer/packet errors,
   no zero-padded frames, and no ring-dry events.
6. Repeat with a longer uninterrupted run only after the short run passes.

A Native DSD128 PASS requires both the expected Native UAC2 mode and clean
physical playback/transport evidence. A PCM fallback, DoP mode, successful file
decode, or an output label alone does not satisfy this criterion.

###### CI and regression requirements

Before and after adding a profile, CI must pass:

- Native DSD parser/serializer/profile and metadata tests.
- UAC2 descriptor and clock-topology tests.
- Native Android target compilation and JNI contract validation.
- Android unit tests and lint.

Add regression fixtures for the exact descriptor and profile tuple. Test
negative cases for wrong VID/PID, interface/alternate, descriptor digest,
packing, bit order, clock divisor, feedback association, and clock readback.
Physical tests supplement these checks; they do not replace them.


###### Step 5 — DSD-to-PCM fallback rate qualification (44.1 / 48 kHz)

This test is separate from Native DSD and DoP qualification. A DSD source
playing through `USB_DSD_PCM_PIPELINE` is a PCM fallback result.

##### 44.1 kHz preferred path

The 2026-12-16 physical capture establishes a UAC1 DSD128-to-PCM 24-bit / 44,100 Hz PASS for VID:PID
`0x001F:0x0B23`. The descriptor snapshot offers both 44,100 and 48,000 Hz,
so the planner correctly prefers 44,100 Hz. The capture reached natural EOF
with verified UAC1 SET_CUR/GET_CUR and zero transfer, packet, padding, or
ring-dry errors. Do not use this dual-rate device to claim the 48 kHz-only
fallback path was physically tested.

##### 48 kHz-only fallback path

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
   adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics FloweryPlayer > capture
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

##### Software regression coverage

The Rust regression suite covers DSD64/128/256 decimation to 44,100 Hz,
44,100 -> 48,000 Hz resampling, chunk-boundary invariance, EOF filter flushing,
and the USB byte-producer boundary. The 48 kHz integration test verifies
stereo 24-bit subslot alignment, the exact intermediate/output rates, and
output frame count against the DSD source duration for all three DSD rates.
These tests do not replace the dedicated physical 48 kHz-only fallback validation.



---

## Gapless Device Validation

##### Gapless physical-device validation

###### Scope

This procedure validates the runtime same-signature AAudio output handoff described in
[gapless playback implementation contract](ARCHITECTURE.md#gapless-playback). It does not qualify USB Direct
for gapless playback: USB Direct retains its independent per-track libusb session.

A tester-reported listening PASS is useful functional evidence, but it is not
proof of sample-continuous output. Keep telemetry, listening observations, and
loopback measurements as separate evidence.

###### Test setup

1. Record the Flowery commit, APK build, Android device/model, OS build, output
   route, and audio format.
2. Choose adjacent tracks with identical sample rate, channel count, decoded
   PCM format, AAudio device ID, and sharing mode.
3. Install the APK built from the commit under test and grant the required
   audio/storage permissions.
4. Clear Logcat before each test series:

   ```sh
   adb logcat -c
   ```

5. Capture the relevant diagnostics after playback:

   ```sh
   adb logcat -d -v threadtime -s FloweryPlayer FloweryDiagnostics FloweryUsbNative > capture
   ```

###### Same-signature handoff

1. Start playback of a queue containing at least three adjacent tracks with
   identical output signatures.
2. Let each track reach natural EOF; do not seek or change routes during the
   handoff.
3. Repeat the queue transition at least ten times, then repeat after a cold
   app launch.
4. Correlate records by playback generation:
   - `AAUDIO_EARLY_TRACK_BOUNDARY`
   - `AAUDIO_NEXT_PRODUCER_ATTACH_COMPLETE`
   - `AAUDIO_NEXT_PRODUCER_PREBUFFER_READY` or
     `AAUDIO_NEXT_PRODUCER_PREBUFFER_TIMEOUT`
   - `AAUDIO_NEXT_PRODUCER_PUMP_STARTED`
   - `AAUDIO_NEXT_PRODUCER_SCHEDULER_STARTED`
   - `AAUDIO_TRACK_BOUNDARY_DRAINED`
   - `AAUDIO_OUTPUT_SIGNATURE_READY`

###### Acceptance criteria

A telemetry-clean handoff requires all of the following for the same retained
output generation chain:

- The next producer attaches to the same sample-rate/channel/format/device-ID/
  sharing-mode signature.
- The queue remains non-empty through the handoff; no `QUEUE_EMPTY` observation
  occurs before the next producer is ready.
- `callbackUnderrunDelta=0` and `xrunDelta=0`; counter resets or decreases
  are UNKNOWN, not PASS.
- The prebuffer barrier reaches ready, and the scheduler-start elapsed time is
  within the recorded tail budget.
- No unexpected output reopen or route transition occurs.
- The tester reports no audible gap, click, or dropout.

A listening PASS plus clean telemetry is still not a bit-perfect or
sample-continuity certification. A captured electrical/analog loopback or
equivalent measurement is required for stronger continuity claims.

###### Changed-signature control case

Repeat with a next track that changes sample rate, channel count, PCM format,
device ID, or sharing mode. The retained-output reuse path must reject the
mismatch and use the explicit output drain/reopen path. Do not count this as a
same-signature gapless PASS.

###### Failure handling and report

Treat prebuffer timeout, empty queue, underrun/XRun increase, scheduler start
outside the tail budget, unexpected signature reuse, or audible interruption
as a failed or inconclusive transition. Preserve the complete log; do not
remove isolated failure events from the evidence.

Record the number of attempted transitions, successful same-signature
transitions, timeouts, counter deltas, tail-budget classifications, audible
observations, and any loopback evidence. State clearly whether the result is
telemetry-clean, listening-confirmed, or instrumentally measured.



---

## Lyrics And Typography Validation

##### Lyrics and typography validation

###### Lyrics loading

- Track selection clears the previous lyric list immediately.
- Every asynchronous lyric result is accepted only when its playback metadata
  generation and selected queue entry still match. Results from superseded
  tracks are discarded.
- Embedded and sidecar lyrics are parsed off the UI and audio-rendering paths.
- Sidecar input is bounded to 2 MiB before decoding and parsing. Embedded lyric
  text is subject to the same character-count ceiling.
- Existing parsers continue to support LRC, plain text, SRT, WebVTT, ASS/SSA,
  TTML, and SAMI/SMI.

###### SQLite lyric index

- Embedded tag lyrics are read through a dedicated Lofty/JNI path during a
  library scan; album-art payloads are not decoded as part of lyric indexing.
- Sidecar matching is case-insensitive and uses the same directory and stem.
  Preferred formats are LRC, ASS/SSA, WebVTT, SRT, TTML, SAMI/SMI, then TXT.
- `track_lyrics` stores one embedded and one sidecar record per stable queue
  identity, including format, synchronization flag, SHA-256 content hash,
  source URI, and sidecar modification time.
- Catalog rows and lyric rows are updated in one SQLite transaction. Existing
  lyric rows survive metadata-only saves; removed tracks cascade-delete their
  lyric records. Schema v4 upgrades add the lyric table without dropping tracks.
- Cached lyrics are loaded before playback falls back to reading the audio or
  sidecar document. Each lyric document remains bounded to 2 MiB.

###### Automated validation

- `TrackLyricsRecordTest` verifies content hashing and input validation.
- `LibraryIndexStoreLyricsIntegrationTest` verifies source separation,
  persistence, metadata-only preservation, transactional rollback, cascade
  cleanup, and v4 schema migration.
- Native catalog tests verify sidecar format precedence and matching.
- `LyricsInputLimitsTest` verifies empty input, the exact 2 MiB boundary, and
  rejection above the limit.
- Existing parser golden fixtures and format-specific tests remain part of CI.
- `InterFontResourceTest` verifies the generated Inter font resource is bundled
  and non-empty in the Android test APK.

###### Physical-device validation

1. Rapidly skip between tracks with different embedded lyrics and sidecar files.
2. Confirm the previous track's lyrics disappear immediately and never reappear
   after a slower file read completes.
3. Test CUE segments and playlist entries that share a source URI but have
   different queue identities.
4. Test tracks with no lyrics, malformed sidecars, and sidecars larger than 2 MiB.
5. Verify lyric scrolling and active-line highlighting remain responsive.
6. Inspect Latin, Greek, Cyrillic, Arabic, Indic, Japanese, and CJK text. Inter
   should render supported glyphs; Android fallback should render other scripts.
7. Verify font weight and layout in light/dark themes, dialogs, settings, and
   Now Playing.

Physical-device checks remain necessary for OEM font fallback and rapid SAF
provider transitions.


---

## SQLite Lyrics Index

##### SQLite lyrics index validation

###### Data model

The `track_lyrics` table is keyed by `(stable_key, source)` and stores:
- `source`: `embedded` or `sidecar`.
- `format`: normalized format extension or `text`.
- `content`: decoded UTF-8 lyric content, bounded to 2 MiB.
- `synchronized`: whether the content uses timed lyric/subtitle cues.
- `content_hash`: SHA-256 of the stored UTF-8 content.
- `source_uri`, `last_modified_ms`, and `source_size_bytes`: source identity and freshness fingerprint. The v6 schema adds `source_size_bytes`; the v5→v6 migration preserves existing tracks and lyric rows, leaving the new field NULL until the next successful source read.

The foreign key references `tracks(stable_key)` with `ON DELETE CASCADE`.
Catalog and lyric updates share one transaction. A metadata-only catalog save
preserves lyric rows; a scan explicitly replaces indexed lyric sources.

###### Embedded lyrics indexing

- Lyrics are extracted through a dedicated Lofty JNI entry point.
- The extraction path does not serialize or base64-encode album artwork.
- Unchanged tracks reuse their indexed embedded lyric record. An empty
  embedded record marks a successful scan of a file with no embedded lyrics,
  avoiding repeated tag reads on every later scan.
- Changed audio files trigger a fresh embedded lyric extraction.
- Unsupported or malformed tags do not abort the library scan.

###### Sidecar lyrics indexing

- Matching is case-insensitive and constrained to the audio file's directory
  and normalized filename stem.
- Preferred formats: LRC, ASS, SSA, WebVTT, SRT, TTML, SAMI, SMI, TXT.
- Sidecar content is read with the existing 2 MiB bounded input reader and
  decoded using BOM/UTF-16/legacy Windows code-page handling.
- The chosen sidecar URI, format, content hash, and modification time are
  indexed. Changed or replaced sidecars are refreshed; removed sidecars are
  removed from the next scan's index.

###### Regression coverage

- Database v4→v5 migration retains catalog rows and creates `track_lyrics`; v5→v6 adds `source_size_bytes` without dropping existing lyric rows.
- Source freshness compares URI, modification time, and byte size. A known source change followed by an unsuccessful read invalidates that source's stale lyric row; an unchanged or unverifiable source is preserved after transient read failures.
- Source-scoped invalidation removes only the requested source and leaves the other lyric source intact.
- Embedded and sidecar records coexist for one track identity.
- Metadata-only saves preserve indexed lyrics.
- A forced lyric insert failure rolls back both track and lyric updates.
- Source-scoped invalidation removes stale sidecar rows without deleting embedded lyrics.
- v5→v6 migration preserves existing lyric content and adds the source-size column.
- Removing a track cascades its lyric records.
- Native catalog tests cover LRC precedence and fallback to a supported
  subtitle sidecar.
- Playback reads indexed lyrics first, then retains the live-read fallback.

###### Physical-device checks

1. Scan a library containing ID3/FLAC embedded lyrics and verify lyrics appear.
2. Scan same-stem LRC, ASS, SSA, VTT, SRT, TTML, SAMI/SMI, and TXT sidecars.
3. Verify LRC wins when multiple matching sidecar formats coexist.
4. Modify a sidecar, refresh its folder, and verify the new content is used.
5. Remove a sidecar and refresh; verify stale sidecar lyrics disappear.
6. Edit metadata without rescanning and verify indexed lyric rows remain.
7. Rapidly switch CUE and playlist entries sharing an audio URI; verify each
   queue identity resolves its own lyric row.
8. Test malformed, unreadable, and over-limit lyric documents.

Physical SAF-provider behavior and OEM-specific storage permissions still
require validation on actual Android devices.



---

## Usb Pcm Validation

##### USB PCM validation matrix

This document separates byte-exact software evidence from formats and transport behavior that have not yet been verified.

##### Streaming interface endpoint-layout validation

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

###### Evidence levels

- **CI byte-exact (previous passing test run):** the decoder-to-PCM-encoder test completed successfully in GitHub Actions. This is software evidence only; it is not a physical DAC or USB bus capture.
- **Pending CI:** a test or implementation was added after the last completed test run, or a previous test failed and has since been corrected. Do not treat it as verified until CI passes on the current commit.
- **Not verified:** no end-to-end byte-exact test currently proves the complete path.
- **Hardware unverified:** no physical DAC validation or USB bus capture has been performed.

###### USB Audio descriptor parser hardening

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

##### Fixed-length AudioStreaming format descriptors

The parser requires the canonical fixed lengths for UAC1 AS_GENERAL (7 bytes),
UAC2 AS_GENERAL (16 bytes), and UAC2 FORMAT_TYPE (6 bytes). Both truncated and
overlong instances invalidate the affected alternate; trailing bytes are not
silently ignored as though the descriptor were canonical. Regression coverage
checks each overlong form and verifies that neither parsing nor PCM planning
exposes it as a playback candidate. This is descriptor hardening only and does
not replace inspection of descriptors emitted by physical DACs.

###### UAC2 clock topology descriptor validation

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

###### Physical UAC1 DAC descriptor regression fixture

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
`docs/PHYSICAL_TEST.md`.

###### Format matrix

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

###### Physical UAC1 DAC regression reference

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
[Physical Device Testing](#usb-direct--uac1-physical-dac-validation-2026-12-15).

Regression coverage spans descriptor parsing and adaptive planning:
- `usb_audio.rs` parses the captured descriptor and checks both alternates,
  endpoint geometry, synchronous mode, absent feedback, UAC1 rate control,
  exact 44.1/48 kHz 24-bit plans, and rejection of direct 96/192 kHz transport.
- `output_compatibility.rs` parses the same captured descriptor and verifies
  that 96/192 kHz, stereo, 24-bit source material selects the advertised
  48 kHz / 24-bit alternate with resampling required.

These tests protect descriptor interpretation and planner decisions. They do
not simulate physical USB transfers or replace repeat hardware testing.

###### Explicit feedback cadence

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

###### USB 2.0 isochronous endpoint capacity boundaries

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
implemented. This does not by itself establish end-to-end SuperSpeed isochronous
scheduling or physical controller/DAC behavior.

###### Compatibility and finalized transport tuple identity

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

##### Regression verification — finalized transport tuple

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

###### USB packet payload path

The native worker now routes each decoded PCM chunk through `copy_pcm_into_packet` before submitting the libusb isochronous transfer. The helper validates whole-frame alignment, rejects chunks larger than the remaining packet capacity, and zero-pads a short final packet.

A host-side test exercises encoder output for WAV PCM 16/24/32 and Float32 through the packet payload helper. This validates the software payload assembly stage; it does not validate libusb URB completion, actual wire contents, endpoint clock behavior, or DAC rendering.

###### Explicit-feedback clock acquisition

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

###### Bit-perfect acceptance criteria

Do not label a format or device bit-perfect until all applicable checks pass:

1. The exact source file's decoded sample codes are known and asserted.
2. Symphonia's concrete output variant and alignment are asserted for that codec and bit depth.
3. The USB encoder output matches the expected PCM bytes exactly.
4. The isochronous packet payload preserves those bytes and frame boundaries.
5. Runtime transfer completion reports full packet lengths without underruns or timeouts.
6. A physical DAC / USB bus capture confirms the negotiated format, sample rate, channel layout, and transmitted payload.

Until criteria 5-6 are met, report the result as **software byte-exact**, not end-to-end hardware bit-perfect.

###### USB packet scheduling and underrun recovery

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

###### USB runtime transfer diagnostics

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

###### USB packet/recovery regression matrix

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

###### USB runtime fault-injection regression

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

###### USB PCM queue wraparound stress regression

A host-side producer/consumer stress test transfers a deterministic PCM byte
sequence through the bounded SPSC queue using varying producer chunk sizes and
varying consumer read sizes. The sequence is long enough to exercise repeated
ring wraparound. The test checks frame alignment, bounded occupancy, complete
drain at EOF, and exact byte-for-byte ordering with no loss or duplication.

This validates queue transport under concurrent host threads. It does not
measure Android scheduler latency, decoder throughput under real workloads,
or USB endpoint behavior; those remain separate runtime and hardware checks.


###### Explicit-feedback callback cadence diagnostics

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

###### Explicit-feedback clock-lock submission gate

Both initial ring priming and steady-state refill use the same tested
submission predicate. Endpoints with an explicit feedback pipe require a
finite positive measured rate and a lock formed from three consecutive stable
samples. A measured rate without that lock cannot authorize audio submission.
Endpoints without an explicit feedback pipe continue to use the nominal
stream clock and do not require a feedback lock.

The native regression test covers missing, unlocked, locked, non-finite, and
zero-rate cases. This is a software gate consistency check; it does not
establish the physical DAC clock's stability or endpoint timing.

###### Explicit-feedback transfer re-arm policy

The worker re-submits a completed explicit-feedback IN transfer only while the
stream remains active. The shared policy gate rejects re-arming during stream
cancellation, feedback-transfer cancellation, end-of-stream, or after a
terminal worker status. A successful feedback sample may update the clock
tracker before the next transfer is armed; malformed completions and decode or
clock-validation failures set a terminal error and therefore cannot restart
polling. Host-side regression tests exercise each shutdown barrier
independently. This verifies the software re-arm decision, not the physical
endpoint's polling cadence or host-controller behavior.


###### Feedback callback dispatch latency validation

Callback-to-worker dispatch latency is computed only when the worker timestamp is not earlier than the callback completion timestamp. Invalid or non-monotonic timestamp pairs are excluded from the average, maximum, and sample count instead of being converted into a misleading zero-latency sample. Host-side tests cover a valid interval, equal timestamps, and reversed timestamps. Runtime values still require measurement on Android hardware under USB playback load.


###### Callback timestamp sentinel safety

Transfer callback timestamps use zero as the unset sentinel. The monotonic callback clock therefore normalizes its first possible zero-microsecond reading to one, preventing a valid first completion from being mistaken for a missing timestamp or cadence baseline. This preserves elapsed intervals because the same normalized clock is used for callback and worker observations. A host regression test covers zero and nonzero values.


###### Explicit-feedback upper clock bound

The nominal USB PCM format remains limited to 768 kHz. Explicit-feedback
validation permits a measured clock up to 110% of that nominal rate, so the
feedback tracker, packet scheduler, and endpoint-capacity calculation must all
accept and reserve up to 844.8 kHz. Clipping packet capacity or rejecting the
measured rate at the nominal 768 kHz ceiling would make the advertised +10%
tolerance internally inconsistent, especially at the maximum nominal rate.
Host regression tests cover the 844.8 kHz boundary; this is not a claim of
physical DAC validation.

###### Transfer-ring and PCM-queue capacity invariant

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


###### Explicit-feedback packet-size boundary regression

The negotiated USB bus speed determines the exact explicit-feedback payload
size: 3 bytes at Full-Speed and 4 bytes at High-Speed. The runtime validates
this independently of the playback OUT endpoint's packet capacity and rejects
mismatched sizes, including High-Speed transaction-multiplier encodings. The
same pure validator is covered by native unit tests so the Android-only stream
startup path does not contain an untested duplicate rule. SuperSpeed playback admission now requires validated endpoint companion
metadata and a service-interval payload within the runtime's supported bound.
This companion gate is not a claim that SuperSpeed scheduling or physical DAC
playback has been validated.


###### Automated regression coverage

Native descriptor, planner, packet-capacity, and lifecycle regression tests
are software checks. Their current CI status is maintained in
[VALIDATION.md](VALIDATION.md). They do not substitute for physical UAC1/UAC2
DAC testing or USB payload capture.

The current parser and runtime admission checks include SuperSpeed companion
descriptors; end-to-end SuperSpeed scheduling and physical controller/DAC
behavior remain unverified.


###### Malformed descriptor regression

Native tests exercise every truncated prefix of representative UAC1 and UAC2
descriptor streams, mutated descriptor length fields, and deterministic
malformed byte sequences. They assert parser panic-safety. UAC1 EP_GENERAL
class-specific endpoint descriptors must have exactly seven bytes; oversized
forms are rejected and cannot produce a playback plan. CI validates this
software behavior only; physical-device descriptor captures remain outstanding.

###### Stale explicit-feedback tolerance after a sample-rate change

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

###### PCM queue back-pressure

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


###### SuperSpeed isochronous companion validation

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

###### DAC-clock-confirmed PCM resampler regression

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

The software planner, resampler output framing, runtime planning guards,
and Android build/test integration are covered by automated checks; current
results are recorded in [VALIDATION.md](VALIDATION.md). These checks do not
verify a physical DAC's clock transition, endpoint timing, analog output, or
USB bus payload. Physical tests with a 48 kHz-only DAC and a multi-rate DAC,
plus a USB bus capture, remain required before making those hardware claims.

###### USB PCM startup prebuffer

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


###### Feedback status semantics when an endpoint is not configured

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


###### Physical feedback and callback cadence observations (2026-12-20)

Test record: physical USB feedback and callback-cadence observation (2026-12-20).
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


###### Physical interactive-control transport observations (2026-12-24)

Test record from tester-supplied Android logcat capture, reviewed with the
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



---

## Usb Pcm Aaudio Hardware Validation

##### USB PCM & AAudio Hardware Validation

This checklist validates the real Android audio-device lifecycle. Host CI can compile and unit-test routing policy, but it cannot validate USB host timing, physical DAC clocks, Android device callbacks, or audible playback.

###### Expected route-transition policy

| Event | Selected output | Position after reopen | Playback |
|---|---|---:|---|
| USB DAC attached while AAudio is active | USB Direct | Track start (00:00, including the active CUE segment start) | Paused; user must press Play |
| USB DAC detached while USB Direct is active | Newest eligible AAudio output (LIFO) | Preserve elapsed track position | Paused; user must press Play |
| Switch among AAudio outputs (speaker, wired/AUX, Bluetooth) | Most recently connected eligible output (LIFO) | Preserve elapsed track position | Paused; user must press Play |
| Newest external output detached | Previous eligible output in arrival order | Preserve elapsed track position | Paused; user must press Play |
| No eligible external output remains | Built-in speaker | Preserve elapsed track position | Paused; user must press Play |

A route transition must never auto-resume playback. The old stream/session must be torn down before the replacement starts. The replacement stream is opened paused.

###### Device test matrix

1. Start a 44.1 kHz track on the built-in speaker. Connect a USB DAC while playing.
   - Confirm OUTPUT_ROUTE_REOPEN reports target USB.
   - Confirm the player becomes paused and reports position 0 for the track.
   - Confirm there is no USB PCM until Play is pressed.
   - Press Play and verify playback starts from the beginning.
2. While USB Direct is playing, disconnect the DAC.
   - Confirm USB transfer cancellation and teardown complete.
   - Confirm fallback to the newest eligible AAudio output.
   - Confirm the player is paused and its elapsed position is retained.
   - Press Play and verify playback resumes at that position.
3. While AAudio is playing, connect wired/AUX, then Bluetooth.
   - Confirm the latest eligible connection wins (LIFO).
   - Confirm every transition pauses playback and preserves the elapsed position.
   - Confirm each transition requires a manual Play action.
4. Disconnect the newest external output.
   - Confirm the previous eligible output becomes selected.
   - Confirm no automatic playback occurs.
5. Repeat with 44.1, 48, 88.2, and 96 kHz sources where supported by the DAC; include 16-, 24-, and 32-bit PCM sources.
6. Repeat attach/detach while paused, during seek, near EOF, and during a CUE segment.
   - Verify there is no duplicate worker, stale callback, PCM reordering, or playback beyond the segment boundary.
7. Verify repeated rapid attach/detach events settle on the latest connected eligible output and do not leave a stale USB session or AAudio stream.

###### Diagnostics to capture

Capture adb logcat -v threadtime filtered to:

- FloweryDiagnostics
- FloweryUsbNative
- AAudio

For each transition, record device name/type/ID, selected backend, sample rate, bit depth, playback position, USB transfer status, AAudio XRun count, and whether Play was pressed manually.


###### Extended stress protocol

##### USB DAC hot-plug / hot-unplug

Run on a physical Android device with USB host/OTG support and a class-compliant DAC:

1. Perform at least 100 attach/detach cycles while the player is idle, then 100 cycles while paused, then 100 cycles while playing. Keep the same test track and record each cycle number.
2. During a playing cycle, unplug the DAC at different points: immediately after Play, during steady-state PCM, while seeking, and within the final 2 seconds of a track/CUE segment.
3. After every unplug, require all submitted isochronous and feedback transfers to receive cancellation callbacks before the USB session and file descriptor are released.
4. Reconnect the same DAC and verify the session can be opened cleanly. Also repeat with a second DAC to detect stale device/session identity.
5. Treat a worker join timeout, transfer-drain timeout, panic, or retained-session diagnostic as a failed cycle. Never force-close a session whose transfer ownership is uncertain.

Expected invariants:
- No use-after-free, native crash, ANR, stuck USB permission state, duplicate transfer worker, or permanently wedged route.
- A failed transfer drain must retain the native session/connection rather than free callback-owned buffers.
- Repeated events must settle on the latest eligible route; manual Play remains required after route transitions.

##### AAudio teardown race

1. Repeat at least 100 AAudio open/start/pause/stop/close cycles on the built-in speaker.
2. Repeat while switching between speaker, wired/AUX, and Bluetooth. Include rapid device arrival/removal and seek requests issued immediately before teardown.
3. Verify the scheduler thread is joined before the AAudio stream and callback-owned output buffer are released.
4. Verify callbacks stop after stream close, the next stream opens without stale scheduler activity, and no old session can publish a seek after cancellation.
5. Capture AAudio state, device ID, XRun count, scheduler status, and native errors for each cycle.

A cycle fails on a native crash, callback after close, stale PCM from the previous session, duplicate scheduler, unbounded teardown wait, or an unexpected automatic resume.

##### Seek / position accuracy

Use the same lossless test file with known duration and deterministic seek points (0 ms, 1 s, 10 s, midpoint, and the final 2 s). Repeat on USB PCM and each AAudio route.

- After seek completes, the reported playback position must be within one PCM frame of the decoder's actual seek position; UI millisecond display may truncate by less than 1 ms.
- Confirm the first audible PCM after seek corresponds to the requested decoder position, not buffered pre-seek samples.
- Seek repeatedly while playing and paused; then unplug the DAC during an in-flight USB seek and switch AAudio routes during an in-flight AAudio seek.
- Confirm CUE seeks remain clamped to the active segment bounds and never leak samples from adjacent tracks.
- Record requested milliseconds, decoder-returned milliseconds, sample rate, frame position, and the first post-seek timestamp.

Useful capture command:

```sh
adb logcat -c
adb logcat -v threadtime FloweryDiagnostics:I FloweryUsbNative:I AAudio:I '*:S'
```

These cycle counts are a manual hardware stress plan, not a claim that CI executed physical USB or AAudio devices.

###### Android playback lifecycle and wake-lock validation

Run on the same physical phone used for USB DAC testing. Start playback manually
and capture a baseline before each sequence.

1. Start a 44.1 kHz USB Direct track and confirm
   `PLAYBACK_WAKE_LOCK acquired` appears once playback is active.
2. Press HOME and leave the screen off for at least five minutes. Confirm the
   track remains audibly continuous, the foreground playback service remains
   present, and the `com.waizusora.flowery:Playback` partial wake lock remains
   held while playback is active.
3. Return to Flowery, pause, and confirm the wake-lock release log and that
   `dumpsys power` no longer lists the Flowery playback lock as held. Resume
   and verify acquisition occurs again.
4. Stop playback. Confirm the lock is released and remains released.
5. While playing, remove Flowery from Recents without using Settings' Force Stop.
   Record whether Android calls `onTaskRemoved`, whether the media foreground
   service remains, and whether playback continues. This behavior may vary by
   Android/OEM policy; do not treat task removal as equivalent to Force Stop.
6. Reconnect the DAC, grant USB permission if Android asks, and press Play
   manually. Verify a fresh USB session starts and no old callback or wake lock
   remains associated with the previous session.
7. Repeat service teardown while paused and while playing. On normal destruction,
   require `PLAYBACK_WAKE_LOCK released after engine teardown`; confirm the
   PowerManager snapshot no longer shows the tagged lock held.

Capture at each step:

```sh
adb shell dumpsys power
adb shell dumpsys activity services com.waizusora.flowery
adb shell dumpsys media_session
adb logcat -d -v threadtime -s FloweryDiagnostics FloweryUsbNative AndroidRuntime ActivityManager
```

A lock acquisition log is not enough to pass. Verify the actual held-lock state
through `dumpsys power`, and verify release on pause, stop, and service teardown.
Record audible playback separately from service/process presence.

###### CI versus physical validation

- AndroidOutputRouteSelectionTest covers deterministic LIFO selection and route-transition position policy.
- gradle testDebugUnitTest validates the JVM-side routing tests.
- Android native cargo ndk check --tests compiles Android-only AAudio test code; it does not execute it.
- A physical Android device and USB DAC are required to mark the hardware matrix above as passed. No physical DAC result should be inferred from CI.



---

# Standard ADB capture procedure

Run from a host with Android Platform Tools installed and the test device authorized. Use a separate output directory for each test session. Start with the device identity and software build, clear the prior buffer, reproduce one test case, then capture the complete log and system snapshots before disconnecting the DAC or changing routes.

```bash
mkdir -p flowery-capture
adb devices -l
adb shell getprop ro.product.manufacturer > flowery-capture/device-manufacturer
adb shell getprop ro.product.model > flowery-capture/device-model
adb shell getprop ro.build.fingerprint > flowery-capture/build-fingerprint
adb shell getprop ro.build.version.release > flowery-capture/android-release
adb shell getprop ro.build.version.sdk > flowery-capture/android-api
adb shell dumpsys package com.waizusora.flowery > flowery-capture/package-info
adb logcat -c
# Reproduce exactly one test case now, through natural EOF where applicable.
adb logcat -d -v threadtime > flowery-capture/logcat-full
adb logcat -d -v threadtime -s FloweryDiagnostics FloweryUsbNative FloweryPlayer AAudio AndroidRuntime ActivityManager > flowery-capture/flowery-audio-logcat
adb shell dumpsys audio > flowery-capture/audio-state
adb shell dumpsys media_session > flowery-capture/media-session
adb shell dumpsys activity services com.waizusora.flowery > flowery-capture/flowery-service
adb shell dumpsys power > flowery-capture/power-state
# Best effort: some Android USB descriptor dump implementations throw exceptions.
adb shell dumpsys usb > flowery-capture/usb-state 2>&1 || true
```

For a live capture during a long playback run, use a host terminal and stop it only after the track reaches natural EOF:

```bash
adb logcat -v threadtime -s FloweryDiagnostics FloweryUsbNative FloweryPlayer AAudio AndroidRuntime ActivityManager > flowery-capture/live-playback
```

Capture one file per scenario where possible: speaker, wired headset/AUX, AAudio output, lyrics load/seek/track change, USB Direct UAC1, USB Direct UAC2, USB volume, DAC unplug/replug, and DSD-to-PCM/DoP/Native mode. Record the source file and codec, requested and actual output tuple, route/backend, DAC VID:PID and descriptor snapshot, Android build, app version, start/end state, and whether playback reached natural EOF. Preserve raw logs; do not trim away startup, clock negotiation, feedback acquisition, transfer summaries, stream end, or teardown records.

## Physical test category coverage index

| Category | Coverage retained in this document | Evidence boundary |
|---|---|---|
| Speaker | Playback, pause/resume, ReplayGain, gapless, route transitions | Tester-reported physical functional PASS; no analog loopback claim |
| Wired audio (AUX/headset) | Playback, pause/resume, ReplayGain, gapless, route transitions | Tester-reported physical functional PASS |
| AAudio | PCM rates, DSD-to-PCM, callback underrun/xrun diagnostics, teardown and route lifecycle procedures | Separate Android-managed path; not USB Direct |
| Lyrics | Embedded/sidecar discovery, LRC and timed-text formats, ASS/SSA parsing/display, SQLite embedded and sidecar indexing, track changes | Functional UI and fixture/index evidence; no claim that all subtitle styling is rendered |
| USB Direct — UAC1 | Descriptor parsing, 16/24-bit PCM, 44.1/48 kHz, clock SET_CUR/readback, volume, recovery | PASS only for captured AB17X descriptor/device configuration |
| USB Direct — UAC2 | 16/24/32-bit PCM at 44.1/48/96/192 kHz on tested JA11, feedback/clock, volume, pause/resume, route/replug | PASS only for captured JA11 descriptor/device configuration |
| USB DAC lifecycle | Pause/resume, seek, EOF, unplug/replug, output transition, transfer drain | Functional and runtime log evidence; not USB bus analyzer or analog fidelity proof |
| DSD | AAudio and USB DSD-to-PCM fallback, limited Auto DoP observation, Native DSD qualification gates | Native DSD/DoP support remains device-profile and descriptor gated; do not generalize |

A test category is not complete merely because its procedure exists. Keep results as PASS, FAIL, NOT TESTED, or UNKNOWN with device identity and evidence. CI/software tests must never be substituted for physical playback evidence.
