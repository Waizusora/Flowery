# USB libusb transfer lifecycle validation

This document records host-testable lifecycle policy and the remaining Android/hardware validation.

## Implemented behavior

- Each asynchronous audio/feedback transfer owns its libusb transfer object, backing buffer, and callback signal for the entire submitted lifetime.
- The callback only publishes completion through an atomic signal. The worker validates results and controls resubmission.
- Audio completion validation checks the overall transfer status and every isochronous packet status and exact byte count (`actual_length == length`). This is strict for every transfer-ring depth: equal aggregate byte totals do not make mismatched packet regions valid, and no packet-length mismatch is tolerated. An invalid completion is terminal for the stream, is not resubmitted, and contributes no frames to `played_frames`. Transfer status diagnostics distinguish timeout, cancellation, stall, device disconnect, and overflow. A short or overlength OUT packet is a transfer integrity error and is not counted as played audio. libusb event-loop disconnect errors are also reported explicitly rather than as an opaque numeric code.
- Decoder EOF is handled separately: the final scheduled packet is zero-padded to its declared payload length. Only decoded PCM frames are added to the played-frame counter.
- Pause stops refilling the audio ring. The pause API now waits for an explicit worker acknowledgement that all already-submitted audio transfers have completed, with a 750 ms bound; only then does it report pause success and expose the paused state through status polling. While draining, status continues to report playing. Resume clears the acknowledgement and permits ring refill. This is a bounded-drain pause, not an instantaneous USB bus halt.
- The first stream failure is retained as the primary diagnostic; later cancellation/cleanup failures do not overwrite the root cause. Error publication uses a state compare-exchange so a late diagnostic cannot downgrade the terminal unsafe-teardown state.
- Audio and feedback `libusb_submit_transfer` failures now report the numeric libusb code and symbolic error name together with endpoint, interface, sample rate, channel count, and service interval. This makes `LIBUSB_ERROR_NO_DEVICE` distinguishable from timeout, busy, invalid-parameter, and other submit failures without retrying a possibly detached device or weakening the terminal-session policy.
- Stop, seek replacement, and session close request cancellation and keep pumping libusb events until submitted transfers have delivered callbacks. Cancellation return codes are checked: `LIBUSB_ERROR_NOT_FOUND` is treated as an already-inactive transfer whose callback signal must still be observed; other errors are recorded while the worker continues the bounded callback drain. No cancellation return code clears the submitted state by itself.
- Session close, start, seek, and bus-speed queries are serialized by the stream lifecycle gate. Start resolves the session only after acquiring the gate; close drains/removes the worker and removes the session registry entry before releasing it. The bus-speed query also resolves and inspects the libusb device under this gate, preventing the Java-owned fd from being released during the query. This prevents a new start or metadata query from racing session close.
- Pause serializes its state transition with stop/close under the lifecycle gate, then releases both lifecycle and registry locks before waiting for the drain acknowledgement. It revalidates the same worker identity and running state under the lifecycle gate before reporting success, so a concurrent close cannot produce a false successful pause. Status polling and worker registry operations therefore are not blocked for the full pause timeout.
- If cancellation callbacks cannot be drained within two seconds, outstanding transfer slots and the libusb session/context are intentionally retained. This fail-safe leak prevents callbacks from dereferencing freed transfer buffers or user data. The worker enters a distinct unsafe-teardown state; seek/restart on that session is rejected, and the USB session must be closed and reopened.

## Host CI tests

The `native/src/usb_isochronous.rs` tests cover:
- successful transfer completion across multiple packets;
- symbolic libusb submit-error mapping and preservation of endpoint/interface/stream context in failure diagnostics;
- failed transfer status;
- failed per-packet status;
- short packet detection;
- pause blocks audio-ring refill and resume permits it;
- pause acknowledgement remains false while any audio transfer is outstanding and becomes true only after the ring drains;
- cancellation drain timeout boundary;
- final short decoder chunk is silence-padded without changing frame alignment.

## Resubmission after pause and Android lifecycle gaps

