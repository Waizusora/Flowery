# Physical Device Testing

This document record physical test results

#### AAudio

## Speaker

**PASS - 2026-12-28**

- Playback, pause/resume, ReplayGain, Gapless, and track changes, Natural EOF.
- Playback 16. 24. 32 Bit 44.1, 48, 88.2, 96, 176.4 and 192 kHz.
- Reported callbackUnderruns=0, and xrunCount=0.
- DSD-to-PCM. DSD64. DSD128. DSD256 to PCM 88.2 kHz then resampled by android system.

## Wired

**PASS - 2026-12-28**

- Playback, pause/resume, ReplayGain, Gapless, and track changes, Natural EOF.
- Playback 16. 24. 32 Bit 44.1, 48, 88.2, 96, 176.4 and 192 kHz.
- Reported callbackUnderruns=0, and xrunCount=0.
- DSD-to-PCM. DSD64. DSD128. DSD256 to PCM 88.2 kHz then resampled by android system.

## Bluetooth

**PASS - 2026-12-28**

- Playback, pause/resume, ReplayGain, Gapless, and track changes, Natural EOF.
- Playback 16. 24. 32 Bit 44.1, 48, 88.2, 96, 176.4 and 192 kHz.
- Reported callbackUnderruns=0, and xrunCount=0.
- DSD-to-PCM. DSD64. DSD128. DSD256 to PCM 88.2 kHz then resampled by android system.

#### Output route behavior

**PASS - 2026-12-28**

- Output transitions were exercised across Speaker, Wired, Bluetooth, and USB Direct. Route changes pause playback and require an explicit user Resume.
- The duration is reset to the beginning, For each change in output

#### Lyrics

## Synchronized lyrics

**PASS - 2026-12-28**

- LRC parsing and timed-line handling.
- Track changes, seeking, pause/resume, and active-line updates.

## Plain lyrics

**PASS - 2026-12-28**

- Plain-text lyric parsing and display.
- Manual scrolling, and track changes.

## Other Format Lyrics

**Untested**

- SRT, WebVTT, ASS/SSA, TTML, and SAMI/SMI lyrics.
- Track changes, seeking, pause/resume, and active-line updates.
- 
## Lyric Indexing

**PASS - 2026-12-28**

- Embedded and files lyric indexing.
- Supported formats include LRC, TXT, SRT, WebVTT, ASS/SSA, TTML, and SAMI/SMI.

#### USB Direct
## UAC1 AB17X

VID:PID 0x001f:0x0b23, USB Full-Speed, UAC1. The captured descriptor is 295 bytes: an 18-byte device descriptor and a 277-byte configuration descriptor.

Alternate. PCM format. Advertised rates. Endpoint. Synchronization. Maximum packet
1 Stereo PCM24, 3-byte subslot. 44.1. 48 kHz. OUT 0x02. Synchronous. 576 bytes
2 Stereo PCM16, 2-byte subslot. 44.1. 48 kHz. OUT 0x02. Synchronous. 384 bytes

Both alternates advertise UAC1 sampling-frequency control and have no explicit feedback endpoint. That is valid for these synchronous OUT endpoints UAC1

**PASS - 2026-12-28**

- Playback at 16. 24. 32 Bit. 44.1, 48, 88.2, 96, 176.4 & 192 kHz, reported zero transfer errors, packet errors, zero-padded frames, and ring-dry events.
- 88.2, 96, 176.4, 192 is resampled to a sample rate supported by the DAC.
- 32-bit converted to 24-bit as supported by DAC.
- Seek. pause. resume. natural EOF. Next. Previous.
- USB Hardware Volume
- DSD-to-PCM. DSD64. DSD128. DSD256 to PCM 88.2 kHz then auto to a sample rate supported by the DAC.

## UAC1 AB13X

For 44.1 kHz, SET_CUR completed with all three bytes transferred, but GET_CUR consistently returned 48 kHz. Flowery rejected playback because the active clock did not match the requested source rate.

## UAC2 JadeAudio JA11

VID:PID 0x2972:0x0102, USB High-Speed. The captured configuration descriptor is 506 bytes. AudioStreaming playback is interface 2:

Alternate. PCM format. Endpoint
1 Stereo PCM16, 2-byte subslot. OUT 0x04
2 Stereo PCM24, 3-byte subslot. OUT 0x04
3 Stereo PCM32, 4-byte subslot. OUT 0x04

The asynchronous data OUT endpoint is 0x04; the explicit feedback IN endpoint is 0x85. The clock source is entity 6 on AudioControl interface 0. The device uses a separate UAC2 clock-control path. a descriptor alone is not proof of an active rate until runtime clock negotiation/readback succeeds.

**PASS - 2026-12-28**

- Playback at 16. 24. 32 Bit. 44.1, 48, 88.2, 96, 176.4 & 192 kHz, reported zero transfer errors, packet errors, zero-padded frames, and ring-dry events.
- Seek. pause. resume. natural EOF. Next. Previous.
- USB Hardware Volume
- DOP DSD64 & DSD128
- DSD-to-PCM. DSD256 to PCM 88.2 kHz.

## USB Direct controls and volume

**PASS - 2026-12-24**

DAC PCM. Control result.
AB17X UAC1. Volume readback succeeded on both writable channels.
JadeAudio JA11 UAC2 Volume readback succeeded on both writable channels.


## USB DAC lifecycle and playback controls

## Pause/resume and track navigation

**PASS - 2026-12-28**

