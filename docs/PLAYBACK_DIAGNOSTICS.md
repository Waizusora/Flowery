# Playback diagnostics

Flowery writes structured playback lifecycle events to Android logcat under the tag `FloweryDiagnostics`.

The events include service creation/destruction/task removal, queue size and selected index, track start and completion transitions, intentional playback shutdown, playback-start exceptions, output-route reopen attempts and failures, and (on Android 11/API 30+) Android's historical process-exit reason plus a memory snapshot when Flowery is opened again.

Output-route changes are reported as:

- `OUTPUT_ROUTE_REOPEN`: the service detected a changed monitored output-device snapshot and is reopening the active track. The record includes the prior playing/paused state and captured playback position.
- `OUTPUT_ROUTE_REOPEN_FAILURE`: the reopen operation failed. The exception is included in the log record.

Historical process-exit information is only available after the app is launched again and may not be available on older Android versions. Native crashes and operating-system process kills may require additional system logs or tombstone information.

## Capture a reproduction

1. Clear the old log buffer:
   ```sh
   adb logcat -c
   ```
2. Start Flowery and reproduce the unexpected closure or output-route switching issue.
3. Launch Flowery again so it can log Android's historical process-exit information when investigating an unexpected closure.
4. Capture relevant records:
   ```sh
   adb logcat -d -v threadtime -s FloweryDiagnostics AndroidRuntime ActivityManager
   ```
5. Share the output and approximate reproduction time.

The diagnostic intentionally avoids recording full content URIs or filesystem paths.

## USB streaming timing diagnostics

The direct USB isochronous path logs a `TRANSFER_SUMMARY` record under the tag `FloweryUsbNative` every five seconds. Fields relevant to intermittent gaps, stutter, or delayed audio:

- `packetErrors`, `expectedBytes`, `actualBytes`: bus-level transfer integrity. Non-zero `packetErrors` or a byte mismatch indicates the device or host controller rejected or truncated packets.
- `ringDryEvents`: number of times no isochronous transfer was submitted while audio should have been flowing, which is an audible gap. A non-zero value means the worker thread was not scheduled in time to keep the transfer ring filled. Each of the first twenty events (and every hundredth afterwards) is also logged as `USB_RING_DRY`, with the time since the last submission.
- `submitGapMaxUs`, `eventLoopMaxUs`, `callbackToResubmitMaxUs`: worst-case scheduling latencies since the stream started. They should stay well below the buffered duration reported by `USB_TRANSFER_RING`.
- `pcmQueuedMinFrames`, `pcmQueueWaits`, `zeroPaddedFrames`: health of the decoder-to-submitter `rtrb` SPSC PCM queue. `pcmQueuedMinFrames=0` means the worker observed an empty queue; `pcmQueueWaits` counts attempts that could not yet fill a complete transfer. `zeroPaddedFrames` records silence added to the final short packet at natural EOF and is not, by itself, evidence of an underrun. Interpret these fields with `ringDryEvents` and the stream-end status. The producer and consumer use independent queue endpoints; EOF and decoder errors are reported separately from PCM data.
- `activeSlotsMin`, `pendingMin`: minimum number of submitted transfers observed.

If a completed transfer fails validation, the worker logs `TRANSFER_INVALID` followed by `USB_TRANSFER_INVALID_DETAIL slot=<n> ringSize=<n> completedTransfers=<n> audioFrames=<n> packets(length/actual/status)=<list>`. The list gives, for each of the eight packets, the submitted length, the length the host controller reports as transferred, and the packet status.

When the worker has no transfer in flight and the stream has not ended (for example while waiting for decoded audio), it logs up to ten `USB_STREAM_IDLE_WAIT paused=<bool> queuedFrames=<n> producerEof=<bool> producerError=<text> completedTransfers=<n>` records, at most one per second. A worker that never reaches the end of a track shows this record repeatedly with `producerEof=false` or an empty queue.

When the worker exits it logs `USB_STREAM_END eof=<bool> stopRequested=<bool> status=<n> completedTransfers=<n> playedFrames=<n>`. `eof=true` with `stopRequested=false` is a normal end of track; the player then reports `Playback finished` and the service advances to the next track.

