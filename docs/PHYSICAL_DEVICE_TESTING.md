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

### USB Direct — UAC1 physical DAC validation (2026-12-15)

<badge>PASS — tested configuration only</badge>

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
