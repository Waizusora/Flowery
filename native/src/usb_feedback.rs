//! USB Audio Class explicit feedback decoding and rate tracking.
//!
//! Full-speed feedback reports 10.14 samples per 1 ms frame. High-speed
//! feedback reports 16.16 samples per 125 us microframe.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackBusSpeed { Full, High }

/// Maximum measured clock rate accepted for a 768 kHz nominal stream at +10%.
pub const MAX_FEEDBACK_RATE_HZ: f64 = 844_800.0;

pub fn decode_feedback_rate_hz(packet: &[u8], speed: FeedbackBusSpeed) -> Result<f64, String> {
    match speed {
        FeedbackBusSpeed::Full => {
            if packet.len() != 3 { return Err("Full-speed feedback packet must contain 3 bytes".into()); }
            let fixed = u32::from(packet[0]) | (u32::from(packet[1]) << 8) | (u32::from(packet[2]) << 16);
            if fixed == 0 { return Err("Feedback rate must be non-zero".into()); }
            Ok((f64::from(fixed) * 1_000.0) / 16_384.0)
        }
        FeedbackBusSpeed::High => {
            if packet.len() != 4 { return Err("High-speed feedback packet must contain 4 bytes".into()); }
            let fixed = u32::from_le_bytes([packet[0], packet[1], packet[2], packet[3]]);
            if fixed == 0 { return Err("Feedback rate must be non-zero".into()); }
            Ok((f64::from(fixed) * 8_000.0) / 65_536.0)
        }
    }
}


/// Fractional frame scheduler driven by the nominal or measured DAC clock.
/// The phase accumulator preserves fractional samples across service intervals.
#[derive(Debug, Clone, Copy, Default)]
pub struct PacketFrameScheduler {
    phase: u64,
}

impl PacketFrameScheduler {
    /// Discard fractional phase after the audio ring has been fully drained.
    pub fn reset(&mut self) {
        self.phase = 0;
    }

    pub fn next_frames(&mut self, rate_hz: f64, interval_us: u32) -> Result<usize, String> {
        // The nominal +10% boundary can be represented one ULP above the
        // exact global maximum (for example 768_000 * 1.10). Accept only that
        // representation error, then clamp before millihertz quantization.
        let max_rounding_error = MAX_FEEDBACK_RATE_HZ * f64::EPSILON;
        if !rate_hz.is_finite()
            || rate_hz < 1_000.0
            || rate_hz > MAX_FEEDBACK_RATE_HZ + max_rounding_error
        {
            return Err("Packet scheduler rate is outside the supported USB audio range".into());
        }
        if interval_us == 0 {
            return Err("USB service interval must be non-zero".into());
        }
        let rate_millihz = (rate_hz.min(MAX_FEEDBACK_RATE_HZ) * 1_000.0).round() as u64;
        let numerator = rate_millihz
            .checked_mul(u64::from(interval_us))
            .ok_or("USB service interval frame calculation overflow")?;
        self.phase = self.phase.checked_add(numerator)
            .ok_or("USB frame phase overflow")?;
        let frames = self.phase / 1_000_000_000;
        self.phase %= 1_000_000_000;
        usize::try_from(frames).map_err(|_| "USB packet frame count exceeds platform limits".into())
    }
}

/// Conservative frame bound for a nominal stream over an arbitrary USB service duration.
///
/// Uses the same +10% feedback limit enforced by validate_feedback_rate_hz, with
/// integer arithmetic. One additional frame covers fractional scheduler phase and
/// millihertz quantization, so this is suitable for prebuffer and queue budgeting.
pub fn conservative_packet_frame_bound(nominal_rate_hz: u32, interval_us: u64) -> Result<u64, String> {
    if !(1_000..=768_000).contains(&nominal_rate_hz) || interval_us == 0 {
        return Err("Invalid nominal USB audio rate or service interval for frame bound".into());
    }
    let numerator = u64::from(nominal_rate_hz)
        .checked_mul(11)
        .and_then(|rate_tenths| rate_tenths.checked_mul(interval_us))
        .ok_or("USB conservative frame bound overflow")?;
    numerator.div_ceil(10_000_000)
        .checked_add(1)
        .ok_or_else(|| "USB conservative frame bound overflow".into())
}

/// Worker-owned lifecycle for recovering an expired explicit-feedback clock.
/// No audio may be submitted while the old ring drains or while a new sample
/// is being acquired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedbackReacquisitionState {
    Running,
    Quiescing,
    AwaitingFreshFeedback,
    Repriming,
    Failed,
}

impl Default for FeedbackReacquisitionState {
    fn default() -> Self { Self::Running }
}

impl FeedbackReacquisitionState {
    pub fn begin_if_stale(&mut self, stale: bool) -> bool {
        if stale && *self == Self::Running {
            *self = Self::Quiescing;
            true
        } else {
            false
        }
    }

    /// Make the feedback lifecycle terminal after any stream failure.
    /// Failed is absorbing: drain and late feedback cannot revive the stream.
    pub fn fail(&mut self) {
        *self = Self::Failed;
    }

    pub fn audio_ring_drained(&mut self) {
        if *self == Self::Quiescing {
            *self = Self::AwaitingFreshFeedback;
        }
    }

    pub fn fresh_sample_accepted(&mut self) {
        if *self == Self::AwaitingFreshFeedback {
            *self = Self::Repriming;
        }
    }

    pub fn audio_submission_allowed(self) -> bool {
        matches!(self, Self::Running | Self::Repriming)
    }

    pub fn audio_submission_started(&mut self) {
        if *self == Self::Repriming {
            *self = Self::Running;
        }
    }

    pub fn ignores_feedback_for_estimation(self) -> bool {
        self == Self::Quiescing || self == Self::Failed
    }
}

/// Audio submission readiness for endpoints that optionally consume feedback.
///
/// When feedback is not required, the negotiated nominal rate is always ready.
/// When feedback is required, a finite measured rate is preferred once present;
/// the absence of a measurement still allows submission so the host can prime
/// isochronous OUT at the nominal rate while explicit feedback is acquired.
pub fn audio_clock_is_ready(feedback_required: bool, measured_rate_hz: Option<f64>) -> bool {
    if !feedback_required {
        return true;
    }
    match measured_rate_hz {
        None => true,
        Some(rate) => rate.is_finite() && rate > 0.0,
    }
}