Every completed audio transfer is validated at both transfer and per-packet level. Each of the eight isochronous packet descriptors must report `status=0` and `actual_length` exactly equal to its submitted `length`. A single packet-length mismatch aborts the stream and emits `TRANSFER_INVALID` plus `USB_TRANSFER_INVALID_DETAIL`; matching aggregate byte totals do not make mismatched packet boundaries valid. There is no tolerated-length-mismatch path or `lengthMismatchTransfers` counter. At natural EOF, the final PCM payload may be silence-padded to the submitted packet size before transfer; this is distinct from a short or malformed USB completion and is tracked by `zeroPaddedFrames`.

At stream start the worker logs:

- `USB_TRANSFER_RING slots=<n> packetsPerTransfer=<n> bufferedUs=<n>`: the number of transfers kept in flight and the audio duration they cover. At 125 us High-Speed service intervals, constant-packet-rate streams (48 kHz, 96 kHz, 192 kHz) currently target 20 ms (20 transfers of eight packets); this is an intermediate setting introduced after 4 ms proved insufficient under Android background scheduling. Fractional-packet-rate streams (44.1 kHz, 88.2 kHz) now also target 20 ms. This was raised from 8 ms after a physical 44.1 kHz run measured a 17.963 ms maximum submit gap and recorded ring-dry events while the PCM queue was nearly full. The calculated depth is bounded by the PCM queue budget and the configured minimum/maximum ring sizes, so the actual `bufferedUs` log is authoritative for other bus speeds and service intervals. The 20 ms fractional setting is deliberately below the 32 ms depth that previously exposed packet-length mismatches on one DAC and a next-track progression regression at 96 kHz. This is a mitigation under hardware revalidation, not proof that every DAC/Android scheduler combination is gap-free.

A `USB_RING_DRY` event means every submitted audio transfer has completed before the worker queued a replacement; increasing the PCM queue occupancy cannot undo the already-created host-controller gap. A high `queuedFrames` value at the event, combined with zero transfer/packet errors and a stable feedback clock, points toward delayed callback dispatch or worker resubmission rather than PCM starvation at that instant. Check `callbackToResubmitMaxUs`, `eventLoopMaxUs`, and `submitGapMaxUs` against `bufferedUs`. `pcmQueuedMinFrames` and `zeroPaddedFrames` cover the entire stream and must still be inspected to rule out decoder starvation at other times. Recovery pauses new submissions until the PCM queue reaches the configured prebuffer watermark; it preserves queued PCM and does not repair the initial audible gap.
- `USB_THREAD_PRIORITY thread=<name> requestedNice=<n> result=<n> errno=<n>`: outcome of the best-effort request to raise the scheduling priority of the USB submit and PCM decode threads. `result=0` means the request was accepted; any other value means Android refused it and the thread keeps its default priority.

Capture command:

```sh
adb logcat -c
# reproduce the stutter and note the wall-clock time
adb logcat -d -v threadtime -s FloweryUsbNative FloweryDiagnostics
```

## Android lifecycle and wake-lock diagnostics

The playback service logs `SERVICE_CREATE`, `SERVICE_TASK_REMOVED`, and
`SERVICE_DESTROY` under `FloweryDiagnostics`. It also logs
`PLAYBACK_WAKE_LOCK acquired` when playback enters the playing state,
`PLAYBACK_WAKE_LOCK released state=<state>` on pause/stop, and
`PLAYBACK_WAKE_LOCK released after engine teardown` when service destruction
has completed native engine teardown.

The partial wake lock is tagged `com.waizusora.flowery:Playback`. Capture the
PowerManager view as well as logcat; a log message alone does not prove that the
system no longer considers the lock held:

```sh
adb shell dumpsys power > power-state.txt
adb shell dumpsys activity services com.waizusora.flowery > playback-service.txt
adb shell dumpsys media_session > media-session.txt
adb logcat -d -v threadtime -s FloweryDiagnostics FloweryUsbNative AndroidRuntime ActivityManager
```

Expected behavior: the tagged lock is held during `STATE_PLAYING`, released
after pause/stop, and released only after engine teardown on service destruction.
A service-destroy log without the subsequent teardown-release log is not a pass.
A process kill may prevent the app from logging cleanup; inspect the system power
state after the process is gone and distinguish OS process death from normal
service destruction.

