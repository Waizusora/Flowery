# Physical Device Testing

This document is the single record of physical-device results and repeatable hardware procedures. Results are grouped by feature and device, not by development phase. A PASS applies only to the tested route, hardware, format, and evidence level.

## Current test summary

| Category | Device / route | Latest result | Scope |
|---|---|---|---|
| AAudio speaker | Built-in Android speaker | PASS — 2026-12-28 (latest; earlier coverage retained) | PCM playback, natural EOF/track handoff, pause/resume, Next, ReplayGain, gapless, and DSD-to-PCM; no analog loopback |
| Wired audio | AUX / wired headset | PASS — 2026-12-28 | PCM playback, natural EOF/track handoff, pause/resume, and Next; no audible glitches reported |
| Bluetooth | Android-managed Bluetooth A2DP (AAC) | PASS — 2026-12-28 | PCM playback, natural EOF/track handoff, pause/resume, and Next; no audible glitches reported |
| Synchronized lyrics | LRC and timed formats | Software PASS | Parsing and playback synchronization regressions; physical timing-error bound not measured |
| Plain lyrics | Untimed text | Software PASS | Parsing and display; no timing-accuracy claim |
| USB Direct UAC1 | AB17X, VID:PID 0x001f:0x0b23 | PASS — 2026-12-24 | PCM16/24 at 44.1/48 kHz, 96 kHz source conversion to 48 kHz, clock readback, volume, and interactive controls |
| USB Direct UAC1 | AB13X | 48 kHz PASS; 44.1 kHz safely rejected — 2026-12-26 | UAC1 SET_CUR/GET_CUR clock verification; 4 successful 48 kHz starts and 8 rejected 44.1 kHz attempts |
| USB Direct UAC1 DSD fallback | AB17X | PASS — 2026-12-16 | DSD128 to PCM24/44.1 kHz, natural EOF and verified UAC1 clock control; not a 48 kHz-only fallback test |
| USB Direct UAC2 | JA11, VID:PID 0x2972:0x0102 | Functional PASS with transport exception — 2026-12-24 | PCM rates, clock/feedback, volume, pause/resume, reconnect; one feedback transfer ended with status 5 |
| USB DAC lifecycle | AB17X and JA11 | PASS — 2026-12-21 | Active disconnect, native transfer drain, reconnect, and subsequent playback |
| DSD-to-PCM | AAudio and USB PCM fallback | PASS — 2026-12-18 | Tested source/device combinations only |
| Native DSD, DoP128, SuperSpeed, UAC3 | No qualified physical profile/configuration | NOT TESTED | Hardware and protocol qualification remains required |

A software PASS is not a physical playback PASS. A listening PASS does not prove bit-perfect output, analog fidelity, measured latency, or USB bus payload identity.

## AAudio and Android-managed audio

### Built-in speaker / AAudio

**Result: PASS — 2026-12-15, tested device and runs only.**

- Physical playback, pause/resume, ReplayGain, gapless playback, and track changes passed.
- PCM playback was exercised at 44.1, 48, 88.2, and 192 kHz.
- Runtime snapshots reported backend=AAudio, callbackUnderruns=0, and xrunCount=0 during the captured continuous-play and track-change windows.
- DSD-to-PCM behavior is summarized once in the DSD qualification section below; it is not Native DSD or DoP.
- The result is functional playback and runtime-diagnostic evidence, not analog loopback or sample-perfect continuity measurement.

### Built-in speaker / AAudio — latest physical run

**Result: PASS — 2026-12-28, tested Android host and captured run only.**

- The test exercised playback to natural track completion, natural track progression, pause/resume, explicit Next, and subsequent natural track completion/transition.
- The tester reported no audible dropouts, crackling, stutter, or gaps during playback, pause/resume, or track changes.
- The AAudio diagnostic capture contained 110 `AUDIO_PIPELINE` samples. The observed samples reported `callbackUnderruns=0` and `xrunCount=0`.
- The natural handoff record reported zero callback-underrun and XRun deltas and remained within the tail budget.
- The active output was confirmed as `AUDIO_DEVICE_OUT_SPEAKER`.
- The earlier 2026-12-15 PCM-rate and DSD-to-PCM coverage remains recorded above; this 2026-12-28 run does not replace or expand its format matrix.

### Wired headset — AAudio

**Result: PASS — 2026-12-28, tested AUX / wired-headset route only.**

