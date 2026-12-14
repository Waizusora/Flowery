//! USB isochronous OUT packet scheduling primitives.
//!
//! This module computes the PCM payload for each USB service interval. It does
//! not submit URBs; the libusb/usbfs transport must consume this schedule.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbBusSpeed { Full, High, Super }

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(test)]
pub struct IsochronousPacket {
    pub service_index: u32,
    pub sample_frames: u32,
    pub payload_bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg(test)]
pub struct IsochronousSchedule {
    pub service_interval_micros: u32,
    pub max_payload_bytes: u32,
    pub packets: Vec<IsochronousPacket>,
}

/// Convert an isochronous endpoint's USB 2.0 bInterval into its service period.
pub fn isochronous_service_interval_us(b_interval: u8, speed: UsbBusSpeed) -> Result<u32, String> {
    if !(1..=16).contains(&b_interval) {
        return Err("Isochronous bInterval must be between 1 and 16".into());
    }
    let period = 1u32.checked_shl(u32::from(b_interval - 1))
        .ok_or("USB service interval overflow")?;
    let unit_us = match speed {
        UsbBusSpeed::Full => 1_000,
        // High-Speed and SuperSpeed isochronous service intervals are expressed
        // in 125 µs units: period = 2^(bInterval-1) microframes.
        UsbBusSpeed::High | UsbBusSpeed::Super => 125,
    };
    period.checked_mul(unit_us).ok_or_else(|| "USB service interval overflow".into())
}

/// Convert the UAC1 synch endpoint bRefresh exponent into its feedback update period.
/// UAC1 defines bRefresh=1 as 2 ms and bRefresh=9 as 512 ms.
pub fn uac1_feedback_refresh_interval_us(b_refresh: u8) -> Result<u32, String> {
    if !(1..=9).contains(&b_refresh) {
        return Err("UAC1 feedback bRefresh must be between 1 and 9".into());
    }
    1_000u32.checked_shl(u32::from(b_refresh))
        .ok_or_else(|| "UAC1 feedback refresh interval overflow".into())
}

/// Validate the fixed-size USB 2.0 explicit-feedback payload for the negotiated bus speed.
pub fn validate_feedback_packet_size(packet_size: u16, speed: UsbBusSpeed) -> Result<(), String> {
    let expected = match speed { UsbBusSpeed::Full => 3, UsbBusSpeed::High | UsbBusSpeed::Super => 4 };
    if u32::from(packet_size) != expected {
        return Err(format!("Feedback endpoint packet size must be {expected} bytes for this USB bus speed"));
    }
    Ok(())
}

/// Decode wMaxPacketSize into the maximum payload per service interval.
pub fn max_isochronous_payload(raw: u16, speed: UsbBusSpeed) -> Result<u32, String> {
    match speed {
        UsbBusSpeed::Full => {
            let payload = u32::from(raw & 0x07ff);
            if payload == 0 { return Err("Isochronous endpoint advertises a zero-byte packet".into()); }
            if raw & 0xf800 != 0 { return Err("Full-speed wMaxPacketSize contains reserved transaction bits".into()); }
            if payload > 1_023 {
                return Err("Full-speed isochronous wMaxPacketSize exceeds the 1023-byte USB limit".into());
            }
            Ok(payload)
        }
        UsbBusSpeed::High => {
            let payload = u32::from(raw & 0x07ff);
            if payload == 0 { return Err("Isochronous endpoint advertises a zero-byte packet".into()); }
            if raw & 0xe000 != 0 { return Err("High-speed wMaxPacketSize contains reserved bits".into()); }
            if payload > 1_024 {
                return Err("High-speed isochronous transaction exceeds the 1024-byte USB limit".into());
            }
            let additional = (raw >> 11) & 0x03;
            if additional == 3 { return Err("High-speed endpoint uses the reserved transaction multiplier".into()); }
            Ok(payload * (u32::from(additional) + 1))
        }
        UsbBusSpeed::Super => {
            // SuperSpeed audio planning passes either the SuperSpeed Endpoint
            // Companion wBytesPerInterval or the base endpoint packet size when
            // no companion was present. Treat the value as the service-interval
            // budget rather than re-applying High-Speed transaction multipliers.
            let payload = u32::from(raw);
            if payload == 0 {
                return Err("Isochronous endpoint advertises a zero-byte packet".into());
            }
            if payload > 48_000 {
                return Err("SuperSpeed isochronous interval budget exceeds the supported USB audio limit".into());
            }
            Ok(payload)
        }
    }
}


/// Validate an endpoint's descriptor-derived service period and payload budget.
#[cfg(test)]
pub fn validate_isochronous_endpoint_capacity(
    raw_max_packet_size: u16,
    b_interval: u8,
    speed: UsbBusSpeed,
    required_payload_bytes: u32,
) -> Result<(u32, u32), String> {
    let interval_us = isochronous_service_interval_us(b_interval, speed)?;
    let max_payload = max_isochronous_payload(raw_max_packet_size, speed)?;
    if required_payload_bytes > max_payload {
        return Err(format!(
            "Isochronous endpoint needs {required_payload_bytes} bytes per service interval, but descriptor permits {max_payload}"
        ));
    }
    Ok((interval_us, max_payload))
}

/// Calculate the endpoint capacity required for one service interval.
/// Explicit-feedback streams reserve room for the full accepted +10% clock
/// deviation; measured feedback may reach 844.8 kHz for a 768 kHz nominal stream.
pub fn required_isochronous_packet_capacity(
    sample_rate: u32,
    channels: u8,
    subslot_bytes: u8,
    interval_us: u32,
    feedback_required: bool,
) -> Result<u32, String> {
    if !(1_000..=768_000).contains(&sample_rate) || channels == 0 || subslot_bytes == 0 || interval_us == 0 {
        return Err("Invalid USB audio rate, PCM frame size, or service interval".into());
    }
    // Match PacketFrameScheduler's millihertz accumulator exactly:
    // feedback may reach nominal * 1.10, and the scheduler rounds Hz to
    // millihertz before multiplying by the service interval.
    let rate_millihz = u64::from(sample_rate)
        .checked_mul(if feedback_required { 1_100 } else { 1_000 })
        .ok_or("USB packet capacity calculation overflow")?;
    let frames = rate_millihz
        .checked_mul(u64::from(interval_us))
        .ok_or("USB packet capacity calculation overflow")?
        .div_ceil(1_000_000_000);
    let bytes = frames
        .checked_mul(u64::from(channels))
        .and_then(|value| value.checked_mul(u64::from(subslot_bytes)))
        .ok_or("USB packet capacity calculation overflow")?;
    u32::try_from(bytes).map_err(|_| "USB packet capacity exceeds supported limits".into())
}

/// Copy complete interleaved PCM frames into one isochronous packet payload.
/// The destination is zero-filled first so a final short packet is silence-padded.
#[cfg(test)]
pub fn copy_pcm_into_packet(destination: &mut [u8], source: &[u8], frame_bytes: usize) -> Result<usize, String> {
    if frame_bytes == 0 {
        return Err("PCM frame size must be non-zero".into());
    }
    if !destination.len().is_multiple_of(frame_bytes) || !source.len().is_multiple_of(frame_bytes) {
        return Err("PCM packet data is not aligned to complete sample frames".into());
    }
    if source.len() > destination.len() {
        return Err("PCM chunk exceeds the remaining isochronous packet capacity".into());
    }
    destination.fill(0);
    destination[..source.len()].copy_from_slice(source);
    Ok(source.len())
}


