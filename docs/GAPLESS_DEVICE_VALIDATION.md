# Gapless physical-device validation

## Scope

This procedure validates the runtime same-signature AAudio output handoff described in
[ G A P L E S S _ P L A Y B A C K . m d ](GAPLESS_PLAYBACK.md). It does not qualify USB Direct
for gapless playback: USB Direct retains its independent per-track libusb session.

A tester-reported listening PASS is useful functional evidence, but it is not
proof of sample-continuous output. Keep telemetry, listening observations, and
loopback measurements as separate evidence.

## Test setup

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
   adb logcat -d -v threadtime -s FloweryPlayer FloweryDiagnostics FloweryUsbNative > gapless-handoff.log
   ```

## Same-signature handoff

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

## Acceptance criteria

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

## Changed-signature control case

Repeat with a next track that changes sample rate, channel count, PCM format,
device ID, or sharing mode. The retained-output reuse path must reject the
mismatch and use the explicit output drain/reopen path. Do not count this as a
same-signature gapless PASS.

## Failure handling and report

Treat prebuffer timeout, empty queue, underrun/XRun increase, scheduler start
outside the tail budget, unexpected signature reuse, or audible interruption
as a failed or inconclusive transition. Preserve the complete log; do not
remove isolated failure events from the evidence.

Record the number of attempted transitions, successful same-signature
transitions, timeouts, counter deltas, tail-budget classifications, audible
observations, and any loopback evidence. State clearly whether the result is
telemetry-clean, listening-confirmed, or instrumentally measured.