- The test used the same natural-completion, natural track-transition, pause/resume, and explicit Next sequence as the built-in speaker run.
- The tester reported no audible dropouts, crackling, stutter, or gaps.
- The active output was confirmed as `AUDIO_DEVICE_OUT_WIRED_HEADSET`.
- Captured AAudio pipeline samples reported `callbackUnderruns=0` and `xrunCount=0`; the reviewed natural handoff had `callbackUnderrunDelta=0`, `xrunDelta=0`, and `tailBudgetStatus=WITHIN_BUDGET`.
- AudioFlinger reported normal-mixer underrun counters `partial=0` and `empty=0`. A small FastMixer counter is a system-level statistic and is not treated as an AAudio callback underrun.

### Bluetooth A2DP — AAudio

**Result: PASS — 2026-12-28, tested Android-managed Bluetooth route only.**

- The test exercised playback, natural track completion/progression, pause/resume, explicit Next, and subsequent natural track transition.
- The tester reported no audible dropouts, crackling, stutter, or gaps.
- The captured A2DP route used AAC. AudioFlinger showed an A2DP output thread at 44.1 kHz, PCM16, stereo, and the active AAudio player was reported at 44.1 kHz stereo.
- The inspected AudioFlinger snapshot reported normal-mixer underruns `partial=0`, `empty=0`; the A2DP AudioTrack showed zero underruns.
- The available Bluetooth capture does not establish a continuous AAudio callback/XRun counter history for the whole session. Do not infer `callbackUnderruns=0` or `xrunCount=0` from the AudioFlinger counters.
- The capture also includes route changes involving Bluetooth SCO and the built-in speaker before/around the stable A2DP output. The PASS applies to the confirmed A2DP media route, not to SCO voice audio or every intermediate route transition.

### Android-managed output-route behavior

- Output transitions were exercised across speaker, wired, Bluetooth, and USB Direct. Route changes pause playback and require an explicit user Resume; automatic resume is not expected.
- These results are limited to the tested Android host and routes. A listening PASS and framework counters do not prove bit-perfect output, analog fidelity, measured latency, or sample-perfect continuity.

## Lyrics

### Synchronized lyrics

- LRC parsing and timed-line handling pass the software regression suite.
- Playback UI behavior covers track changes, seeking, pause/resume, and active-line updates.
- No physical synchronization-error bound, frame-accurate timing measurement, or instrumented audio-to-display latency was recorded.

### Plain lyrics

- Plain-text lyric parsing and display pass the parser/UI tests.
- The UI procedure covers loading, scrolling, and track changes.
- Untimed text has no synchronization-accuracy claim.

### Other lyric formats and indexing

- ASS and SSA sidecar parsing and display passed. This does not establish rendering support for every styling directive.
- Embedded and sidecar lyric indexing is covered by automated parser/database tests. It is not a claim that every SAF document provider has been physically qualified.
- Supported formats include LRC, TXT, SRT, WebVTT, ASS/SSA, TTML, and SAMI/SMI.

## USB Direct

### UAC1 — AB17X

**Device:** VID:PID 0x001f:0x0b23, USB Full-Speed, UAC1. The captured descriptor is 295 bytes: an 18-byte device descriptor and a 277-byte configuration descriptor.

| Alternate | PCM format | Advertised rates | Endpoint | Synchronization | Maximum packet |
|---|---|---|---|---|---:|
| 1 | Stereo PCM24, 3-byte subslot | 44.1 / 48 kHz | OUT 0x02 | Synchronous | 576 bytes |
| 2 | Stereo PCM16, 2-byte subslot | 44.1 / 48 kHz | OUT 0x02 | Synchronous | 384 bytes |

Both alternates advertise UAC1 sampling-frequency control and have no explicit feedback endpoint. That is valid for these synchronous OUT endpoints; do not generalize it to asynchronous UAC1 endpoints.

**Physical results**

| Date | Test | Result |
|---|---|---|
| 2026-12-15 | Initial playback at 44.1/48 kHz, including PCM24 | PASS; seven playback starts. Of 87 transfer-summary observations, 56 were at 44.1 kHz and 31 at 48 kHz; all reported zero transfer errors, packet errors, zero-padded frames, and ring-dry events. |
| 2026-12-19 and 2026-12-20 | Complete-track PCM16/24 matrix at 44.1/48 kHz; 2026-12-20 repeated the 2026-12-19 tuples | PASS on both dates; clock readback was verified. The 2026-12-19 capture did not preserve per-track transfer-error counters. |