For a physical lifecycle run, capture a baseline, press HOME, leave playback
running with the screen off for at least five minutes, return to Flowery, pause
and resume, then remove the task from Recents (do not use Force Stop). Repeat
with USB DAC detach/reconnect. Record the device/Android build, audible result,
service state, MediaSession state, and PowerManager snapshot at each transition.
The app's background diagnostics script now saves PowerManager snapshots before,
during, and after its observation window.

## AAudio performance mode

AAudio requests `AAUDIO_PERFORMANCE_MODE_NONE` (Balanced) for every Android-managed output stream. Flowery does not expose Low Latency, Power Saving, or Adaptive performance profiles. The stream's actual performance mode is available in the native output diagnostics (`AAudioStream_getPerformanceMode`); Android may negotiate a mode different from the request. Sharing mode (Exclusive or Shared) is a separate property and must not be interpreted as a performance profile.


## USB Direct confidence and clock diagnostics

When USB Direct is active, Info Audio and `usbPlaybackStatusJson()` expose a structured confidence summary in addition to the existing feedback telemetry:

- `uacVersion`: `UAC1` or `UAC2` for the negotiated path.
- `clockConfidence`: outcome of clock negotiation (`verified` when UAC1 endpoint GET_CUR matches the requested rate or a host-programmable UAC2 source is confirmed with GET_CUR, `read_only_matched` when a read-only UAC2 source already matches, `set_without_readback` when UAC1 SET_CUR succeeds but GET_CUR is unavailable, `descriptor_fixed` when the alternate advertises a fixed rate).
- `requiredClockRateHz` / `negotiatedClockRateHz`: the rate demanded by the selected alternate versus the rate observed or programmed on the device.
- `rateConfirmation`: whether the planned rate was confirmed after negotiation.
- `feedbackConfidence`: state of the explicit-feedback endpoint (`locked`, `acquiring`, `stale`, `not_configured`).
- `transportConfidence`: coarse aggregate of clock and feedback confidence for diagnostics only.

These fields describe Flowery-side negotiation and feedback observation. They do not certify DAC analog output or host-controller timing.

### Unsupported implicit feedback

Asynchronous OUT alternates without a protocol-valid explicit feedback
association are rejected during descriptor planning. The transport does not
open a stream or report nominal-rate feedback confidence for such an alternate.
A separate implicit-feedback IN data endpoint association is not implemented.


### USB compatibility rejection diagnostics

When `USB_COMPATIBILITY_REJECTED` is logged, Flowery also emits:

- `USB_AUDIO_INTERFACE` / `USB_AC_DESCRIPTOR` / `USB_AS_DESCRIPTOR` / `USB_AUDIO_ENDPOINT` — raw descriptor slices for Audio class interfaces
- `USB_DESCRIPTOR_SUMMARY` — counts of those slices and total configuration size
- `USB_CONFIG_DESCRIPTOR_HEX` — full configuration blob (up to 2048 bytes) for offline reconstruction
- `parsedFormatCount` and each `USB_PARSE_WARNING` / `USB_PARSE_FORMAT` entry from the native parser

A `parsedFormatCount` of zero means every AudioStreaming candidate was rejected during descriptor parse (for example invalid feedback association or endpoint layout), not merely that the source PCM tuple was unmatched.

### USB stream terminal errors

- `USB_STREAM_ERROR <message>` is logged when the isochronous worker records a terminal failure.
- `USB_STREAM_END` includes the same `error=` field (or `none` on clean EOF/stop).
- `USB_FEEDBACK_ACQUIRE_RETRY` records non-terminal feedback transfer failures while
  the host is still priming OUT at the nominal rate before the feedback clock locks.
  It is also logged once per stream when an out-of-range (stale) feedback value is
  ignored during the 2-second acquisition grace period after stream start.

### USB feedback cadence logging

`USB_FEEDBACK_CADENCE` is emitted at most about once every five seconds while
feedback samples are accepted. An interval is counted as delayed only when it
exceeds four times the descriptor polling period, which matches typical Android
high-speed host scheduling without flooding diagnostics.

### Output route preference

Settings → Audio exposes Auto, USB DAC, AUX, Speaker, and Bluetooth. Auto selects the
newest external output; explicit choices force that target. When the preferred or
detected route changes during playback, the engine pauses with
`Paused · output route changed` so the next resume/play can open the new route.
