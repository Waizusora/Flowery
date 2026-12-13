# Physical Device Testing

## Tested

Physical-device results reported on 2026-12-04.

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
- USB DAC UAC1 — not tested because compatible hardware was unavailable.
- SuperSpeed USB — not tested because compatible hardware was unavailable.
- UAC3 DAC — not tested because compatible hardware was unavailable.

### Lyrics files

- ASS sidecar parsing and display: PASS
- SSA sidecar parsing and display: PASS

ASS and SSA results were confirmed by the tester from the uploaded Flowery diagnostics log. This confirms that the files were discovered and parsed into lyric lines; it is not a claim that every ASS/SSA feature or styling directive is rendered.

## Test notes

- Results above reflect the physical tests reported by the tester.
- ADB log capture was performed for the 2026-12-07 USB Direct UAC2 Next/Previous test and reviewed from the companion log repository. The Pause/Resume six-cycle result is recorded as tester-confirmed; the current log snapshot does not contain a dedicated Pause/Resume event trace.
- Device model, Android version, DAC model, source-file formats, and exact repetition counts were not recorded for the 2026-12-04 tests.
- Gapless results are the reported listening-test outcome. This report does not claim instrumented loopback/waveform verification or exhaustive coverage of every format/signature transition.