The 2026-12-16 DSD128 result is specifically a 44.1 kHz output PASS. The descriptor advertises both 44.1 and 48 kHz, and the planner prefers 44.1 kHz when available. It does not test the 48 kHz-only fallback path.


### UAC1 — AB13X

**Device:** AB13X USB Audio, UAC1. Physical capture date: 2026-12-26. The preserved runtime evidence identifies playback endpoint OUT 0x03, stereo PCM, USB Full-Speed, and a 384-byte maximum packet.

**Physical clock-verification results**

| Requested rate | SET_CUR | GET_CUR active rate | Playback result | Evidence |
|---:|---|---:|---|---|
| 48,000 Hz | 3 bytes transferred | 48,000 Hz | PASS | 4 successful playback starts; 2 captured sessions reached natural EOF |
| 44,100 Hz | 3 bytes transferred | 48,000 Hz | REJECT — SAFE | 8 attempts; each failed clock verification before USB streaming began |

For 48 kHz, each successful start recorded verified clock confidence, matching required/active source rates, and successful stream status. The two preserved natural-EOF sessions each completed 4,985 transfers and 1,914,048 played frames. Periodic transfer summaries reported zero transfer errors, packet errors, zero-padded frames, ring-dry events, and PCM queue waits; expected and actual byte counts matched.

For 44.1 kHz, SET_CUR completed with all three bytes transferred, but GET_CUR consistently returned 48 kHz. Flowery rejected playback because the active clock did not match the requested source rate. No USB stream was started for these rejected attempts.

**Interpretation and limits**

- This is evidence of successful 48 kHz playback and fail-safe rejection of 44.1 kHz on this tested AB13X configuration.
- A successful SET_CUR transfer is not proof that the DAC changed its active sampling clock; GET_CUR readback is the deciding evidence.
- The capture does not establish why the device continued to report 48 kHz after the 44.1 kHz request. The cause remains undetermined; do not attribute it to firmware, descriptor behavior, or hardware without further evidence.
- The 44.1 kHz outcome is a safe rejection, not a Flowery playback defect. Do not add resampling or weaken clock verification based on this result.
- This test does not establish support for other rates, bit depths, channels, alternate settings, or AB13X hardware revisions.



### UAC2 — JadeAudio JA11

**Device:** VID:PID 0x2972:0x0102, USB High-Speed. The captured configuration descriptor is 506 bytes. AudioStreaming playback is interface 2:

| Alternate | PCM format | Endpoint |
|---|---|---|
| 1 | Stereo PCM16, 2-byte subslot | OUT 0x04 |
| 2 | Stereo PCM24, 3-byte subslot | OUT 0x04 |
| 3 | Stereo PCM32, 4-byte subslot | OUT 0x04 |

The asynchronous data OUT endpoint is 0x04; the explicit feedback IN endpoint is 0x85. The clock source is entity 6 on AudioControl interface 0. The device uses a separate UAC2 clock-control path; a descriptor candidate alone is not proof of an active rate until runtime clock negotiation/readback succeeds.

**Physical results**

| Date | Test | Result |
|---|---|---|
| 2026-12-15 | PCM16/24/32 at 44.1, 48, 96, and 192 kHz | PASS for all twelve advertised tuples. The 60,000-transfer long runs were specifically preserved for PCM16/96 and PCM16/192; do not generalize that duration to every tuple. |
| 2026-12-20 | Complete-track PCM24 and feedback/callback cadence matrix | PASS at 44.1, 48, 88.2, 96, 176.4, and 192 kHz. All six sessions reached natural EOF with successful stream-end status, with no resampling or bit-depth/sample-format conversion. |

The two preserved 60,000-transfer long runs were:
- PCM16 / 96 kHz: 5,760,000 frames and 23,040,000 expected/actual bytes.
- PCM16 / 192 kHz: 11,520,000 frames and 46,080,000 expected/actual bytes.

A separate clean PCM16 / 44.1 kHz retest ran for about 71 seconds and 70,017
transfers with exact byte accounting and zero transfer, packet, padding, and
ring-dry errors. Do not treat these long-run counts as coverage for every
bit-depth/rate combination.

The transfer summaries for the six 2026-12-20 sessions reported zero transfer
errors, packet errors, ring-dry events, PCM queue waits, and zero-padded frames.
Observed expected/actual byte counters matched, and minimum PCM queue occupancy
remained positive. These were periodic snapshots, not per-session final byte
counters.