- The libusb callback remains publication-only: it records completion, while the worker consumes the signal, validates every packet, and alone decides whether a transfer may be resubmitted.
- A successful USB pause is a drain acknowledgement, not just a paused flag. The native pause call returns success only after all submitted audio OUT transfers have delivered callbacks. If the drain times out, fails, or is superseded by resume/stop, pause does not report success; the service therefore does not publish a paused state from that failed request.
- On resume, a ring that drained while paused is treated as dry once the worker is active again. The worker enters PCM rebuffering before it refills the ring and waits for the configured recovery watermark (or terminal EOF) before the next OUT submission. This prevents a delayed decoder/lifecycle wake-up from immediately submitting an undersized or stale buffer.
- Regression test `pause_resume_after_long_lifecycle_gap_rebuffers_before_resubmission` models a 30-second lifecycle/scheduler gap without a wall-clock sleep. It verifies callback drain acknowledgement, no submission while paused, recovery gating below the watermark, and FIFO payload submission at the exact watermark.
- `PlaybackService` intentionally treats ordinary application audio-focus loss as non-blocking (Flowery's documented mixing policy); focus callbacks only schedule call-mode checks. A call-mode interruption is handled separately and does not auto-resume on focus gain. Explicit Play is required after the interruption.
- The partial wake lock is held while the service state is `STATE_PLAYING`. For USB Direct pause, that state changes only after `player.pause()` succeeds, and the native pause succeeds only after submitted audio transfers drain. A rejected or timed-out pause leaves playback state and the wake lock unchanged.
- `PlaybackCoordinator.close()` performs engine teardown asynchronously and calls its completion callback only after `stopAndJoin()` confirms the playback worker has exited. `PlaybackService.onDestroy()` now captures the wake-lock reference and releases it from that completion callback, rather than releasing it immediately after scheduling close. This keeps the CPU awake while the worker pumps libusb cancellation callbacks and closes the native session. If teardown cannot be confirmed, the lock is intentionally not released by the callback path; safety takes precedence over a premature release.

## Not yet established

- Host tests do not execute Android-gated libusb event handling or callback scheduling.
- The MP-9C physical capture in `PHYSICAL_DEVICE_TESTING.md` records eight USB Direct playback starts (four AB17X UAC1 and four JA11 UAC2, PCM24/48 kHz). All eight sessions reached `SESSION_CLOSE_NATIVE_DRAINED` after active disconnect or route-transition stop; no `SESSION_CLOSE_UNSAFE` or fatal teardown event was logged. Reconnects were followed by successful device re-enumeration and playback starts. This is physical evidence for the exercised close/drain path on these two DACs.
- The capture does not expose per-transfer callback counts or timing, and no USB bus analyzer was used. Measured pause latency and explicit physical Pause/Resume cycle traces remain unverified.
- The 750 ms pause timeout returns an error rather than claiming that pause completed while audio packets remain queued.
- The unsafe-teardown state is terminal for that session; a new stream cannot be started on a context with outstanding callbacks.
- The two-second timeout path is a safety fallback, not a successful teardown: it deliberately retains native resources if libusb cannot prove that callbacks are drained.
- Exact underrun behavior under real host-controller load and all DAC feedback implementations remains hardware-unverified.

The active-unplug/reconnect path has physical evidence for the tested AB17X and JA11 configurations. Remaining Android acceptance covers repeated play/pause/resume/seek/stop cycles, measured pause latency, forced non-disconnect transfer errors, and instrumentation that correlates submitted transfers with callback-drain completion before any buffer/user-data/session memory is released.

## libusb 1.0.30 upgrade audit

- Android runtime library source is the official upstream libusb release archive, built by `scripts/build_android_libusb_shared.sh`; the default release is pinned to `1.0.30`.
- The Android build produces shared `libusb-1.0.so` libraries for `arm64-v8a` and `x86_64`. The Rust `libusb1-sys 0.7` crate supplies FFI bindings; it does not replace the separately packaged Android shared library.
- Android USB access continues to use the permission-authorized file descriptor owned by `UsbDeviceConnection`. Flowery sets `LIBUSB_OPTION_NO_DEVICE_DISCOVERY` before initialization and wraps the supplied descriptor with `libusb_wrap_sys_device()`. The Java connection must remain open until native transfers are drained and the libusb session is closed.
- No Rust FFI signatures or UAC transport semantics are changed by this version bump. UAC1/UAC2 descriptor interpretation, clock negotiation, alternate-setting selection, isochronous scheduling, feedback handling, and PCM conversion remain Flowery responsibilities.
- Upstream 1.0.30 includes an Android fix for intermittent `get_usbfs_fd()` failures and improved descriptor-parsing memory safety. These release notes do not establish that Flowery's supplied-fd path or every Android vendor kernel is free of access failures; device testing remains required.
- CI verifies the pkg-config version, shared-object SONAME, and ELF machine for both Android ABIs, then compiles the Rust native targets and packages the libraries in the APK.

## Remaining validation after the version bump

Host unit tests and Android emulator tests cannot establish physical USB host-controller behavior. On real Android hardware, validate permission grant/revoke, open and close using the supplied descriptor, repeated reconnects, UAC1/UAC2 enumeration, active-stream unplug, cancellation callback draining, and sustained isochronous playback with feedback-enabled DACs. Record Android model, OS build, DAC identity, ABI, and logs for every result.
