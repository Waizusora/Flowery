# Physical Device Testing

## Tested

Physical-device results updated through 2026-12-15.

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

Evidence source: [flowery-uac2-test.log](https://github.com/Waizusora/log/blob/main/flowery-uac2-test.log).
This is a review of the captured USB transport diagnostics, not a USB bus-analyzer
capture or electrical/analog loopback measurement.

| PCM tuple | Captured result | Interpretation |
|---|---:|---|
| 16-bit / 44.1 kHz | Clean retest: 5,001 transfers; no transfer/packet errors, padding, or ring-dry events | The uploaded capture ends before a matching `USB_STREAM_END`; this file alone does not prove natural EOF completion. The earlier 44.1 kHz session recorded one ring-dry event. |
| 16-bit / 48 kHz | 4,224 transfers; `status=0`, `error=none` | Manually stopped; not a natural-EOF soak. |
| 16-bit / 96 kHz | 60,000 transfers; 5,760,000 frames; expected and actual bytes both 23,040,000 | Natural EOF; zero transfer errors, packet errors, zero-padded frames, and ring-dry events. |
| 16-bit / 192 kHz | 60,000 transfers; 11,520,000 frames; expected and actual bytes both 46,080,000 | Natural EOF; zero transfer errors, packet errors, zero-padded frames, and ring-dry events. |
| 24-bit / 48 kHz | 1,356 transfers; `status=0`, `error=none` | Manually stopped. |
| 32-bit / 44.1 kHz | 1,054 transfers; `status=0`, `error=none` | Manually stopped. |
| 32-bit / 96 kHz | 1,706 transfers; `status=0`, `error=none` | Manually stopped. |
| 32-bit / 192 kHz | 1,539 transfers; `status=0`, `error=none` | Manually stopped. |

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
control pair is host-programmable (`0b11`), and every recorded
`UAC2_CLOCK_READY` entry reports the active clock equal to the requested rate.

The log records verified UAC2 clock negotiation and locked feedback during the
captured sessions. Each of the eight captured stream starts logged a zero-length
first feedback packet (`received=0, expected=4`) and entered the non-terminal
`USB_FEEDBACK_ACQUIRE_RETRY` path; subsequent samples locked and playback
continued. This is a repeatable startup transient, not a steady-state transfer
failure, and should remain tracked rather than described as a one-off. The clean
44.1 kHz retest had no ring-dry event, unlike the earlier attempt.
Bit-perfect-candidate diagnostics and clean transfer counters are transport
evidence; they do not prove analog output fidelity.

The following combinations are not present in this log snapshot and must not be
marked physically verified from this artifact alone: 24-bit at 44.1/96/192 kHz,
and 32-bit at 48 kHz. A DAC's advertised capability is not a substitute for a
recorded playback test. Keep any results from separate captures explicitly
referenced rather than merging them into this log's evidence.

#### DSD qualification status

DSD is a separate validation phase. The current production UAC2 Native DSD
profile registry is empty, so a UAC2 RAW_DATA alternate is not authorized for
Native DSD transfer. DSD playback that falls back to PCM validates the DSD
decoder and PCM fallback only; it is not a Native DSD or DoP result.

The prior DSD128 observation (source `decaud-goldberg-var5-dsd128`)
used `USB_DSD_PCM_PIPELINE` / `dsd_pcm_decimator` and reached the DAC as
PCM 24-bit / 88.2 kHz on alternate 2 with a 3-byte subslot. Clock negotiation
was verified, feedback was locked, and the approximately 20-second manually
stopped run recorded zero transfer errors, packet errors, and ring-dry events.
Its bit-perfect-candidate flag was false. This is a successful DSD-to-PCM
fallback observation only; it is not Native DSD128 or DoP128 validation.

For this DAC, the stated DSD ceiling is DSD128. DoP128 requires an exact
352.8 kHz PCM carrier alternate (DSD rate divided by 16), 24 valid bits, and a
3- or 4-byte subslot with no conversion. The DAC's currently recorded PCM
capability ceiling is 192 kHz, so DoP128 is not established as available.
Native UAC2 DSD requires a separately qualified device profile covering the
exact VID/PID, interface/alternate, channel/subslot geometry, packing, bit
order, and clock divisor. Do not infer these values from RAW_DATA or from the
DSD128 marketing/specification label.

See [DSD physical test plan](DSD_PHYSICAL_TEST_PLAN.md) before beginning that
separate phase.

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

## Test notes

- Results above reflect the physical tests reported by the tester.
- ADB log capture was performed for the 2026-12-07 USB Direct UAC2 Next/Previous test and the 2026-12-15 UAC1 test; both were reviewed from the companion log repository. The Pause/Resume six-cycle result is recorded as tester-confirmed; the current log snapshot does not contain a dedicated Pause/Resume event trace.
- Device model, Android version, DAC model, source-file formats, and exact repetition counts were not recorded for the 2026-12-04 tests.
- Gapless results are the reported listening-test outcome. This report does not claim instrumented loopback/waveform verification or exhaustive coverage of every format/signature transition.