The 2026-12-20 feedback observations reported these maximum callback intervals:

| Nominal rate | Last observed estimate | Maximum callback interval | Delayed intervals |
|---:|---:|---:|---:|
| 44.1 kHz | 44,058.656 Hz | 5.037 ms | 3 |
| 48 kHz | 48,000.000 Hz | 4.056 ms | 1 |
| 88.2 kHz | 88,105.144 Hz | 9.217 ms | 14 |
| 96 kHz | 96,000.000 Hz | 5.658 ms | 13 |
| 176.4 kHz | 176,260.269 Hz | 7.016 ms | 1 |
| 192 kHz | 192,000.000 Hz | 3.802 ms | 0 |

The feedback endpoint advertises a 1 ms polling interval. The diagnostic classifies an interval as delayed only when it exceeds four descriptor periods. The captures do not establish why some callbacks were late, and they show no corresponding audio loss. Do not interpret a delayed callback observation as a USB compliance verdict.

### USB Direct controls and volume

The 2026-12-24 capture covered AB17X UAC1 at PCM24/48 kHz and JA11 UAC2 at PCM24/96 kHz.

| DAC | PCM output | Control result |
|---|---|---|
| AB17X UAC1 | PCM24/48 kHz | Volume readback succeeded on both writable channels; a 96 kHz source was resampled to 48 kHz. |
| JA11 UAC2 | PCM24/96 kHz | Volume readback succeeded on both writable channels; one later feedback transfer ended with status 5. |

- Across 25 transfer-summary observations (12 UAC1 and 13 UAC2), transfer
errors, packet errors, zero-padded frames, and ring-dry events were zero;
expected and actual byte counts matched in every observed summary. PCM queue
waits were 2 in the UAC1 observations and 0 in the UAC2 observations.
- Pause/resume telemetry included idle-wait and rebuffer/recovery observations. Those event counts are not a verified count of independent manual control cycles.
- The JA11 feedback endpoint returned two zero-length startup packets and entered the retry path. One later stream ended with feedback transfer status 5 and USB_STREAM_END status=-1 after 6,257 completed transfers. The cause is unknown.
- The capture recorded 12 normal stop endings, one feedback-error ending, six
session-open events, and five native-drain markers. It ended while the final
playback session was active, so teardown of that final session was not
established.

Do not describe the entire 2026-12-24 capture as error-free. The audible result and clean transfer-summary windows are positive evidence; the status-5 stream termination remains a separate unresolved transport exception.

## USB DAC lifecycle and playback controls

### Pause/resume and track navigation

The 2026-12-07 UAC2 test record reports six consecutive pause/resume cycles and eight NEXT plus eight PREVIOUS actions (16 track transitions). The tester reported normal audible playback without noise.

The preserved diagnostic review recorded 17 playback starts, zero fatal/native/packet
errors, locked feedback, a maximum submit gap of 8,235 microseconds, and a
maximum callback-to-resubmit interval of 6,758 microseconds. It did not contain
dedicated pause/resume event markers, so no pause latency or exact transfer
count during paused intervals is claimed.

### Disconnect, teardown, and reconnect

**Result: PASS for the tested active-disconnect paths — 2026-12-21.**

Eight USB Direct playback starts were exercised on the Redmi 12C at stereo PCM24/48 kHz: four AB17X UAC1 and four JA11 UAC2 sessions.

| DAC | Observed detach/stop endings |
|---|---|
| AB17X UAC1 | Three active-stream disconnects reported device-disconnect status 5; one stream ended cleanly during an output-route transition. |
| JA11 UAC2 | Four feedback-transfer failures reported device-disconnect status 5, followed by stream termination and Android detach notification. |

- Active unplug produced device-disconnect transfer errors, which are expected for deliberate removal and are not natural-EOF failures.
- All eight sessions reached SESSION_CLOSE_NATIVE_DRAINED before the retained Android USB connection was closed.
- No unsafe-close marker, fatal teardown diagnostic, or Android runtime crash was observed.
- Both DACs were detected again after reconnect, and subsequent playback starts succeeded.

This validates the exercised disconnect/drain/reopen path. It does not establish callback timing, every transfer callback count, or a 100-cycle stress test.

### Seek and playback position