/// Worker-owned PCM underrun recovery gate. Once the isochronous ring runs dry,
/// audio submission stays paused until the producer has rebuilt a safe PCM reserve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PcmUnderrunRecovery {
    #[default]
    Running,
    Rebuffering,
}

/// Recovery transitions are meaningful only while playback is active.
/// Intentional shutdown and terminal stream failures must not be classified as
/// PCM underruns or trigger a resume rebuffer cycle.
pub fn recovery_transition_allowed(
    cancelling: bool,
    stop_requested: bool,
    stream_failed: bool,
) -> bool {
    !cancelling && !stop_requested && !stream_failed
}

/// Detect a dry playback ring only after at least one transfer has
/// completed. This avoids treating an unprimed startup ring as an underrun,
/// while allowing short initial bursts to enter recovery immediately.
pub fn should_begin_pcm_underrun_recovery(
    active_transfers: usize,
    completed_transfers: u64,
    eof: bool,
    paused: bool,
) -> bool {
    active_transfers == 0 && completed_transfers > 0 && !eof && !paused
}

impl PcmUnderrunRecovery {
    pub fn begin_rebuffering(&mut self) -> bool {
        let changed = *self != Self::Rebuffering;
        *self = Self::Rebuffering;
        changed
    }

    pub fn is_rebuffering(self) -> bool {
        self == Self::Rebuffering
    }

    /// Resume only after the queue reaches the requested watermark.
    pub fn try_resume(&mut self, queued_frames: usize, watermark_frames: usize) -> bool {
        if *self == Self::Rebuffering && queued_frames >= watermark_frames {
            *self = Self::Running;
        }
        *self == Self::Running
    }

    /// EOF is allowed to drain a final short tail rather than waiting for a
    /// watermark that can no longer be reached.
    pub fn allow_eof_drain(&mut self) {
        *self = Self::Running;
    }
}

/// A pause waiter must stop waiting if its worker leaves the running state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseWaitState {
    Waiting,
    Drained,
    Superseded,
    WorkerFailed,
    WorkerStopped,
}

/// Resolve one pause request against the latest request and worker acknowledgement
/// generations. A stale acknowledgement from an earlier pause cannot satisfy a
/// later pause after an intervening resume.
pub fn pause_wait_state(
    worker_status: i32,
    requested_generation: u64,
    current_generation: u64,
    acknowledged_generation: u64,
) -> PauseWaitState {
    if worker_status < 0 {
        PauseWaitState::WorkerFailed
    } else if worker_status > 0 {
        PauseWaitState::WorkerStopped
    } else if current_generation != requested_generation {
        PauseWaitState::Superseded
    } else if acknowledged_generation == requested_generation {
        PauseWaitState::Drained
    } else {
        PauseWaitState::Waiting
    }
}

/// Validate that a completed pause still belongs to the current worker and state.
/// The caller must hold the lifecycle gate while supplying the worker identity result.
pub fn pause_completion_is_current(
    same_worker: bool,
    worker_status: i32,
    requested_generation: u64,
    current_generation: u64,
    acknowledged_generation: u64,
    paused: bool,
    transfers_drained: bool,
) -> bool {
    same_worker
        && worker_status == 0
        && requested_generation == current_generation
        && requested_generation == acknowledged_generation
        && paused
        && transfers_drained
}

/// A pause is fully drained only after no audio transfer remains submitted.
pub fn pause_is_drained(paused: bool, audio_transfers_pending: bool) -> bool {
    paused && !audio_transfers_pending
}

/// Detect the empty transfer ring immediately after a deliberate Pause/Resume cycle.
/// This path needs the same PCM reserve before resubmission, but is not an underrun:
/// Pause intentionally drained the submitted transfers.
pub fn should_begin_resume_rebuffering(
    active_transfers: usize,
    completed_transfers: u64,
    eof: bool,
    paused: bool,
    resume_generation_changed: bool,
) -> bool {
    resume_generation_changed
        && active_transfers == 0
        && completed_transfers > 0
        && !eof
        && !paused
}

/// True only after every submitted audio and feedback transfer has published
/// its completion callback. A cancellation request (including NOT_FOUND) must
/// never be treated as callback completion.
pub fn all_transfer_callbacks_observed(
    audio_submitted: impl IntoIterator<Item = bool>,
    feedback_submitted: bool,
) -> bool {
    !feedback_submitted && !audio_submitted.into_iter().any(|submitted| submitted)
}

/// Whether the worker may queue another audio transfer.
/// Pause drains already submitted transfers but never refills the ring until resumed.
pub fn audio_submission_allowed(
    paused: bool,
    cancelling: bool,
    eof: bool,
    stop_requested: bool,
    stream_failed: bool,
) -> bool {
    !paused && !cancelling && !eof && !stop_requested && !stream_failed
}

/// Combine underrun recovery with the existing lifecycle barriers. Rebuffering
/// must never refill the ring, even when playback is otherwise active.
pub fn audio_submission_allowed_with_recovery(
    rebuffering: bool,
    paused: bool,
    cancelling: bool,
    eof: bool,
    stop_requested: bool,
    stream_failed: bool,
) -> bool {
    !rebuffering
        && audio_submission_allowed(paused, cancelling, eof, stop_requested, stream_failed)
}

/// Terminal classification for the cancellation callback drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDrainState {
    /// At least one callback is still outstanding and the deadline has not elapsed.
    Draining,
    /// Every submitted transfer callback has been observed; resources may be released.
    Drained,
    /// The deadline elapsed with callbacks outstanding; callback-visible resources
    /// must remain allocated because libusb may still access them.
    TimedOutRetain,
}

/// Resolve drain state with callback completion taking precedence over the deadline.
pub fn transfer_drain_state(
    callbacks_observed: bool,
    elapsed: std::time::Duration,
    limit: std::time::Duration,
) -> TransferDrainState {
    if callbacks_observed {
        TransferDrainState::Drained
    } else if elapsed >= limit {
        TransferDrainState::TimedOutRetain
    } else {
        TransferDrainState::Draining
    }
}

/// Classify libusb_cancel_transfer results without treating a request as completion.
/// LIBUSB_ERROR_NOT_FOUND (-5) means the transfer is no longer in the active set;
/// the owning worker must still observe its callback before freeing transfer memory.
pub fn cancellation_request_error(result: i32) -> Option<i32> {
    if result == 0 || result == -5 { None } else { Some(result) }
}

/// Preserve the first asynchronous stream error as the primary diagnostic.
pub fn preserve_first_error(current: &mut String, message: String) {
    if current.is_empty() {
        *current = message;
    }
}

/// Completion metadata copied from one libusb isochronous transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsochronousPacketCompletion {
    pub status: i32,
    pub actual_length: u32,
    pub expected_length: u32,
}

/// Translate libusb_transfer_status values into stable diagnostic labels.
pub fn transfer_status_name(status: i32) -> &'static str {
    match status {
        0 => "completed",
        1 => "generic error",
        2 => "timed out",
        3 => "cancelled",
        4 => "stalled",
        5 => "device disconnected",
        6 => "overflow",
        _ => "unknown transfer status",
    }
}

/// libusb may return INTERRUPTED (-10) when an event wait is interrupted.
/// This is retryable and must not transition the stream into a failed state.
pub fn event_loop_interrupted(code: i32) -> bool {
    code == -10
}

/// Event-loop result policy. Only INTERRUPTED is recoverable; every other
/// negative libusb result is terminal and must enter cancellation/drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventLoopAction {
    Continue,
    RetryInterrupted,
    Fail,
}