- UAC2 test record reports five consecutive pause/resume cycles and eight NEXT plus eight PREVIOUS action.
- UAC1 test record reports five consecutive pause/resume cycles and eight NEXT plus eight PREVIOUS action.

## Disconnect, teardown, and reconnect

**PASS - 2026-12-28**

- test active-disconnect AB17X UAC1 & JadeAudio JA11.
- SESSION_CLOSE_NATIVE_DRAINED before the retained Android USB connection was closed.
- No error or crash.
- Both DACs were detected again after reconnect, and subsequent playback starts succeeded.

## Seek and playback position

**PASS - 2026-12-28**
- repeated seek

#### Gapless playback

**PASS - 2026-12-28**

- Gapless playback work on Aaudio & USB Direct

#### DSD

## DSD-to-PCM Fallback/Only

**PASS - 2026-12-28**

- Aaudio
- DSD64. DSD128. DSD256 completed through PCM24 at 88.2 kHz Natural EOF.
- Reported callbackUnderruns=0, and xrunCount=0.

**PASS - 2026-12-28**

- UAC2 JadeAudio JA11
- DSD64. DSD128. DSD256 completed through PCM24/88.2 kHz natural EOF.
- Clock readback was verified and feedback locked.
- Expected/actual bytes and zero transfer, packet, padding, and ring-dry errors.

**PASS - 2026-12-28**

- UAC1 AB17X
- DSD64. DSD128. DSD256 completed through PCM24/88.2 then resampled 44.1 kHz natural EOF.
- Expected/actual bytes and zero transfer, packet, padding, and ring-dry errors.
- 
## DoP and Native DSD

**PASS - 2026-12-28**

- UAC2 JadeAudio JA11
- Dop DSD64 & DSD128 natural EOF


## DSD fallback qualification

The USB DSD-to-PCM planner prefers 88.2 kHz when advertised, then 44.1 kHz, then 48 kHz. The 48 kHz-only fallback path has not been physically tested. To qualify it, use a DAC/alternate whose selected PCM Type I format advertises 48,000 Hz but not 44,100 Hz. Do not use a dual-rate DAC: the planner should prefer 44.1 kHz when both rates are available.

1. Record the device identity, UAC version, selected interface/alternate, endpoint attributes, packet capacity, and complete advertised rate list (or Clock Source GET_RANGE response).
2. Confirm the selected alternate supports.
3. Use a DSD source and record its original DSD rate and channel count.
4. Start USB Direct in Auto or PCM mode and confirm the DSD decoder produces PCM before the USB resampler.
5. Require the final compatibility plan, USB transport plan, and verified clock.
6. Play to natural EOF. Require successful stream end, matching byte counts, and zero transfer, packet, padding, and ring-dry errors.
7. Record the result as DSD-to-PCM fallback, never Native DSD or DoP.

## Physical test procedures

## Standard ADB capture

Capture ADB Logcat

```bash
adb logcat -v threadtime -s FloweryDiagnostics FloweryUsbNative FloweryPlayer AAudio AndroidRuntime ActivityManager > flowery-capture.log
```


## AAudio Speaker. Wired. Bluetooth procedure

1. Select the output and start a PCM track.
2. Play, pause, resume, seek, track change, and gapless transitions.
3. Repeat with different PCM rates source.
4. Test DSD-to-PCM and verify the reported AAudio output format.
5. Capture AAudio backend, callback underrun, XRun, route, and playback-state diagnostics.
6. Record audible observations separately from runtime counters.

## Lyrics procedure

1. Load an LRC file and verify the active line follows playback position.
2. Seek, pause/resume, and change tracks. confirm stale lyrics from the previous track do not remain visible.
3. Load a plain-text lyric and verify display/scrolling without timed highlighting.
4. Repeat with supported different Lyrics formats.
5. Record parser/display results.

## USB Direct procedure

1. Connect the DAC, grant USB permission, and record VID:PID and the descriptor snapshot.
2. Record the source codec, source rate, channels, valid bit depth, and requested output mode.
3. Confirm the selected UAC interface, alternate, endpoint, PCM tuple, and advertised rate/clock range.
4. Start playback and verify clock negotiation/readback. For UAC2 asynchronous endpoints, verify feedback acquisition.
5. Pause/resume, seek, track change, volume , natural EOF, and stop.
6. Capture transfer/packet errors, zero-padded frames, ring-dry events, expected/actual byte counts, stream-end status, and native teardown.
7. Repeat with different rate, bit depth, or route as a separate matrix row.

## USB disconnect and teardown procedure

1. Start playback and capture the active USB session.
2. Disconnect the DAC.
3. Confirm submitted transfers receive cancellation callbacks before callback-owned buffers and the native session are released.
4. Reconnect the same DAC, grant permission, and confirm it can be re-probed and reopened.
5. Record disconnect errors separately from natural EOF.
## Seek / position accuracy procedure

Use a lossless test file Repeat on USB PCM and each AAudio route.

- Compare requested position with decoder-returned position and frame position.
- Confirm the first audible PCM after seek corresponds to the requested position, not buffered pre-seek samples.
- Repeat while playing and paused.
- Test CUE seeks at segment boundaries and confirm samples from adjacent tracks do not leak.
- Record sample rate, requested milliseconds, decoder-returned milliseconds, frame position, and measured error.

## Not physically qualified

- USB DSD-to-PCM fallback to a 48 kHz-only DAC.
- UAC2 Native DSD on a production-qualified physical profile.
- SuperSpeed USB and UAC3 hardware.

A new physical test must update the relevant category. Do not create a new phase or duplicate test document.