Earlier USB Direct validation records report functional seek coverage as PASS, but the original test date, repetition count, and measured position error were not preserved. The 2026-12-07 Next/Previous record is track-navigation evidence, not a measured seek-accuracy test. The 2026-12-24 interactive-control capture does not establish a seek-specific event count or position-accuracy result.

Retain seek as **functional PASS (reported; precision unmeasured)**. Do not claim frame-accurate seek. When a new dated seek test is run, update this record with the latest date, device/route, number of seeks, requested and decoder-returned positions, and measured error.

### Gapless playback

Gapless playback was reported PASS on the built-in speaker and wired audio paths, and was included in the tested USB playback/navigation scenarios. The result is based on functional/listening observations; no waveform loopback or sample-continuity measurement is claimed. Same-signature and changed-signature transitions must be evaluated separately.

### Output-route transitions

The tested route policy is:

- A route change pauses playback; the user must press Play/Resume explicitly.
- Connecting USB Direct while AAudio is active opens the USB route paused at the track start.
- Any detected output-device change, including USB detach and Android-managed route changes, reopens at position 0 and remains paused. The current policy and JVM test explicitly assert positionMs=0 and startPaused=true; elapsed-position preservation is not the current behavior.
- Switching among eligible Android-managed outputs (speaker, wired, Bluetooth) uses the selected route and requires manual resume.

These results are device- and Android-version-specific. Do not infer automatic resume or universal route behavior on every OEM.

## DSD qualification

### DSD-to-PCM fallback

**AAudio — 2026-12-15:** DSD sources decoded to signed PCM24 at 88.2 kHz on the built-in speaker path. Runtime snapshots reported zero callback underruns and zero XRuns during the captured runs.

**USB UAC2 / JA11 — 2026-12-15:** DSD128 completed through PCM24/88.2 kHz fallback. The source reached natural EOF with 94,307 completed transfers and 8,308,440 played frames. Clock readback was verified and feedback locked. Captured summaries had matching expected/actual bytes and zero transfer, packet, padding, and ring-dry errors. DSD64 also reached EOF through PCM fallback. DSD256 playback through this fallback is only a decoder/fallback observation and is outside the device's stated DSD128 capability.

**USB UAC1 / AB17X — 2026-12-16:** DSD128 completed through PCM24/44.1 kHz fallback, with verified UAC1 SET_CUR/GET_CUR and clean EOF.

### DoP and Native DSD

- The JA11 Auto DoP observation (2026-12-17 to 2026-12-18) is limited functional evidence only. The raw 352.8 kHz Clock Source GET_RANGE response and exact source-rate detail were not preserved, so DoP128 is not qualified.
- The production UAC2 Native DSD profile registry is empty and deny-by-default in the current source. A RAW_DATA descriptor alone does not establish packing, bit order, or clock ratio.
- Current Auto mode evaluates descriptor-validated DoP for DSD64/DSD128 when Native DSD is unavailable, then falls back to PCM if DoP is unsupported. The current settings model has no separate “Allow DoP in Auto” preference.
- No physical UAC2 Native DSD PASS or independently qualified DoP128 PASS is recorded.

### DSD fallback qualification still required

The USB DSD-to-PCM planner prefers 88.2 kHz when advertised, then 44.1 kHz, then 48 kHz. The 48 kHz-only fallback path has not been physically tested. To qualify it, use a DAC/alternate whose selected PCM Type I format advertises 48,000 Hz but not 44,100 Hz. Do not use a dual-rate DAC: the planner should prefer 44.1 kHz when both rates are available.

1. Record the device identity, UAC version, selected interface/alternate, endpoint attributes, packet capacity, and complete advertised rate list (or Clock Source GET_RANGE response).
2. Confirm the selected alternate supports stereo PCM24 at 48,000 Hz and does not support 44,100 Hz.
3. Use a known-good DSD128 source and record its original DSD rate and channel count.
4. Start USB Direct in Auto or PCM mode and confirm the DSD decoder produces PCM before the USB resampler.
5. Require the final compatibility plan, USB transport plan, and verified clock to agree on exactly 48,000 Hz.
6. Play to natural EOF. Require successful stream end, matching byte counts, and zero transfer, packet, padding, and ring-dry errors.
7. Record the result as DSD-to-PCM fallback, never Native DSD or DoP.

## Physical test procedures

### Standard ADB capture

Run from a host with Android Platform Tools installed and the device authorized. Capture one scenario at a time. Start the capture before playback and retain the complete startup, playback, EOF/stop, and teardown interval.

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