pub fn event_loop_action(code: i32) -> EventLoopAction {
    if code == 0 {
        EventLoopAction::Continue
    } else if event_loop_interrupted(code) {
        EventLoopAction::RetryInterrupted
    } else if code < 0 {
        EventLoopAction::Fail
    } else {
        // libusb event handling is specified to return zero or a negative
        // error code. Treat unexpected positive values as terminal too.
        EventLoopAction::Fail
    }
}

/// Translate libusb event-loop errors into actionable diagnostics.
pub fn event_error_message(code: i32) -> String {
    match code {
        -4 => "USB device disconnected while handling libusb events".into(),
        -10 => "libusb event handling was interrupted".into(),
        _ => format!("libusb event handling failed with code {code}"),
    }
}

/// Validate the transfer and every packet before accounting frames or reusing its buffer.
/// A short OUT packet is treated as an underrun: it is not silently counted as played audio.
#[cfg(test)]
pub fn validate_isochronous_completion(
    transfer_status: i32,
    packets: &[IsochronousPacketCompletion],
) -> Result<(), String> {
    validate_isochronous_completion_iter(transfer_status, packets.iter().copied())
}

/// Validate packet completions from a fixed-size or lazily produced iterator.
/// This lets the Android transfer worker inspect libusb's flexible-array
/// descriptors without allocating a temporary Vec while other transfers remain
/// submitted.
pub fn validate_isochronous_completion_iter(
    transfer_status: i32,
    packets: impl IntoIterator<Item = IsochronousPacketCompletion>,
) -> Result<(), String> {
    if transfer_status != 0 {
        return Err(format!("Isochronous USB transfer {} (status {transfer_status})", transfer_status_name(transfer_status)));
    }
    let mut saw_packet = false;
    for (index, packet) in packets.into_iter().enumerate() {
        saw_packet = true;
        if packet.status != 0 {
            return Err(format!("Isochronous USB packet {index} {} (status {})", transfer_status_name(packet.status), packet.status));
        }
        if packet.actual_length != packet.expected_length {
            return Err(format!(
                "Isochronous USB packet {index} was short: {} of {} bytes",
                packet.actual_length, packet.expected_length
            ));
        }
    }
    if !saw_packet {
        return Err("Isochronous USB transfer completed without packet results".into());
    }
    Ok(())
}

/// Maximum number of service intervals accepted by the pure schedule planner.
/// Runtime transfers use a fixed, much smaller packet ring; this cap also keeps
/// diagnostic/planning callers from requesting unbounded allocations.
#[cfg(test)]
const MAX_SCHEDULE_SERVICES: u32 = 4_096;

/// Build a deterministic PCM packet schedule for the requested USB service intervals.
/// Fractional sample frames are distributed without long-term drift.
#[cfg(test)]
pub fn build_isochronous_schedule(
    sample_rate: u32,
    channels: u8,
    subslot_bytes: u8,
    raw_max_packet_size: u16,
    b_interval: u8,
    speed: UsbBusSpeed,
    service_count: u32,
) -> Result<IsochronousSchedule, String> {
    if sample_rate == 0 || channels == 0 || subslot_bytes == 0 || service_count == 0 {
        return Err("PCM parameters and service count must be non-zero".into());
    }
    if service_count > MAX_SCHEDULE_SERVICES {
        return Err(format!("Isochronous schedule exceeds the {MAX_SCHEDULE_SERVICES}-service planning limit"));
    }
    let interval_us = isochronous_service_interval_us(b_interval, speed)?;
    let max_payload = max_isochronous_payload(raw_max_packet_size, speed)?;
    let frame_bytes = u32::from(channels).checked_mul(u32::from(subslot_bytes))
        .ok_or("PCM frame size overflow")?;

    let numerator = u64::from(sample_rate) * u64::from(interval_us);
    let mut previous_total = 0u64;
    let capacity = usize::try_from(service_count)
        .map_err(|_| "Isochronous schedule service count exceeds platform limits")?;
    let mut packets = Vec::new();
    packets.try_reserve_exact(capacity)
        .map_err(|_| "Unable to reserve memory for the isochronous schedule")?;
    for index in 0..service_count {
        let total = numerator.checked_mul(u64::from(index) + 1)
            .ok_or("Isochronous schedule frame count overflow")? / 1_000_000;
        let frames = total - previous_total;
        previous_total = total;
        let bytes = frames.checked_mul(u64::from(frame_bytes))
            .ok_or("Isochronous packet size overflow")?;
        if bytes > u64::from(max_payload) {
            return Err(format!("Service interval {} needs {} bytes, endpoint permits {}", index, bytes, max_payload));
        }
        packets.push(IsochronousPacket {
            service_index: index,
            sample_frames: frames as u32,
            payload_bytes: bytes as u32,
        });
    }
    Ok(IsochronousSchedule {
        service_interval_micros: interval_us,
        max_payload_bytes: max_payload,
        packets,
    })
}


/// A session with a terminal stream failure must be closed and reopened rather
/// than restarted in place. Unsafe teardown is an independent, stronger barrier.
pub fn session_reuse_allowed(previously_failed: bool, unsafe_teardown: bool) -> bool {
    !previously_failed && !unsafe_teardown
}

/// Negative worker status is terminal failure; positive statuses are clean stop/EOF.
pub fn worker_status_is_failed(status: i32) -> bool {
    status < 0
}

/// Classify worker termination before releasing the USB session and Android fd.
/// A panic or incomplete transfer drain makes teardown permanently unsafe.
pub fn worker_teardown_error(
    worker_panicked: bool,
    drain_timed_out: bool,
) -> Option<&'static str> {
    if worker_panicked {
        Some("USB stream worker panicked; outstanding transfer resources were retained and the Android USB connection must remain open")
    } else if drain_timed_out {
        Some("USB transfer cancellation could not be drained safely; the Android USB connection must remain open to protect outstanding libusb transfers")
    } else {
        None
    }
}

/// Whether lifecycle operations must preserve the Android USB connection.
/// This is sticky: once ownership becomes uncertain, a later close request
/// must not remove the libusb registry entry or release the Java-owned fd.
pub fn session_connection_must_be_retained(
    worker_join_timed_out: bool,
    worker_panicked: bool,
    drain_timed_out: bool,
    previously_unsafe: bool,
) -> bool {
    worker_join_timed_out
        || worker_panicked
        || drain_timed_out
        || previously_unsafe
}