/// Asynchronous OUT may start at the negotiated nominal sample rate before the
/// explicit feedback clock locks. Packet sizing uses `measured_rate_hz` when
/// present and falls back to the nominal stream rate otherwise. A locked clock
/// is preferred for tracking quality but is not a submission prerequisite.
/// Non-feedback endpoints remain unrestricted. Invalid measured rates still
/// block submission so a corrupted estimate cannot size packets.
pub fn audio_clock_is_ready_with_lock(
    feedback_required: bool,
    measured_rate_hz: Option<f64>,
    clock_locked: bool,
) -> bool {
    let _ = clock_locked;
    audio_clock_is_ready(feedback_required, measured_rate_hz)
}

/// Validate a measured clock rate against a nominal stream rate before it can
/// influence packet sizing. The tolerance accommodates normal clock drift while
/// rejecting malformed or unrelated feedback values.
pub fn validate_feedback_rate_hz(nominal_hz: u32, measured_hz: f64) -> Result<(), String> {
    if nominal_hz == 0 {
        return Err("Nominal USB audio sample rate must be non-zero".into());
    }
    if !measured_hz.is_finite() {
        return Err("USB feedback rate is not finite".into());
    }
    // Feedback is a clock measurement, not a new stream rate. A value
    // outside ±10% is almost certainly a unit/endpoint/speed decoding error.
    // Keep this guard deliberately conservative before it reaches packet sizing.
    const MIN_CLOCK_RATIO: f64 = 9.0 / 10.0;
    const MAX_CLOCK_RATIO: f64 = 11.0 / 10.0;
    let lower = f64::from(nominal_hz) * MIN_CLOCK_RATIO;
    let upper = f64::from(nominal_hz) * MAX_CLOCK_RATIO;
    if measured_hz < lower || measured_hz > upper {
        return Err(format!(
            "USB feedback rate {measured_hz:.2} Hz is outside the allowed range for nominal {nominal_hz} Hz"
        ));
    }
    Ok(())
}

/// Time after stream start during which an out-of-range feedback sample is
/// treated as stale rather than fatal.
///
/// An asynchronous DAC may keep reporting the value it measured during the
/// previous stream (a different sample rate) until it observes the new clock
/// through incoming audio. Because audio is primed at the nominal rate while
/// feedback is absent, such samples must not terminate the stream before the
/// first audio packet is sent. The grace period is bounded so that a DAC that
/// permanently reports an unrelated rate is still rejected.
pub const FEEDBACK_ACQUISITION_GRACE: std::time::Duration = std::time::Duration::from_secs(2);

/// Decide whether an out-of-range feedback sample may be ignored.
///
/// Samples are tolerated only while the clock is not locked and the stream is
/// still within [`FEEDBACK_ACQUISITION_GRACE`]. After lock, or once the grace
/// period has elapsed, an out-of-range sample remains a terminal error.
pub fn out_of_range_feedback_is_tolerated(
    clock_locked: bool,
    since_stream_start: std::time::Duration,
) -> bool {
    !clock_locked && within_feedback_acquisition_grace(since_stream_start)
}

/// True while the stream is still inside [`FEEDBACK_ACQUISITION_GRACE`].
///
/// During this window a stale in-range sample from a neighbouring sample rate
/// (for example 44.1 kHz followed by 48 kHz) may seed the estimator. A later
/// step change is then handled by re-seeding the estimator instead of being
/// counted as an abrupt-rate-change failure.
pub fn within_feedback_acquisition_grace(since_stream_start: std::time::Duration) -> bool {
    since_stream_start < FEEDBACK_ACQUISITION_GRACE
}

/// Tracks consecutive abrupt feedback samples without coupling policy to libusb callbacks.
#[derive(Debug, Clone, Copy)]
pub struct FeedbackOutlierGuard {
    consecutive: u8,
    limit: u8,
}

impl FeedbackOutlierGuard {
    pub fn new(limit: u8) -> Result<Self, String> {
        if limit == 0 {
            return Err("Feedback outlier limit must be non-zero".into());
        }
        Ok(Self { consecutive: 0, limit })
    }

    pub fn record_accepted(&mut self) {
        self.consecutive = 0;
    }

    /// Returns true when the consecutive-outlier limit has been reached.
    pub fn record_outlier(&mut self) -> bool {
        self.consecutive = self.consecutive.saturating_add(1);
        self.consecutive >= self.limit
    }

    #[cfg(test)]
    pub fn consecutive(&self) -> u8 {
        self.consecutive
    }
}


/// Validate one explicit-feedback isochronous packet before decoding its clock value.
/// A feedback sample is usable only when both transfer and packet completed fully.
pub fn validate_feedback_completion(
    transfer_status: i32,
    packet_status: i32,
    actual_length: u32,
    expected_length: u32,
) -> Result<(), String> {
    if transfer_status != 0 {
        return Err(format!("USB feedback transfer failed with status {transfer_status}"));
    }
    if packet_status != 0 {
        return Err(format!("USB feedback packet failed with status {packet_status}"));
    }
    if actual_length != expected_length {
        return Err(format!(
            "USB feedback packet length mismatch: received {actual_length}, expected {expected_length}"
        ));
    }
    if expected_length == 0 {
        return Err("USB feedback packet length must be non-zero".into());
    }
    Ok(())
}

/// Allow at least two advertised feedback polling periods before treating
/// the clock as stale. The floor covers normal host scheduling jitter.
pub fn feedback_clock_stale_timeout(interval_us: u32) -> std::time::Duration {
    std::time::Duration::from_micros(u64::from(interval_us).saturating_mul(2))
        .max(std::time::Duration::from_millis(250))
}