# Reproduce one test case now; allow playback to reach natural EOF where applicable.
adb logcat -d -v threadtime -s FloweryDiagnostics FloweryUsbNative FloweryPlayer AAudio AndroidRuntime ActivityManager > flowery-capture/diagnostics
adb shell dumpsys audio > flowery-capture/audio-state
adb shell dumpsys media_session > flowery-capture/media-session
adb shell dumpsys activity services com.waizusora.flowery > flowery-capture/flowery-service
adb shell dumpsys power > flowery-capture/power-state
adb shell dumpsys usb > flowery-capture/usb-state 2>&1 || true
```

For a live playback capture, run this in a separate host terminal and stop it only after the test completes:

```bash
adb logcat -v threadtime -s FloweryDiagnostics FloweryUsbNative FloweryPlayer AAudio AndroidRuntime ActivityManager > flowery-capture/live-playback
```

Some Android builds throw an exception while dumping USB descriptors. If dumpsys usb fails, retain the failure as a limitation of the Android diagnostic command; do not classify it as a Flowery playback failure.

### AAudio and speaker procedure

1. Select the built-in speaker and start a known-good PCM track.
2. Exercise play, pause, resume, seek, track change, and gapless transitions.
3. Repeat with PCM rates supported by the test source.
4. Test DSD-to-PCM separately and verify the reported AAudio output format.
5. Capture AAudio backend, callback underrun, XRun, route, and playback-state diagnostics.
6. Record audible observations separately from runtime counters.

### Lyrics procedure

1. Load an LRC file and verify the active line follows playback position.
2. Seek, pause/resume, and change tracks; confirm stale lyrics from the previous track do not remain visible.
3. Load a plain-text lyric and verify display/scrolling without timed highlighting.
4. Repeat with supported sidecar formats where available.
5. Record parser/display results separately from any measured synchronization accuracy.

### USB Direct procedure

1. Connect the DAC, grant USB permission, and record VID:PID and the descriptor snapshot.
2. Record the source codec, source rate, channels, valid bit depth, and requested output mode.
3. Confirm the selected UAC interface, alternate, endpoint, PCM tuple, and advertised rate/clock range.
4. Start playback and verify clock negotiation/readback. For UAC2 asynchronous endpoints, verify feedback acquisition.
5. Exercise pause/resume, seek, track change, volume (when supported), natural EOF, and stop as separate test cases.
6. Capture transfer/packet errors, zero-padded frames, ring-dry events, expected/actual byte counts, stream-end status, and native teardown.
7. Repeat each materially different rate, bit depth, or route as a separate matrix row. Do not infer untested tuples.

### USB disconnect and teardown procedure

1. Start playback and capture the active USB session.
2. Disconnect the DAC during steady playback, while paused, and during a separate seek test.
3. Confirm submitted transfers receive cancellation callbacks before callback-owned buffers and the native session are released.
4. Reconnect the same DAC, grant permission if requested, and confirm it can be re-probed and reopened.
5. Record disconnect errors separately from natural EOF. A disconnect status is expected when the device is physically removed; unsafe close, retained callback ownership, crash, or failure to reopen is not.

### Seek / position accuracy procedure

Use a lossless test file with known duration and deterministic seek points: 0 ms, 1 s, 10 s, midpoint, and the final 2 s. Repeat on USB PCM and each AAudio route.

- Compare requested position with decoder-returned position and frame position.
- Confirm the first audible PCM after seek corresponds to the requested position, not buffered pre-seek samples.
- Repeat while playing and paused.
- Test CUE seeks at segment boundaries and confirm samples from adjacent tracks do not leak.
- Record sample rate, requested milliseconds, decoder-returned milliseconds, frame position, and measured error.
- Do not claim frame accuracy unless the measured error supports it.

## Not physically qualified

- USB DSD-to-PCM fallback to a 48 kHz-only DAC.
- UAC2 Native DSD on a production-qualified physical profile.
- Exact DoP128 playback with a preserved 352.8 kHz Clock Source GET_RANGE response.
- SuperSpeed USB and UAC3 hardware.
- 100-cycle USB hot-plug stress testing.
- Instrumented analog loopback, THD/noise, electrical output fidelity, or USB bus payload comparison.
- Frame-accurate seek and measured synchronized-lyrics timing error.

A new physical test must update the relevant category and matrix above. Do not create a new phase or duplicate test document.