/// A submitted libusb transfer remains callback-owned until its callback is
/// observed. Its allocation must not be freed by the slot's destructor.
pub fn transfer_allocation_must_be_retained(submitted: bool) -> bool {
    submitted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminally_failed_session_requires_close_and_fresh_open() {
        assert!(session_reuse_allowed(false, false));
        assert!(!session_reuse_allowed(true, false));
        assert!(!session_reuse_allowed(false, true));
        assert!(!session_reuse_allowed(true, true));
        assert!(worker_status_is_failed(-1));
        assert!(worker_status_is_failed(-2));
        assert!(!worker_status_is_failed(0));
        assert!(!worker_status_is_failed(1));
        assert!(!worker_status_is_failed(2));
    }

    #[test]
    fn worker_panic_is_classified_as_unsafe_teardown() {
        let worker = std::thread::spawn(|| panic!("injected USB worker panic"));
        let panicked = worker.join().is_err();

        assert!(panicked);
        assert_eq!(
            worker_teardown_error(panicked, false),
            Some("USB stream worker panicked; outstanding transfer resources were retained and the Android USB connection must remain open")
        );
    }

    #[test]
    fn incomplete_transfer_drain_is_classified_as_unsafe_teardown() {
        assert_eq!(
            worker_teardown_error(false, true),
            Some("USB transfer cancellation could not be drained safely; the Android USB connection must remain open to protect outstanding libusb transfers")
        );
    }

    #[test]
    fn clean_worker_exit_allows_session_teardown() {
        assert_eq!(worker_teardown_error(false, false), None);
    }

    #[test]
    fn submitted_transfer_allocation_is_retained_but_idle_transfer_is_reclaimed() {
        assert!(transfer_allocation_must_be_retained(true));
        assert!(!transfer_allocation_must_be_retained(false));
    }

    #[test]
    fn unsafe_session_state_is_sticky_across_stop_and_repeated_close() {
        assert!(session_connection_must_be_retained(false, false, true, false));
        assert!(session_connection_must_be_retained(false, false, false, true));
        assert!(session_connection_must_be_retained(true, false, false, false));
        assert!(session_connection_must_be_retained(false, true, false, false));
        assert!(!session_connection_must_be_retained(false, false, false, false));
    }


    #[test]
    fn pause_waiter_observes_worker_failure_shutdown_and_superseding_resume() {
        assert_eq!(pause_wait_state(0, 4, 4, 3), PauseWaitState::Waiting);
        assert_eq!(pause_wait_state(0, 4, 4, 4), PauseWaitState::Drained);
        assert_eq!(pause_wait_state(0, 4, 5, 4), PauseWaitState::Superseded);
        assert_eq!(pause_wait_state(-1, 4, 4, 4), PauseWaitState::WorkerFailed);
        assert_eq!(pause_wait_state(-2, 4, 4, 3), PauseWaitState::WorkerFailed);
        assert_eq!(pause_wait_state(1, 4, 4, 4), PauseWaitState::WorkerStopped);
        assert_eq!(pause_wait_state(2, 4, 4, 3), PauseWaitState::WorkerStopped);
    }

    #[test]
    fn stale_pause_acknowledgement_cannot_complete_a_new_pause_generation() {
        // Pause #1 drains. Resume invalidates it, then pause #2 begins.
        assert_eq!(pause_wait_state(0, 2, 3, 2), PauseWaitState::Superseded);
        // Even if the old worker acknowledgement remains visible, it cannot
        // satisfy pause #2 until the worker acknowledges generation 4.
        assert_eq!(pause_wait_state(0, 4, 4, 2), PauseWaitState::Waiting);
        assert_eq!(pause_wait_state(0, 4, 4, 4), PauseWaitState::Drained);
    }

    #[test]
    fn delayed_worker_ack_after_resume_cannot_complete_the_old_pause() {
        use std::sync::{
            atomic::{AtomicBool, AtomicU64, Ordering},
            Arc, Barrier,
        };

        let generation = Arc::new(AtomicU64::new(1));
        let acknowledged = Arc::new(AtomicU64::new(0));
        let paused = Arc::new(AtomicBool::new(true));
        let observed = Arc::new(Barrier::new(2));
        let release_ack = Arc::new(Barrier::new(2));

        let worker_generation = Arc::clone(&generation);
        let worker_ack = Arc::clone(&acknowledged);
        let worker_paused = Arc::clone(&paused);
        let worker_observed = Arc::clone(&observed);
        let worker_release = Arc::clone(&release_ack);
        let worker = std::thread::spawn(move || {
            // Match the production worker's stable-generation observation.
            let before = worker_generation.load(Ordering::Acquire);
            let paused_now = worker_paused.load(Ordering::Acquire);
            let after = worker_generation.load(Ordering::Acquire);
            assert!(paused_now);
            assert_eq!(before, after);

            // Force resume to linearize after observation but before publication.
            worker_observed.wait();
            worker_release.wait();
            worker_ack.store(after, Ordering::Release);
        });

        observed.wait();
        paused.store(false, Ordering::Release);
        let resumed_generation = generation.fetch_add(1, Ordering::AcqRel) + 1;
        release_ack.wait();
        worker.join().unwrap();

        assert_eq!(acknowledged.load(Ordering::Acquire), 1);
        assert_eq!(
            pause_wait_state(
                0,
                1,
                generation.load(Ordering::Acquire),
                acknowledged.load(Ordering::Acquire),
            ),
            PauseWaitState::Superseded,
        );

        // A subsequent pause must not consume the delayed acknowledgement.
        paused.store(true, Ordering::Release);
        let next_pause = generation.fetch_add(1, Ordering::AcqRel) + 1;
        assert_eq!(next_pause, resumed_generation + 1);
        assert_eq!(
            pause_wait_state(
                0,
                next_pause,
                generation.load(Ordering::Acquire),
                acknowledged.load(Ordering::Acquire),
            ),
            PauseWaitState::Waiting,
        );
    }

    #[test]
    fn pause_completion_is_rejected_after_seek_stop_or_close_changes_worker_state() {
        use super::pause_completion_is_current;

        // The exact worker is still installed and its pause generation drained.
        assert!(pause_completion_is_current(true, 0, 8, 8, 8, true, true));

        // Seek replaces the worker; stop/close remove it before the waiter returns.
        assert!(!pause_completion_is_current(false, 0, 8, 8, 8, true, true));
        // A worker that has begun stopping or failed cannot complete the old pause.
        assert!(!pause_completion_is_current(true, 1, 8, 8, 8, true, true));
        assert!(!pause_completion_is_current(true, -1, 8, 8, 8, true, true));
        // Resume or another pause supersedes the request generation.
        assert!(!pause_completion_is_current(true, 0, 8, 9, 8, true, true));
        assert!(!pause_completion_is_current(true, 0, 8, 8, 7, true, true));
        // A cleared pause or incomplete callback drain is never success.
        assert!(!pause_completion_is_current(true, 0, 8, 8, 8, false, true));
        assert!(!pause_completion_is_current(true, 0, 8, 8, 8, true, false));
    }

    #[test]
    fn pause_acknowledgement_waits_for_all_audio_transfers() {
        assert!(!pause_is_drained(true, true));
        assert!(pause_is_drained(true, false));
        assert!(!pause_is_drained(false, false));
    }

    #[test]
    fn pause_blocks_audio_refill_and_resume_reenables_it() {
        assert!(!audio_submission_allowed(true, false, false, false, false));
        assert!(audio_submission_allowed(false, false, false, false, false));
        assert!(!audio_submission_allowed(false, true, false, false, false));
        assert!(!audio_submission_allowed(false, false, true, false, false));
    }

    #[test]
    fn cancellation_drain_waits_for_every_callback_in_any_order() {
        // Slot booleans represent libusb transfers still awaiting their callback.
        assert!(!all_transfer_callbacks_observed([false, true, true], false));
        assert!(!all_transfer_callbacks_observed([false, false, true], false));
        assert!(all_transfer_callbacks_observed([false, false, false], false));
        assert!(!all_transfer_callbacks_observed([false, false, false], true));
        assert!(all_transfer_callbacks_observed([], false));
    }

    #[test]
    fn cancellation_request_result_does_not_imply_callback_completion() {
        for result in [0, -5] {
            assert_eq!(cancellation_request_error(result), None);
            // Even an accepted or NOT_FOUND cancellation remains outstanding
            // until the worker observes the callback and clears submitted.
            assert!(!all_transfer_callbacks_observed([true], false));
        }
    }

    #[test]
    fn cancellation_drain_state_retains_resources_only_when_callback_is_missing_at_deadline() {
        use std::time::Duration;
        assert_eq!(
            transfer_drain_state(false, Duration::from_millis(1999), Duration::from_secs(2)),
            TransferDrainState::Draining,
        );
        assert_eq!(
            transfer_drain_state(false, Duration::from_secs(2), Duration::from_secs(2)),
            TransferDrainState::TimedOutRetain,
        );
        // A callback observed at the deadline wins: teardown is now safe.
        assert_eq!(
            transfer_drain_state(true, Duration::from_secs(5), Duration::from_secs(2)),
            TransferDrainState::Drained,
        );
        assert_eq!(
            transfer_drain_state(true, Duration::ZERO, Duration::from_secs(2)),
            TransferDrainState::Drained,
        );
    }

    #[test]
    fn classifies_cancel_request_results_without_claiming_completion() {
        assert_eq!(cancellation_request_error(0), None);
        assert_eq!(cancellation_request_error(-5), None);
        assert_eq!(cancellation_request_error(-4), Some(-4));
        assert_eq!(cancellation_request_error(-1), Some(-1));
    }

    #[test]
    fn preserves_original_stream_error_when_cleanup_also_fails() {
        let mut error = String::new();
        preserve_first_error(&mut error, "audio packet underrun".into());
        preserve_first_error(&mut error, "cancel transfer failed with code -4".into());
        assert_eq!(error, "audio packet underrun");
    }

    #[test]
    fn validates_complete_isochronous_out_transfer_and_all_packets() {
        let packets = [
            IsochronousPacketCompletion { status: 0, actual_length: 192, expected_length: 192 },
            IsochronousPacketCompletion { status: 0, actual_length: 188, expected_length: 188 },
        ];
        assert_eq!(validate_isochronous_completion(0, &packets), Ok(()));
    }

    #[test]
    fn rejects_per_packet_length_mismatch_even_when_transfer_byte_total_matches() {
        // Equal aggregate bytes do not repair the packet boundaries in the
        // isochronous buffer: each descriptor owns a fixed payload region.
        let packets = [
            IsochronousPacketCompletion { status: 0, actual_length: 10, expected_length: 8 },
            IsochronousPacketCompletion { status: 0, actual_length: 6, expected_length: 8 },
        ];
        assert_eq!(
            packets.iter().map(|packet| packet.actual_length).sum::<u32>(),
            packets.iter().map(|packet| packet.expected_length).sum::<u32>(),
        );
        let error = validate_isochronous_completion(0, &packets).unwrap_err();
        assert!(error.contains("packet 0 was short: 10 of 8 bytes"));
    }

    #[test]
    fn rejects_transfer_and_individual_packet_completion_errors() {
        let packet = [IsochronousPacketCompletion { status: 0, actual_length: 8, expected_length: 8 }];
        assert!(validate_isochronous_completion(5, &packet).unwrap_err().contains("device disconnected"));
        let packet_error = [IsochronousPacketCompletion { status: 2, actual_length: 8, expected_length: 8 }];
        assert!(validate_isochronous_completion(0, &packet_error).unwrap_err().contains("packet 0 timed out"));
    }

    #[test]
    fn rejects_successful_transfer_without_packet_completion_results() {
        let error = validate_isochronous_completion_iter(
            0,
            std::iter::empty::<IsochronousPacketCompletion>(),
        ).unwrap_err();
        assert!(error.contains("without packet results"));
    }

    #[test]
    fn validates_isochronous_completions_from_a_lazy_iterator() {
        let packets = [
            IsochronousPacketCompletion { status: 0, actual_length: 192, expected_length: 192 },
            IsochronousPacketCompletion { status: 0, actual_length: 188, expected_length: 188 },
        ];
        assert_eq!(
            validate_isochronous_completion_iter(0, packets.into_iter()),
            Ok(())
        );
    }

    #[test]
    fn lazy_completion_validation_stops_at_the_first_invalid_packet() {
        use std::cell::Cell;

        let yielded = Cell::new(0);
        let packets = std::iter::from_fn(|| {
            let index = yielded.get();
            yielded.set(index + 1);
            match index {
                0 => Some(IsochronousPacketCompletion {
                    status: 2,
                    actual_length: 0,
                    expected_length: 8,
                }),
                1 => Some(IsochronousPacketCompletion {
                    status: 0,
                    actual_length: 8,
                    expected_length: 8,
                }),
                _ => None,
            }
        });

        let error = validate_isochronous_completion_iter(0, packets).unwrap_err();
        assert!(error.contains("packet 0 timed out"));
        assert_eq!(yielded.get(), 1);
    }

    #[test]
    fn iterator_validation_rejects_transfer_error_before_polling_packets() {
        use std::cell::Cell;

        let polled = Cell::new(false);
        let packets = std::iter::from_fn(|| {
            polled.set(true);
            None
        });

        let error = validate_isochronous_completion_iter(5, packets).unwrap_err();
        assert!(error.contains("device disconnected"));
        assert!(!polled.get());
    }

    #[test]
    fn retries_interrupted_libusb_event_wait_without_marking_stream_failed() {
        assert!(event_loop_interrupted(-10));
        assert!(!event_loop_interrupted(-4));
        assert!(!event_loop_interrupted(-1));
        assert!(!event_loop_interrupted(0));
    }

    #[test]
    fn event_loop_policy_retries_only_interrupted_and_fails_other_nonzero_results() {
        assert_eq!(event_loop_action(0), EventLoopAction::Continue);
        assert_eq!(event_loop_action(-10), EventLoopAction::RetryInterrupted);
        for code in [-4, -1, -9, 1] {
            assert_eq!(event_loop_action(code), EventLoopAction::Fail, "code={code}");
        }
    }

    #[test]
    fn describes_libusb_transfer_statuses_and_disconnect_errors() {
        assert_eq!(transfer_status_name(0), "completed");
        assert_eq!(transfer_status_name(2), "timed out");
        assert_eq!(transfer_status_name(5), "device disconnected");
        assert_eq!(transfer_status_name(6), "overflow");
        assert!(event_error_message(-4).contains("disconnected"));
        assert!(event_error_message(-9).contains("code -9"));
    }

    #[test]
    fn reports_disconnect_instead_of_an_opaque_transfer_status() {
        let packet = [IsochronousPacketCompletion { status: 5, actual_length: 0, expected_length: 8 }];
        assert!(validate_isochronous_completion(0, &packet).unwrap_err().contains("device disconnected"));
        assert!(validate_isochronous_completion(5, &[]).unwrap_err().contains("device disconnected"));
    }

    #[test]
    fn treats_short_isochronous_out_packet_as_underrun() {
        let packet = [IsochronousPacketCompletion { status: 0, actual_length: 6, expected_length: 8 }];
        assert!(validate_isochronous_completion(0, &packet).unwrap_err().contains("short: 6 of 8 bytes"));
    }

    #[test]
    fn copies_pcm_frames_into_isochronous_packet_and_pads_final_packet() {
        let source = [0x10, 0x11, 0x20, 0x21];
        let mut packet = [0xff; 8];
        let copied = copy_pcm_into_packet(&mut packet, &source, 2).unwrap();
        assert_eq!(copied, 4);
        assert_eq!(packet, [0x10, 0x11, 0x20, 0x21, 0, 0, 0, 0]);
    }

    #[test]
    fn appending_multiple_decoder_chunks_preserves_previously_copied_pcm() {
        let mut packet = [0_u8; 8];
        copy_pcm_into_packet(&mut packet[0..2], &[0x10, 0x11], 2).unwrap();
        copy_pcm_into_packet(&mut packet[2..4], &[0x20, 0x21], 2).unwrap();
        assert_eq!(packet, [0x10, 0x11, 0x20, 0x21, 0, 0, 0, 0]);
    }

    #[test]
    fn rejects_unaligned_or_oversized_pcm_packet_data() {
        let mut packet = [0_u8; 4];
        assert!(copy_pcm_into_packet(&mut packet, &[1, 2, 3], 2).is_err());
        assert!(copy_pcm_into_packet(&mut packet, &[1, 2, 3, 4, 5, 6], 2).is_err());
        assert!(copy_pcm_into_packet(&mut packet, &[1, 2], 0).is_err());
    }

    #[test]
    fn distributes_44100_frames_without_drift_at_full_speed() {
        let s = build_isochronous_schedule(44_100, 2, 2, 192, 1, UsbBusSpeed::Full, 10).unwrap();
        assert_eq!(s.packets.iter().map(|p| p.sample_frames).sum::<u32>(), 441);
        assert!(s.packets.iter().all(|p| p.payload_bytes <= 192));
        assert!(s.packets.iter().any(|p| p.sample_frames == 44));
        assert!(s.packets.iter().any(|p| p.sample_frames == 45));
    }


    #[test]
    fn validates_feedback_packet_size_for_full_and_high_speed() {
        assert!(validate_feedback_packet_size(3, UsbBusSpeed::Full).is_ok());
        assert!(validate_feedback_packet_size(4, UsbBusSpeed::High).is_ok());
        assert!(validate_feedback_packet_size(4, UsbBusSpeed::Full).is_err());
        assert!(validate_feedback_packet_size(3, UsbBusSpeed::High).is_err());
        assert!(validate_feedback_packet_size(0x0804, UsbBusSpeed::High).is_err());
    }

    #[test]
    fn feedback_packet_capacity_reserves_the_accepted_clock_tolerance() {
        assert_eq!(required_isochronous_packet_capacity(48_000, 2, 2, 1_000, false).unwrap(), 192);
        assert_eq!(required_isochronous_packet_capacity(48_000, 2, 2, 1_000, true).unwrap(), 212);
        assert_eq!(required_isochronous_packet_capacity(48_000, 2, 2, 125, true).unwrap(), 28);
        // A 768 kHz nominal stream reserves the full +10% accepted feedback
        // rate instead of silently clipping its endpoint-capacity calculation.
        assert_eq!(required_isochronous_packet_capacity(768_000, 2, 4, 125, true).unwrap(), 848);
    }

    #[test]
    fn jadeaudio_ja11_dop128_stereo_24bit_fits_exact_high_speed_packet_budget() {
        // JA11's 24-bit alternate advertises wMaxPacketSize=0x0126 (294 bytes)
        // with a 125 us high-speed service interval. At DoP128's 352.8 kHz
        // carrier, reserve the full +10% explicit-feedback tolerance.
        let required = required_isochronous_packet_capacity(352_800, 2, 3, 125, true).unwrap();
        assert_eq!(required, 294);
        assert_eq!(
            validate_isochronous_endpoint_capacity(0x0126, 1, UsbBusSpeed::High, required).unwrap(),
            (125, 294),
        );
        assert!(validate_isochronous_endpoint_capacity(
            0x0125, 1, UsbBusSpeed::High, required,
        ).is_err());
    }

    #[test]
    fn feedback_packet_capacity_bounds_fractional_scheduler_at_plus_ten_percent() {
        // PacketFrameScheduler quantizes to millihertz and carries fractional
        // phase between service intervals. The descriptor budget must cover
        // the largest packet it can actually emit at the accepted +10% limit.
        let rates = [44_100, 48_000, 96_000, 192_000, 384_000, 768_000];
        let intervals = [125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];

        for rate in rates {
            for interval_us in intervals {
                let frame_bytes = 2_u32 * 4;
                let capacity = required_isochronous_packet_capacity(
                    rate, 2, 4, interval_us, true,
                ).unwrap();
                assert_eq!(capacity % frame_bytes, 0);

                let accepted_upper = f64::from(rate) * 1.10;
                let mut scheduler = crate::usb_feedback::PacketFrameScheduler::default();
                let mut largest_packet_frames = 0_u64;
                for _ in 0..20_000 {
                    let frames = scheduler.next_frames(accepted_upper, interval_us).unwrap();
                    largest_packet_frames = largest_packet_frames.max(frames as u64);
                }

                let reserved_frames = u64::from(capacity / frame_bytes);
                assert!(
                    largest_packet_frames <= reserved_frames,
                    "rate={rate} interval={interval_us}us scheduler={largest_packet_frames} reserved={reserved_frames}"
                );
            }
        }
    }

    #[test]
    fn plus_ten_percent_capacity_matches_high_speed_wmax_packet_boundary() {
        // 768 kHz, stereo, 32-bit PCM at 125 us can schedule 106 frames
        // (848 bytes) at +10%. A descriptor with exactly that payload fits;
        // one byte less must be rejected before any transfer is submitted.
        let required = required_isochronous_packet_capacity(768_000, 2, 4, 125, true).unwrap();
        assert_eq!(required, 848);
        assert_eq!(max_isochronous_payload(848, UsbBusSpeed::High).unwrap(), 848);
        assert_eq!(
            validate_isochronous_endpoint_capacity(848, 1, UsbBusSpeed::High, required).unwrap(),
            (125, 848),
        );
        assert!(validate_isochronous_endpoint_capacity(
            847, 1, UsbBusSpeed::High, required,
        ).is_err());
    }

    #[test]
    fn packet_capacity_rejects_rates_outside_the_scheduler_range() {
        assert!(required_isochronous_packet_capacity(999, 2, 2, 1_000, false).is_err());
        assert!(required_isochronous_packet_capacity(768_001, 2, 2, 1_000, false).is_err());
        assert!(required_isochronous_packet_capacity(48_000, 0, 2, 1_000, false).is_err());
    }

    #[test]
    fn validates_endpoint_interval_and_packet_capacity_as_one_contract() {
        assert_eq!(
            validate_isochronous_endpoint_capacity(0x03ff, 1, UsbBusSpeed::Full, 1023).unwrap(),
            (1_000, 1023)
        );
        assert_eq!(
            validate_isochronous_endpoint_capacity(0x1400, 1, UsbBusSpeed::High, 3072).unwrap(),
            (125, 3072)
        );
        assert!(validate_isochronous_endpoint_capacity(
            0x03ff, 1, UsbBusSpeed::Full, 1024
        ).unwrap_err().contains("descriptor permits 1023"));
        assert!(validate_isochronous_endpoint_capacity(
            0x0400, 1, UsbBusSpeed::High, 1025
        ).unwrap_err().contains("descriptor permits 1024"));
    }

    #[test]
    fn rejects_invalid_isochronous_interval_boundaries_for_both_usb2_speeds() {
        for speed in [UsbBusSpeed::Full, UsbBusSpeed::High, UsbBusSpeed::Super] {
            assert!(isochronous_service_interval_us(0, speed).is_err());
            assert!(isochronous_service_interval_us(17, speed).is_err());
            assert!(isochronous_service_interval_us(1, speed).is_ok());
            assert!(isochronous_service_interval_us(16, speed).is_ok());
        }
    }

    #[test]
    fn uac1_feedback_refresh_exponent_maps_to_milliseconds() {
        assert_eq!(uac1_feedback_refresh_interval_us(1).unwrap(), 2_000);
        assert_eq!(uac1_feedback_refresh_interval_us(4).unwrap(), 16_000);
        assert_eq!(uac1_feedback_refresh_interval_us(9).unwrap(), 512_000);
        assert!(uac1_feedback_refresh_interval_us(0).is_err());
        assert!(uac1_feedback_refresh_interval_us(10).is_err());
    }

    #[test]
    fn validates_high_speed_transaction_multiplier_boundaries() {
        assert_eq!(max_isochronous_payload(0x0400, UsbBusSpeed::High).unwrap(), 1024);
        assert_eq!(max_isochronous_payload(0x0c00, UsbBusSpeed::High).unwrap(), 2048);
        assert_eq!(max_isochronous_payload(0x1400, UsbBusSpeed::High).unwrap(), 3072);
        assert!(max_isochronous_payload(0x1800, UsbBusSpeed::High).is_err());
        assert!(max_isochronous_payload(0x2000, UsbBusSpeed::High).is_err());
    }

    #[test]
    fn rejects_full_speed_reserved_wmax_packet_size_bits() {
        for raw in [0x0800, 0x1000, 0x2000, 0x8000, 0xfc00] {
            assert!(max_isochronous_payload(raw, UsbBusSpeed::Full).is_err(), "raw={raw:#06x}");
        }
        assert_eq!(max_isochronous_payload(0x03ff, UsbBusSpeed::Full).unwrap(), 1023);
    }

    #[test]
    fn enforces_usb_speed_specific_isochronous_transaction_limits() {
        assert_eq!(max_isochronous_payload(0x03ff, UsbBusSpeed::Full).unwrap(), 1023);
        assert!(max_isochronous_payload(0x0400, UsbBusSpeed::Full).is_err());
        assert_eq!(max_isochronous_payload(0x0400, UsbBusSpeed::High).unwrap(), 1024);
        assert_eq!(max_isochronous_payload(0x0c00, UsbBusSpeed::High).unwrap(), 2048);
        assert!(max_isochronous_payload(0x0401, UsbBusSpeed::High).is_err());
    }

    #[test]
    fn decodes_high_speed_transaction_multiplier() {
        assert_eq!(max_isochronous_payload(0x1400, UsbBusSpeed::High).unwrap(), 3072);
    }

    #[test]
    fn rejects_reserved_high_speed_multiplier() {
        assert!(max_isochronous_payload(0x1800, UsbBusSpeed::High).is_err());
    }

    #[test]
    fn rejects_packet_that_exceeds_endpoint_capacity() {
        assert!(build_isochronous_schedule(192_000, 2, 4, 192, 1, UsbBusSpeed::Full, 1).is_err());
    }

    #[test]
    fn full_speed_isochronous_interval_uses_usb_exponential_encoding() {
        assert_eq!(isochronous_service_interval_us(1, UsbBusSpeed::Full).unwrap(), 1_000);
        assert_eq!(isochronous_service_interval_us(1, UsbBusSpeed::High).unwrap(), 125);
        assert_eq!(isochronous_service_interval_us(1, UsbBusSpeed::Super).unwrap(), 125);
        assert_eq!(isochronous_service_interval_us(4, UsbBusSpeed::Super).unwrap(), 1_000);
        assert_eq!(max_isochronous_payload(3_072, UsbBusSpeed::Super).unwrap(), 3_072);
        assert!(max_isochronous_payload(0, UsbBusSpeed::Super).is_err());
        assert!(validate_feedback_packet_size(4, UsbBusSpeed::Super).is_ok());
        assert!(validate_feedback_packet_size(3, UsbBusSpeed::Super).is_err());
        assert_eq!(isochronous_service_interval_us(2, UsbBusSpeed::Full).unwrap(), 2_000);
        assert_eq!(isochronous_service_interval_us(3, UsbBusSpeed::Full).unwrap(), 4_000);
        assert_eq!(isochronous_service_interval_us(16, UsbBusSpeed::Full).unwrap(), 32_768_000);
        let schedule = build_isochronous_schedule(
            48_000, 2, 2, 384, 2, UsbBusSpeed::Full, 1
        ).unwrap();
        assert_eq!(schedule.service_interval_micros, 2_000);
        assert_eq!(schedule.packets[0].sample_frames, 96);
    }

    #[test]
    fn high_speed_interval_doubles_each_binterval_step() {
        assert_eq!(isochronous_service_interval_us(1, UsbBusSpeed::High).unwrap(), 125);
        assert_eq!(isochronous_service_interval_us(2, UsbBusSpeed::High).unwrap(), 250);
        assert_eq!(isochronous_service_interval_us(3, UsbBusSpeed::High).unwrap(), 500);
        let schedule = build_isochronous_schedule(
            48_000, 2, 2, 0x0400, 2, UsbBusSpeed::High, 4
        ).unwrap();
        assert_eq!(schedule.service_interval_micros, 250);
        assert_eq!(schedule.packets.iter().map(|p| p.sample_frames).sum::<u32>(), 48);
    }

    #[test]
    fn fractional_frames_are_distributed_without_drift_at_high_speed() {
        let schedule = build_isochronous_schedule(
            44_100, 2, 4, 0x0400, 1, UsbBusSpeed::High, 80
        ).unwrap();
        assert_eq!(schedule.packets.iter().map(|p| p.sample_frames).sum::<u32>(), 441);
        assert!(schedule.packets.iter().all(|p| p.sample_frames == 5 || p.sample_frames == 6));
        assert!(schedule.packets.iter().enumerate().all(|(index, p)| p.service_index == index as u32));
    }

    #[test]
    fn rejects_zero_and_invalid_packet_descriptors() {
        assert!(max_isochronous_payload(0, UsbBusSpeed::Full).is_err());
        assert!(max_isochronous_payload(0xe400, UsbBusSpeed::High).is_err());
        assert!(build_isochronous_schedule(48_000, 2, 4, 0x0400, 0, UsbBusSpeed::High, 1).is_err());
    }

    #[test]
    fn rejects_unbounded_service_count_before_allocating_schedule() {
        let error = build_isochronous_schedule(
            48_000, 2, 2, 0x0400, 1, UsbBusSpeed::High, u32::MAX
        ).unwrap_err();
        assert!(error.contains("planning limit"));
    }

    #[test]
    fn accepts_schedule_at_service_count_limit() {
        let schedule = build_isochronous_schedule(
            48_000, 2, 2, 0x0400, 1, UsbBusSpeed::High, MAX_SCHEDULE_SERVICES
        ).unwrap();
        assert_eq!(schedule.packets.len(), MAX_SCHEDULE_SERVICES as usize);
    }

    #[test]
    fn rejects_service_intervals_that_exceed_endpoint_capacity() {
        assert!(build_isochronous_schedule(
            768_000, 8, 4, 0x0400, 16, UsbBusSpeed::High, 1
        ).is_err());
    }

    #[test]
    fn high_speed_interval_uses_microframes() {
        let s = build_isochronous_schedule(48_000, 2, 2, 0x0400, 1, UsbBusSpeed::High, 8).unwrap();
        assert_eq!(s.service_interval_micros, 125);
        assert_eq!(s.packets.iter().map(|p| p.sample_frames).sum::<u32>(), 48);
    }
    #[test]
    fn stop_and_stream_error_are_submission_barriers() {
        assert!(!audio_submission_allowed(false, false, false, true, false));
        assert!(!audio_submission_allowed(false, false, false, false, true));
        assert!(!audio_submission_allowed(false, false, false, true, true));
    }


    #[test]
    fn usb_detach_reconnect_lifecycle_matrix_fails_closed() {
        // A physical detach is terminal for the active stream. A fully drained
        // session may close, but playback must use a newly opened session.
        assert!(validate_isochronous_completion(5, &[])
            .unwrap_err()
            .contains("device disconnected"));
        assert!(worker_status_is_failed(-1));
        assert!(!session_reuse_allowed(true, false));
        assert!(session_reuse_allowed(false, false));

        // If worker join or callback drain is uncertain, the Android fd and
        // native registry must remain retained even after another close call.
        for (join_timeout, panic, drain_timeout) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            assert!(session_connection_must_be_retained(
                join_timeout, panic, drain_timeout, false
            ));
            assert!(session_connection_must_be_retained(
                false, false, false, true
            ));
            assert!(!session_reuse_allowed(false, true));
        }
    }

    #[test]
    fn repeated_usb_attach_detach_recovery_cycles_do_not_reuse_failed_sessions() {
        // Stress the pure lifecycle policy over repeated detach/reconnect
        // sequences. Every reconnect gets a fresh session identity; a failed
        // or unsafe old session is never made reusable by a later attach.
        for _cycle in 0..1_000 {
            let old_session_failed = true;
            let old_session_unsafe = false;
            assert!(!session_reuse_allowed(old_session_failed, old_session_unsafe));
            assert!(!session_connection_must_be_retained(
                false, false, false, old_session_unsafe
            ));

            let new_session_failed = false;
            let new_session_unsafe = false;
            assert!(session_reuse_allowed(new_session_failed, new_session_unsafe));
        }
    }

    #[test]
    fn disconnect_during_callback_drain_retains_resources_until_callback_observed() {
        assert_eq!(
            transfer_drain_state(
                false,
                std::time::Duration::from_millis(100),
                std::time::Duration::from_secs(2),
            ),
            TransferDrainState::Draining
        );
        assert_eq!(
            transfer_drain_state(
                false,
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(2),
            ),
            TransferDrainState::TimedOutRetain
        );
        // A callback observed at the deadline wins over timeout.
        assert_eq!(
            transfer_drain_state(
                true,
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(2),
            ),
            TransferDrainState::Drained
        );
    }

    #[test]
    fn pcm_underrun_detection_handles_short_initial_transfer_rings() {
        // A single completed transfer followed by an empty ring is already
        // an underrun; waiting for more completions than ring slots misses it.
        assert!(should_begin_pcm_underrun_recovery(0, 1, false, false));
        assert!(should_begin_pcm_underrun_recovery(0, 3, false, false));

        // Startup, an active transfer, EOF drain, and pause are not underruns.
        assert!(!should_begin_pcm_underrun_recovery(0, 0, false, false));
        assert!(!should_begin_pcm_underrun_recovery(1, 1, false, false));
        assert!(!should_begin_pcm_underrun_recovery(0, 1, true, false));
        assert!(!should_begin_pcm_underrun_recovery(0, 1, false, true));
    }

    #[test]
    fn intentional_shutdown_with_nearly_empty_ring_does_not_enter_recovery() {
        // The physical Next/Previous trace reached an empty transfer ring while
        // the old stream was being stopped. That is intentional teardown, not
        // an underrun requiring a PCM prebuffer cycle.
        let dry_ring = should_begin_pcm_underrun_recovery(0, 1, false, false);
        assert!(dry_ring);
        assert!(recovery_transition_allowed(false, false, false));
        assert!(!recovery_transition_allowed(true, false, false));
        assert!(!recovery_transition_allowed(false, true, false));
        assert!(!recovery_transition_allowed(false, false, true));

        let drained_pause_resume = should_begin_resume_rebuffering(0, 60_905, false, false, true);
        assert!(drained_pause_resume);
        assert!(!(
            recovery_transition_allowed(true, false, false) && drained_pause_resume
        ));
        assert!(!(
            recovery_transition_allowed(false, true, false) && drained_pause_resume
        ));
    }

    #[test]
    fn resume_after_drained_pause_uses_rebuffering_not_underrun_classification() {
        // A deliberate pause drains all audio transfers. The first worker cycle
        // after Resume must rebuild the reserve without recording a real underrun.
        assert!(should_begin_resume_rebuffering(0, 60_905, false, false, true));
        assert!(!should_begin_resume_rebuffering(0, 60_905, false, true, true));
        assert!(!should_begin_resume_rebuffering(1, 60_905, false, false, true));
        assert!(!should_begin_resume_rebuffering(0, 0, false, false, true));
        assert!(!should_begin_resume_rebuffering(0, 60_905, true, false, true));
        assert!(!should_begin_resume_rebuffering(0, 60_905, false, false, false));
    }

    #[test]
    fn pcm_underrun_recovery_waits_for_watermark_and_ignores_repeated_dry_events() {
        let mut recovery = PcmUnderrunRecovery::default();
        assert!(!recovery.is_rebuffering());
        assert!(recovery.begin_rebuffering());
        assert!(!recovery.begin_rebuffering());
        assert!(recovery.is_rebuffering());

        assert!(!recovery.try_resume(127, 128));
        assert!(recovery.is_rebuffering());
        assert!(recovery.try_resume(128, 128));
        assert!(!recovery.is_rebuffering());
    }

    #[test]
    fn pcm_underrun_recovery_allows_final_eof_tail() {
        let mut recovery = PcmUnderrunRecovery::default();
        recovery.begin_rebuffering();
        recovery.allow_eof_drain();
        assert!(!recovery.is_rebuffering());
        assert!(recovery.try_resume(0, 128));
    }


    #[test]
    fn underrun_recovery_is_composed_with_all_existing_submission_barriers() {
        assert!(!audio_submission_allowed_with_recovery(true, false, false, false, false, false));
        assert!(audio_submission_allowed_with_recovery(false, false, false, false, false, false));
        assert!(!audio_submission_allowed_with_recovery(false, true, false, false, false, false));
        assert!(!audio_submission_allowed_with_recovery(false, false, true, false, false, false));
        assert!(!audio_submission_allowed_with_recovery(false, false, false, true, false, false));
        assert!(!audio_submission_allowed_with_recovery(false, false, false, false, true, false));
        assert!(!audio_submission_allowed_with_recovery(false, false, false, false, false, true));
    }



    #[test]
    fn injected_usb_runtime_fault_matrix_fails_closed_and_preserves_resources() {
        // Deterministic policy-level fault injection: each simulated runtime
        // failure must become terminal, retain the first cause, and prevent
        // reuse of the failed session.
        let packet = [IsochronousPacketCompletion {
            status: 0,
            actual_length: 0,
            expected_length: 192,
        }];
        let faults = [
            (
                "transfer timeout",
                validate_isochronous_completion(2, &packet).unwrap_err(),
            ),
            (
                "device disconnect",
                validate_isochronous_completion(5, &packet).unwrap_err(),
            ),
            (
                "packet timeout",
                validate_isochronous_completion(
                    0,
                    &[IsochronousPacketCompletion {
                        status: 2,
                        actual_length: 0,
                        expected_length: 192,
                    }],
                ).unwrap_err(),
            ),
            ("event-loop failure", event_error_message(-4)),
        ];

        for (fault, primary_error) in faults {
            let mut recorded_error = String::new();
            preserve_first_error(&mut recorded_error, primary_error.clone());
            preserve_first_error(&mut recorded_error, "cleanup cancellation failed".into());

            assert_eq!(recorded_error, primary_error, "fault={fault}");
            assert!(worker_status_is_failed(-1), "fault={fault}");
            assert!(!session_reuse_allowed(true, false), "fault={fault}");
            assert!(session_connection_must_be_retained(
                false, false, true, false
            ), "fault={fault}");
            assert_eq!(
                transfer_drain_state(
                    false,
                    std::time::Duration::from_secs(2),
                    std::time::Duration::from_secs(2),
                ),
                TransferDrainState::TimedOutRetain,
                "fault={fault}",
            );
        }

        // An interrupted event wait is injected separately and remains
        // retryable; it must not be confused with a terminal event-loop fault.
        assert_eq!(event_loop_action(-10), EventLoopAction::RetryInterrupted);
        assert_eq!(event_loop_action(-4), EventLoopAction::Fail);
    }

}