/// The feedback transfer deadline spans at least three advertised polling
/// periods so a legal slow endpoint is not mistaken for a failed transfer.
pub fn feedback_completion_timeout(interval_us: u32) -> std::time::Duration {
    std::time::Duration::from_micros(u64::from(interval_us).saturating_mul(3))
        .max(std::time::Duration::from_millis(500))
}

/// Classify a feedback callback interval as delayed relative to the descriptor
/// polling interval. Two polling periods are allowed for host scheduling jitter.
/// Return a callback interval only when both timestamps belong to the same cadence epoch.
/// A missing baseline or a non-monotonic timestamp starts a fresh epoch.
pub fn feedback_cadence_interval_us(previous_sample_at_us: Option<u64>, current_sample_at_us: u64) -> Option<u64> {
    previous_sample_at_us
        .filter(|previous| current_sample_at_us > *previous)
        .map(|previous| current_sample_at_us - previous)
}

/// Reserve zero as the unset timestamp sentinel used by transfer telemetry.
pub fn normalize_callback_timestamp_us(timestamp_us: u64) -> u64 {
    timestamp_us.max(1)
}

/// Measure callback-to-worker dispatch latency only for monotonic timestamps.
pub fn feedback_callback_dispatch_latency_us(callback_at_us: u64, worker_at_us: u64) -> Option<u64> {
    worker_at_us.checked_sub(callback_at_us)
}

/// Treat an interval as delayed only when it exceeds four descriptor periods.
/// Android host scheduling commonly lands near 2× the advertised microframe
/// cadence; a 2× threshold produced constant false positives on class-compliant
/// high-speed DACs.
pub fn feedback_interval_is_delayed(actual_interval_us: u64, expected_interval_us: u32) -> bool {
    expected_interval_us > 0
        && actual_interval_us > u64::from(expected_interval_us).saturating_mul(4)
}

/// Missing feedback and feedback older than the timeout are both stale.
pub fn feedback_clock_is_stale(age: Option<std::time::Duration>, timeout: std::time::Duration) -> bool {
    age.map(|elapsed| elapsed > timeout).unwrap_or(true)
}

/// A completed feedback transfer is re-armed only while its stream remains active.
/// Cancellation, EOF, and terminal worker errors are absorbing shutdown barriers.
pub fn feedback_transfer_should_resubmit(
    cancelling: bool,
    feedback_cancelling: bool,
    eof: bool,
    worker_status: i32,
) -> bool {
    !cancelling && !feedback_cancelling && !eof && worker_status >= 0
}

/// A bounded low-pass estimate used by the packet scheduler. The caller must
/// validate each sample against the selected format before updating the tracker.
#[derive(Debug, Clone, Copy)]
pub struct FeedbackRateTracker {
    estimate_hz: Option<f64>,
    smoothing: f64,
    consecutive_stable_samples: u8,
}

impl FeedbackRateTracker {
    pub fn new(smoothing: f64) -> Result<Self, String> {
        if !(0.0..=1.0).contains(&smoothing) || smoothing == 0.0 {
            return Err("Feedback smoothing must be in the interval (0, 1]".into());
        }
        Ok(Self { estimate_hz: None, smoothing, consecutive_stable_samples: 0 })
    }

    pub fn update(&mut self, measured_hz: f64) -> Result<f64, String> {
        if !measured_hz.is_finite() || !(1_000.0..=MAX_FEEDBACK_RATE_HZ).contains(&measured_hz) {
            return Err("Feedback rate is outside the supported USB audio range".into());
        }
        let estimate = match self.estimate_hz {
            Some(previous) => previous + self.smoothing * (measured_hz - previous),
            None => measured_hz,
        };
        self.estimate_hz = Some(estimate);
        Ok(estimate)
    }

    /// Accept a feedback sample only when it is close to the current clock
    /// estimate. A rejected outlier does not mutate the estimator.
    pub fn update_checked(
        &mut self,
        measured_hz: f64,
        max_relative_step: f64,
    ) -> Result<Option<f64>, String> {
        if !max_relative_step.is_finite() || !(0.0..=1.0).contains(&max_relative_step) {
            return Err("Feedback outlier threshold must be in the interval [0, 1]".into());
        }
        if !measured_hz.is_finite() || !(1_000.0..=MAX_FEEDBACK_RATE_HZ).contains(&measured_hz) {
            return Err("Feedback rate is outside the supported USB audio range".into());
        }
        if let Some(previous) = self.estimate_hz {
            let relative_step = (measured_hz - previous).abs() / previous;
            if relative_step > max_relative_step {
                self.consecutive_stable_samples = 0;
                return Ok(None);
            }
        }
        let estimate = self.update(measured_hz)?;
        self.consecutive_stable_samples = self.consecutive_stable_samples.saturating_add(1);
        Ok(Some(estimate))
    }

    #[cfg(test)]
    pub fn estimate_hz(&self) -> Option<f64> { self.estimate_hz }

    /// Number of consecutive samples accepted within the configured step limit.
    pub fn consecutive_stable_samples(&self) -> u8 { self.consecutive_stable_samples }

    /// A clock is locked only after several consecutive valid samples.
    pub fn is_locked(&self, required_samples: u8) -> bool {
        required_samples > 0
            && self.estimate_hz.is_some()
            && self.consecutive_stable_samples >= required_samples
    }

    /// Start a new acquisition epoch without carrying the previous clock into it.
    pub fn reset(&mut self) {
        self.estimate_hz = None;
        self.consecutive_stable_samples = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn callback_timestamp_never_collides_with_unset_sentinel() {
        assert_eq!(normalize_callback_timestamp_us(0), 1);
        assert_eq!(normalize_callback_timestamp_us(1), 1);
        assert_eq!(normalize_callback_timestamp_us(42), 42);
    }

    #[test]
    fn callback_dispatch_latency_requires_monotonic_timestamps() {
        assert_eq!(feedback_callback_dispatch_latency_us(100, 145), Some(45));
        assert_eq!(feedback_callback_dispatch_latency_us(0, 0), Some(0));
        assert_eq!(feedback_callback_dispatch_latency_us(145, 100), None);
    }

    #[test]
    fn feedback_reacquisition_requires_drain_then_fresh_sample_then_reprime() {
        let mut state = FeedbackReacquisitionState::default();
        assert!(state.audio_submission_allowed());
        assert!(state.begin_if_stale(true));
        assert_eq!(state, FeedbackReacquisitionState::Quiescing);
        assert!(!state.audio_submission_allowed());
        assert!(state.ignores_feedback_for_estimation());
        state.audio_ring_drained();
        assert_eq!(state, FeedbackReacquisitionState::AwaitingFreshFeedback);
        assert!(!state.audio_submission_allowed());
        state.fresh_sample_accepted();
        assert_eq!(state, FeedbackReacquisitionState::Repriming);
        assert!(state.audio_submission_allowed());
        state.audio_submission_started();
        assert_eq!(state, FeedbackReacquisitionState::Running);
        assert!(!state.begin_if_stale(false));
    }

    #[test]
    fn feedback_tracker_reset_does_not_reuse_old_clock_estimate() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        assert_eq!(tracker.update(48_000.0).unwrap(), 48_000.0);
        tracker.reset();
        assert_eq!(tracker.estimate_hz(), None);
        assert_eq!(tracker.update_checked(47_999.0, 0.02).unwrap(), Some(47_999.0));
    }

    #[test]
    fn conservative_prebuffer_bound_covers_scheduler_across_rates_and_intervals() {
        for nominal_rate in [44_100, 48_000, 96_000, 192_000, 384_000, 768_000] {
            for interval_us in [125, 250, 500, 1_000] {
                let bound = conservative_packet_frame_bound(nominal_rate, u64::from(interval_us)).unwrap();
                let transfer_interval_us = u64::from(interval_us) * 8;
                let transfer_bound = conservative_packet_frame_bound(nominal_rate, transfer_interval_us).unwrap();
                for rate in [
                    f64::from(nominal_rate) * 0.90,
                    f64::from(nominal_rate),
                    f64::from(nominal_rate) * 1.10,
                ] {
                    let mut scheduler = PacketFrameScheduler::default();
                    let mut transfer_frames = 0u64;
                    for packet in 0..4_096 {
                        let frames = scheduler.next_frames(rate, interval_us).unwrap();
                        assert!(frames as u64 <= bound,
                            "nominal={nominal_rate} rate={rate} interval={interval_us} packet={packet} frames={frames} bound={bound}");
                        transfer_frames += frames as u64;
                        if packet % 8 == 7 {
                            let transfer_index = packet / 8;
                            assert!(transfer_frames <= transfer_bound,
                                "nominal={nominal_rate} rate={rate} interval={interval_us} transfer={transfer_index} frames={transfer_frames} bound={transfer_bound}");
                            transfer_frames = 0;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn conservative_prebuffer_bound_rejects_invalid_inputs_and_overflow() {
        assert!(conservative_packet_frame_bound(0, 125).is_err());
        assert!(conservative_packet_frame_bound(48_000, 0).is_err());
        assert!(conservative_packet_frame_bound(768_001, 125).is_err());
        assert!(conservative_packet_frame_bound(768_000, u64::MAX).is_err());
        assert_eq!(conservative_packet_frame_bound(48_000, 125).unwrap(), 8);
        assert_eq!(conservative_packet_frame_bound(44_100, 1_000).unwrap(), 50);
    }

    #[test]
    fn packet_scheduler_reset_discards_fractional_phase() {
        let mut scheduler = PacketFrameScheduler::default();
        assert_eq!(scheduler.next_frames(44_100.0, 125).unwrap(), 5);
        scheduler.reset();
        assert_eq!(scheduler.next_frames(44_100.0, 125).unwrap(), 5);
    }

    #[test]
    fn schedules_fractional_full_speed_44100_without_long_term_drift() {
        let mut scheduler = PacketFrameScheduler::default();
        let frames: usize = (0..1_000)
            .map(|_| scheduler.next_frames(44_100.0, 1_000).unwrap())
            .sum();
        assert_eq!(frames, 44_100);
    }

    #[test]
    fn schedules_high_speed_48000_as_six_frames_per_microframe() {
        let mut scheduler = PacketFrameScheduler::default();
        for _ in 0..100 {
            assert_eq!(scheduler.next_frames(48_000.0, 125).unwrap(), 6);
        }
    }

    #[test]
    fn schedules_high_speed_44100_fractionally_without_drift() {
        let mut scheduler = PacketFrameScheduler::default();
        let frames: usize = (0..80)
            .map(|_| scheduler.next_frames(44_100.0, 125).unwrap())
            .sum();
        assert_eq!(frames, 441);
    }

    #[test]
    fn decodes_full_speed_44100_feedback() {
        // 44.1 samples per 1 ms frame in 10.14 format.
        let fixed = (44.1_f64 * 16_384.0).round() as u32;
        let packet = [fixed as u8, (fixed >> 8) as u8, (fixed >> 16) as u8];
        let rate = decode_feedback_rate_hz(&packet, FeedbackBusSpeed::Full).unwrap();
        assert!((rate - 44_100.0).abs() < 1.0);
    }

    #[test]
    fn decodes_high_speed_48000_feedback() {
        // Six samples per 125 us microframe in 16.16 format.
        let fixed = (6.0_f64 * 65_536.0).round() as u32;
        let rate = decode_feedback_rate_hz(&fixed.to_le_bytes(), FeedbackBusSpeed::High).unwrap();
        assert!((rate - 48_000.0).abs() < 0.01);
    }

    #[test]
    fn rejects_feedback_packets_with_wrong_lengths_or_zero_values() {
        assert!(decode_feedback_rate_hz(&[1, 2], FeedbackBusSpeed::Full).is_err());
        assert!(decode_feedback_rate_hz(&[0, 0, 0], FeedbackBusSpeed::Full).is_err());
        assert!(decode_feedback_rate_hz(&[1, 2, 3], FeedbackBusSpeed::High).is_err());
        assert!(decode_feedback_rate_hz(&[0, 0, 0, 0], FeedbackBusSpeed::High).is_err());
    }

    #[test]
    fn asynchronous_audio_may_prime_at_nominal_rate_before_feedback() {
        // Missing measurement: allow nominal-rate priming on async OUT.
        assert!(audio_clock_is_ready(true, None));
        assert!(!audio_clock_is_ready(true, Some(f64::NAN)));
        assert!(!audio_clock_is_ready(true, Some(0.0)));
        assert!(audio_clock_is_ready(true, Some(48_000.0)));
        assert!(audio_clock_is_ready(false, None));
    }

    #[test]
    fn validates_feedback_against_nominal_rate_tolerance() {
        assert!(validate_feedback_rate_hz(48_000, 43_200.0).is_ok());
        assert!(validate_feedback_rate_hz(48_000, 52_800.0).is_ok());
        assert!(validate_feedback_rate_hz(48_000, 43_199.0).is_err());
        assert!(validate_feedback_rate_hz(48_000, 52_801.0).is_err());
        // Catch common wrong-unit and wrong-speed interpretations early.
        assert!(validate_feedback_rate_hz(48_000, 6_000.0).is_err());
        assert!(validate_feedback_rate_hz(48_000, 384_000.0).is_err());
        assert!(validate_feedback_rate_hz(48_000, f64::INFINITY).is_err());
        assert!(validate_feedback_rate_hz(0, 48_000.0).is_err());
    }

    #[test]
    fn scheduler_accepts_exact_nominal_plus_ten_percent_at_maximum_rate() {
        let upper = 768_000.0 * 1.10;
        assert!(upper > MAX_FEEDBACK_RATE_HZ);
        assert!(validate_feedback_rate_hz(768_000, upper).is_ok());
        assert!(PacketFrameScheduler::default().next_frames(upper, 125).is_ok());
        assert!(PacketFrameScheduler::default().next_frames(upper + 0.0001, 125).is_err());
    }

    #[test]
    fn tracker_rejects_out_of_range_and_non_finite_samples_without_mutating_estimate() {
        let mut upper_margin = FeedbackRateTracker::new(1.0).unwrap();
        assert_eq!(upper_margin.update_checked(844_800.0, 0.02).unwrap(), Some(844_800.0));
        assert!(PacketFrameScheduler::default().next_frames(844_800.0, 125).is_ok());
        assert!(upper_margin.update_checked(844_800.1, 0.02).is_err());
        assert!(PacketFrameScheduler::default().next_frames(844_800.1, 125).is_err());
        let mut tracker = FeedbackRateTracker::new(0.5).unwrap();
        assert_eq!(tracker.update(48_000.0).unwrap(), 48_000.0);
        assert!(tracker.update(0.0).is_err());
        assert!(tracker.update(f64::NAN).is_err());
        assert_eq!(tracker.estimate_hz(), Some(48_000.0));
    }

    #[test]
    fn audio_clock_submission_gate_allows_nominal_prime_before_feedback_lock() {
        // Non-feedback endpoints always submit.
        assert!(audio_clock_is_ready_with_lock(false, None, false));
        assert!(audio_clock_is_ready_with_lock(false, Some(48_000.0), false));
        // Explicit feedback may prime at the nominal rate before the clock locks.
        assert!(audio_clock_is_ready_with_lock(true, None, false));
        assert!(audio_clock_is_ready_with_lock(true, Some(48_000.0), false));
        assert!(audio_clock_is_ready_with_lock(true, Some(48_000.0), true));
        // A non-finite or non-positive measurement must not size packets.
        assert!(!audio_clock_is_ready_with_lock(true, Some(f64::NAN), true));
        assert!(!audio_clock_is_ready_with_lock(true, Some(0.0), true));
    }

    #[test]
    fn feedback_cadence_interval_requires_a_valid_same_epoch_baseline() {
        assert_eq!(feedback_cadence_interval_us(None, 10_000), None);
        assert_eq!(feedback_cadence_interval_us(Some(10_000), 10_250), Some(250));
        assert_eq!(feedback_cadence_interval_us(Some(10_000), 10_000), None);
        assert_eq!(feedback_cadence_interval_us(Some(10_250), 10_000), None);
    }

    #[test]
    fn feedback_cadence_allows_two_periods_and_flags_longer_gaps() {
        assert!(!feedback_interval_is_delayed(1_000, 1_000));
        assert!(!feedback_interval_is_delayed(4_000, 1_000));
        assert!(feedback_interval_is_delayed(4_001, 1_000));
        assert!(!feedback_interval_is_delayed(u64::MAX, 0));
        assert!(feedback_interval_is_delayed(u64::MAX, u32::MAX));
    }

    #[test]
    fn feedback_clock_requires_three_consecutive_stable_samples_to_lock() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        assert!(!tracker.is_locked(3));
        assert_eq!(tracker.update_checked(48_000.0, 0.02).unwrap(), Some(48_000.0));
        assert!(!tracker.is_locked(3));
        assert_eq!(tracker.update_checked(48_001.0, 0.02).unwrap().is_some(), true);
        assert!(!tracker.is_locked(3));
        assert_eq!(tracker.update_checked(47_999.0, 0.02).unwrap().is_some(), true);
        assert!(tracker.is_locked(3));
        assert_eq!(tracker.consecutive_stable_samples(), 3);
    }

    #[test]
    fn feedback_outlier_breaks_clock_lock_until_three_new_stable_samples() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        for rate in [48_000.0, 48_001.0, 47_999.0] {
            assert!(tracker.update_checked(rate, 0.02).unwrap().is_some());
        }
        assert!(tracker.is_locked(3));
        assert_eq!(tracker.update_checked(49_500.0, 0.02).unwrap(), None);
        assert!(!tracker.is_locked(3));
        assert_eq!(tracker.consecutive_stable_samples(), 0);
        for rate in [48_002.0, 48_000.0, 47_998.0] {
            assert!(tracker.update_checked(rate, 0.02).unwrap().is_some());
        }
        assert!(tracker.is_locked(3));
    }

    #[test]
    fn tracker_rejects_single_feedback_outlier_without_changing_clock_estimate() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        assert_eq!(tracker.update_checked(48_000.0, 0.02).unwrap(), Some(48_000.0));
        assert_eq!(tracker.update_checked(52_000.0, 0.02).unwrap(), None);
        assert_eq!(tracker.estimate_hz(), Some(48_000.0));
        assert_eq!(tracker.update_checked(48_100.0, 0.02).unwrap(), Some(48_025.0));
    }

    #[test]
    fn tracker_accepts_gradual_clock_drift_with_outlier_guard() {
        let mut tracker = FeedbackRateTracker::new(0.5).unwrap();
        assert_eq!(tracker.update_checked(44_100.0, 0.02).unwrap(), Some(44_100.0));
        assert_eq!(tracker.update_checked(44_200.0, 0.02).unwrap(), Some(44_150.0));
        assert_eq!(tracker.update_checked(44_300.0, 0.02).unwrap(), Some(44_225.0));
    }
    #[test]
    fn outlier_guard_requires_consecutive_outliers_and_resets_on_acceptance() {
        let mut guard = FeedbackOutlierGuard::new(3).unwrap();
        assert!(!guard.record_outlier());
        assert!(!guard.record_outlier());
        guard.record_accepted();
        assert_eq!(guard.consecutive(), 0);
        assert!(!guard.record_outlier());
        assert!(!guard.record_outlier());
        assert!(guard.record_outlier());
        assert_eq!(guard.consecutive(), 3);
        assert!(FeedbackOutlierGuard::new(0).is_err());
    }

    #[test]
    fn feedback_completion_requires_successful_transfer_and_packet() {
        assert_eq!(validate_feedback_completion(0, 0, 3, 3), Ok(()));
        assert!(validate_feedback_completion(5, 0, 3, 3)
            .unwrap_err().contains("transfer failed"));
        assert!(validate_feedback_completion(0, 2, 3, 3)
            .unwrap_err().contains("packet failed"));
    }

    #[test]
    fn feedback_completion_rejects_short_long_and_empty_packets() {
        assert!(validate_feedback_completion(0, 0, 2, 3)
            .unwrap_err().contains("received 2, expected 3"));
        assert!(validate_feedback_completion(0, 0, 4, 3)
            .unwrap_err().contains("received 4, expected 3"));
        assert!(validate_feedback_completion(0, 0, 0, 0)
            .unwrap_err().contains("must be non-zero"));
    }

    #[test]
    fn feedback_timeouts_follow_advertised_polling_interval() {
        use std::time::Duration;
        assert_eq!(feedback_clock_stale_timeout(1_000), Duration::from_millis(250));
        assert_eq!(feedback_completion_timeout(1_000), Duration::from_millis(500));
        assert_eq!(feedback_clock_stale_timeout(200_000), Duration::from_millis(400));
        assert_eq!(feedback_completion_timeout(200_000), Duration::from_millis(600));
        assert_eq!(feedback_clock_stale_timeout(32_768_000), Duration::from_micros(65_536_000));
        assert_eq!(feedback_completion_timeout(32_768_000), Duration::from_micros(98_304_000));
    }

    #[test]
    fn feedback_clock_staleness_handles_missing_and_expired_samples() {
        use std::time::Duration;
        let timeout = Duration::from_millis(500);
        assert!(feedback_clock_is_stale(None, timeout));
        assert!(!feedback_clock_is_stale(Some(timeout), timeout));
        assert!(feedback_clock_is_stale(Some(timeout + Duration::from_nanos(1)), timeout));
        assert!(!feedback_clock_is_stale(Some(Duration::from_millis(100)), timeout));
    }

    #[test]
    fn feedback_transfer_rearm_respects_all_shutdown_barriers() {
        assert!(feedback_transfer_should_resubmit(false, false, false, 0));
        assert!(feedback_transfer_should_resubmit(false, false, false, 1));
        assert!(!feedback_transfer_should_resubmit(true, false, false, 0));
        assert!(!feedback_transfer_should_resubmit(false, true, false, 0));
        assert!(!feedback_transfer_should_resubmit(false, false, true, 0));
        assert!(!feedback_transfer_should_resubmit(false, false, false, -1));
    }

    #[test]
    fn smooths_feedback_without_unbounded_values() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        assert_eq!(tracker.update(48_000.0).unwrap(), 48_000.0);
        assert_eq!(tracker.update(48_400.0).unwrap(), 48_100.0);
        assert!(tracker.update(f64::NAN).is_err());
    }
}


#[cfg(test)]
mod reacquisition_integration_tests {
    use super::*;
    use std::time::Duration;

    /// Deterministic worker-level harness: time and transfer completions are
    /// injected by the test, while the production policy primitives are used
    /// unchanged. No libusb device or wall-clock sleep is involved.
    struct SimulatedFeedbackStream {
        lifecycle: FeedbackReacquisitionState,
        tracker: FeedbackRateTracker,
        scheduler: PacketFrameScheduler,
        audio_transfers_in_flight: Vec<u64>,
        next_transfer_id: u64,
    }

    impl SimulatedFeedbackStream {
        fn new() -> Self {
            Self {
                lifecycle: FeedbackReacquisitionState::Running,
                tracker: FeedbackRateTracker::new(0.25).unwrap(),
                scheduler: PacketFrameScheduler::default(),
                audio_transfers_in_flight: Vec::new(),
                next_transfer_id: 1,
            }
        }

        fn submit_audio(&mut self) -> Option<u64> {
            if !self.lifecycle.audio_submission_allowed()
                || !audio_clock_is_ready(true, self.tracker.estimate_hz())
            {
                return None;
            }
            let id = self.next_transfer_id;
            self.next_transfer_id += 1;
            self.audio_transfers_in_flight.push(id);
            self.lifecycle.audio_submission_started();
            Some(id)
        }

        fn observe_feedback_age(&mut self, age: Option<Duration>, timeout: Duration) {
            let stale = feedback_clock_is_stale(age, timeout);
            self.lifecycle.begin_if_stale(stale);
        }

        fn complete_audio_transfer(&mut self, transfer_id: u64) {
            let index = self.audio_transfers_in_flight.iter()
                .position(|id| *id == transfer_id)
                .expect("audio transfer must be in flight");
            self.audio_transfers_in_flight.remove(index);
            if self.audio_transfers_in_flight.is_empty() {
                let was_quiescing =
                    self.lifecycle == FeedbackReacquisitionState::Quiescing;
                self.lifecycle.audio_ring_drained();
                if was_quiescing {
                    self.scheduler.reset();
                    self.tracker.reset();
                }
            }
        }

        fn complete_feedback(
            &mut self,
            transfer_status: i32,
            packet_status: i32,
            bytes: &[u8],
            speed: FeedbackBusSpeed,
        ) -> Result<(), String> {
            if self.lifecycle == FeedbackReacquisitionState::Failed {
                return Err("USB feedback stream is already in a terminal error state".into());
            }
            let expected = match speed {
                FeedbackBusSpeed::Full => 3,
                FeedbackBusSpeed::High => 4,
            };
            if let Err(error) = validate_feedback_completion(
                transfer_status, packet_status, bytes.len() as u32, expected,
            ) {
                self.lifecycle.fail();
                return Err(error);
            }
            let measured = match decode_feedback_rate_hz(bytes, speed) {
                Ok(rate) => rate,
                Err(error) => {
                    self.lifecycle.fail();
                    return Err(error);
                }
            };
            if self.lifecycle.ignores_feedback_for_estimation() {
                return Ok(());
            }
            if self.lifecycle == FeedbackReacquisitionState::AwaitingFreshFeedback {
                if let Err(error) = self.tracker.update_checked(measured, 0.02) {
                    self.lifecycle.fail();
                    return Err(error);
                }
                // Match the production worker: one valid packet is not enough
                // to reopen audio submission after a stale-clock drain.
                if self.tracker.is_locked(3) {
                    self.lifecycle.fresh_sample_accepted();
                }
                return Ok(());
            }
            if let Err(error) = self.tracker.update_checked(measured, 0.02) {
                self.lifecycle.fail();
                return Err(error);
            }
            Ok(())
        }
    }

    fn high_speed_feedback(rate_hz: f64) -> [u8; 4] {
        let fixed = ((rate_hz / 8_000.0) * 65_536.0).round() as u32;
        fixed.to_le_bytes()
    }

    #[test]
    fn delayed_feedback_quiesces_drains_ignores_old_samples_and_recovers() {
        let mut stream = SimulatedFeedbackStream::new();
        let timeout = Duration::from_millis(250);
        let initial = high_speed_feedback(48_000.0);

        stream.complete_feedback(0, 0, &initial, FeedbackBusSpeed::High).unwrap();
        assert_eq!(stream.tracker.estimate_hz(), Some(48_000.0));
        let first_audio = stream.submit_audio().unwrap();
        let second_audio = stream.submit_audio().unwrap();
        assert_eq!(stream.audio_transfers_in_flight.len(), 2);

        // The feedback clock ages beyond its descriptor-derived stale limit.
        stream.observe_feedback_age(Some(timeout + Duration::from_nanos(1)), timeout);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Quiescing);
        assert!(stream.submit_audio().is_none());

        // A late but otherwise valid sample during quiescing must not seed
        // the next estimator epoch while old audio packets remain in flight.
        let late = high_speed_feedback(48_020.0);
        stream.complete_feedback(0, 0, &late, FeedbackBusSpeed::High).unwrap();
        assert_eq!(stream.tracker.estimate_hz(), Some(48_000.0));

        // Complete the newer transfer first: the older transfer still keeps
        // the ring non-empty and must prevent a new feedback epoch.
        stream.complete_audio_transfer(second_audio);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Quiescing);
        assert_eq!(stream.audio_transfers_in_flight, vec![first_audio]);
        stream.complete_audio_transfer(first_audio);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::AwaitingFreshFeedback);
        assert_eq!(stream.tracker.estimate_hz(), None);

        // Only a fresh post-drain sample starts the new clock epoch.
        for rate in [48_050.0, 48_048.0] {
            let sample = high_speed_feedback(rate);
            stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).unwrap();
            assert_eq!(stream.lifecycle, FeedbackReacquisitionState::AwaitingFreshFeedback);
            assert!(stream.submit_audio().is_none());
        }
        let recovered = high_speed_feedback(48_052.0);
        stream.complete_feedback(0, 0, &recovered, FeedbackBusSpeed::High).unwrap();
        assert!(stream.tracker.is_locked(3));
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Repriming);
        assert!(stream.submit_audio().is_some());
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Running);
        assert_eq!(stream.audio_transfers_in_flight.len(), 1);
    }

    #[test]
    fn feedback_disconnect_during_reacquisition_fails_closed() {
        let mut stream = SimulatedFeedbackStream::new();
        let initial = high_speed_feedback(48_000.0);
        stream.complete_feedback(0, 0, &initial, FeedbackBusSpeed::High).unwrap();
        let audio_id = stream.submit_audio().unwrap();

        stream.observe_feedback_age(
            Some(Duration::from_millis(251)),
            Duration::from_millis(250),
        );
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Quiescing);
        assert!(stream.submit_audio().is_none());

        // Simulate libusb reporting a disconnected/cancelled feedback transfer.
        let error = stream.complete_feedback(
            -4, 0, &initial, FeedbackBusSpeed::High,
        ).unwrap_err();
        assert!(error.contains("transfer failed"));
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Failed);
        assert!(stream.submit_audio().is_none());

        // A later packet cannot revive a terminal stream.
        stream.complete_audio_transfer(audio_id);
        // Draining the final audio transfer must not move a failed lifecycle
        // into AwaitingFreshFeedback or reopen the stream.
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Failed);
        assert!(stream.submit_audio().is_none());
        assert!(stream.complete_feedback(0, 0, &initial, FeedbackBusSpeed::High).is_err());
        // The last accepted estimate may remain available for diagnostics,
        // but the terminal lifecycle prevents it from authorizing playback.
        assert_eq!(stream.tracker.estimate_hz(), Some(48_000.0));
    }

    #[test]
    fn delayed_but_not_stale_feedback_keeps_stream_running() {
        let mut stream = SimulatedFeedbackStream::new();
        let sample = high_speed_feedback(44_100.0);
        stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).unwrap();
        stream.observe_feedback_age(
            Some(Duration::from_millis(249)),
            Duration::from_millis(250),
        );
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Running);
        assert!(stream.submit_audio().is_some());
        assert!((stream.tracker.estimate_hz().unwrap() - 44_100.0).abs() < 1.0);
    }

    #[test]
    fn terminal_feedback_failure_cannot_be_revived_after_audio_ring_drains() {
        let mut stream = SimulatedFeedbackStream::new();
        let sample = high_speed_feedback(48_000.0);
        stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).unwrap();
        let first = stream.submit_audio().unwrap();
        let second = stream.submit_audio().unwrap();

        stream.observe_feedback_age(Some(Duration::from_millis(251)), Duration::from_millis(250));
        stream.complete_audio_transfer(second);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Quiescing);

        let error = stream.complete_feedback(-4, 0, &sample, FeedbackBusSpeed::High).unwrap_err();
        assert!(error.contains("transfer failed"));
        stream.complete_audio_transfer(first);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Failed);
        assert!(stream.submit_audio().is_none());

        // A valid-looking late sample must not clear the terminal error.
        assert!(stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).is_err());
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Failed);
        // Keep the last good estimate as diagnostic history; Failed is the
        // authoritative gate and must prevent that value from being reused.
        assert_eq!(stream.tracker.estimate_hz(), Some(48_000.0));
        assert!(stream.submit_audio().is_none());
    }

    #[test]
    fn feedback_recovery_waits_for_every_audio_transfer_in_any_completion_order() {
        let mut stream = SimulatedFeedbackStream::new();
        let sample = high_speed_feedback(48_000.0);
        stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).unwrap();
        let a = stream.submit_audio().unwrap();
        let b = stream.submit_audio().unwrap();
        let c = stream.submit_audio().unwrap();

        stream.observe_feedback_age(Some(Duration::from_millis(251)), Duration::from_millis(250));
        stream.complete_audio_transfer(b);
        stream.complete_audio_transfer(c);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Quiescing);
        assert_eq!(stream.audio_transfers_in_flight, vec![a]);
        assert!(stream.tracker.estimate_hz().is_some());

        stream.complete_audio_transfer(a);
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::AwaitingFreshFeedback);
        assert_eq!(stream.tracker.estimate_hz(), None);
        for rate in [48_010.0, 48_008.0] {
            let sample = high_speed_feedback(rate);
            stream.complete_feedback(0, 0, &sample, FeedbackBusSpeed::High).unwrap();
            assert_eq!(stream.lifecycle, FeedbackReacquisitionState::AwaitingFreshFeedback);
            assert!(stream.submit_audio().is_none());
        }
        let recovered = high_speed_feedback(48_012.0);
        stream.complete_feedback(0, 0, &recovered, FeedbackBusSpeed::High).unwrap();
        assert!(stream.tracker.is_locked(3));
        assert_eq!(stream.lifecycle, FeedbackReacquisitionState::Repriming);
    }


    #[test]
    fn failed_feedback_lifecycle_is_absorbing_across_drain_and_late_samples() {
        let mut state = FeedbackReacquisitionState::Quiescing;
        state.fail();
        state.audio_ring_drained();
        state.fresh_sample_accepted();
        state.audio_submission_started();
        assert_eq!(state, FeedbackReacquisitionState::Failed);
        assert!(!state.audio_submission_allowed());
        assert!(state.ignores_feedback_for_estimation());
    }
    #[test]
    fn packet_scheduler_trial_copy_preserves_phase_until_committed() {
        let mut committed = PacketFrameScheduler::default();
        assert_eq!(committed.next_frames(44_100.0, 125).unwrap(), 5);

        // A failed fill discards the trial copy; the next successful packet
        // must use the same phase it would have used without the failed attempt.
        let mut discarded_trial = committed;
        assert_eq!(discarded_trial.next_frames(44_100.0, 125).unwrap(), 6);
        assert_eq!(committed.next_frames(44_100.0, 125).unwrap(), 6);

        // Committing the trial copy advances phase exactly once.
        let mut trial = committed;
        assert_eq!(trial.next_frames(44_100.0, 125).unwrap(), 5);
        committed = trial;
        assert_eq!(committed.next_frames(44_100.0, 125).unwrap(), 6);
    }

    #[test]
    fn stale_out_of_range_feedback_is_tolerated_only_during_unlocked_grace() {
        use std::time::Duration;
        assert!(out_of_range_feedback_is_tolerated(false, Duration::from_millis(0)));
        assert!(out_of_range_feedback_is_tolerated(false, FEEDBACK_ACQUISITION_GRACE - Duration::from_millis(1)));
        assert!(!out_of_range_feedback_is_tolerated(false, FEEDBACK_ACQUISITION_GRACE));
        assert!(!out_of_range_feedback_is_tolerated(true, Duration::from_millis(0)));
    }

    #[test]
    fn previous_stream_rate_is_out_of_range_for_a_different_nominal_rate() {
        // 192 kHz or 96 kHz reported for a 44.1 kHz stream is the observed
        // stale-feedback signature; it must be rejected by range validation
        // and therefore handled by the acquisition grace policy.
        assert!(validate_feedback_rate_hz(44_100, 192_000.0).is_err());
        assert!(validate_feedback_rate_hz(44_100, 96_000.0).is_err());
        assert!(validate_feedback_rate_hz(44_100, 44_100.0).is_ok());
    }

    #[test]
    fn tracker_reset_discards_stale_seed_and_reseeds_from_next_sample() {
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        assert!(tracker.update_checked(44_100.0, 0.02).unwrap().is_some());
        // A correct 48 kHz sample is a step larger than 2% from the stale seed.
        assert!(tracker.update_checked(48_000.0, 0.02).unwrap().is_none());
        tracker.reset();
        assert_eq!(tracker.estimate_hz(), None);
        assert_eq!(tracker.update_checked(48_000.0, 0.02).unwrap(), Some(48_000.0));
    }
}
