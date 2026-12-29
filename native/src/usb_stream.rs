//! Asynchronous libusb isochronous OUT streaming.
//!
//! Transfer callbacks only publish completion state. The owning worker performs
//! packet validation, PCM production, resubmission, cancellation, and teardown.

#[cfg(any(target_os = "android", test))]
use std::{
    cell::UnsafeCell,
    sync::{
        atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
        Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[cfg(target_os = "android")]
use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    mem::ManuallyDrop,
    os::raw::c_char,
};

#[cfg(target_os = "android")]
use std::sync::{Arc, OnceLock};

#[cfg(any(target_os = "android", test))]
use rtrb::{Consumer, Producer};

#[cfg(target_os = "android")]
use crate::usb_feedback::{FeedbackBusSpeed, FeedbackOutlierGuard, FeedbackRateTracker, FeedbackReacquisitionState, PacketFrameScheduler};

#[cfg(any(target_os = "android", test))]
fn retain_submitted_resources<B, S, T>(
    buffer: Vec<B>,
    signal: Box<S>,
    session: std::sync::Arc<T>,
) -> *const T {
    // A submitted libusb transfer may still reference its buffer and callback
    // state. Keep all three allocations alive if worker unwinding bypasses the
    // normal callback-drain path; the raw transfer pointer is intentionally
    // not freed by the slot either.
    std::mem::forget(buffer);
    std::mem::forget(signal);
    std::sync::Arc::into_raw(session)
}

/// Lower bound of isochronous transfers kept in flight.
#[cfg(any(target_os = "android", test))]
const MIN_TRANSFER_RING_SIZE: usize = 4;
/// Upper bound of isochronous transfers kept in flight.
#[cfg(any(target_os = "android", test))]
const MAX_TRANSFER_RING_SIZE: usize = 32;
/// Buffering target, in microseconds, for streams whose packets all carry the same
/// number of frames (for example 48 kHz and 96 kHz at 125 us service intervals).
/// A 4 ms ring was insufficient when Android background scheduling delayed the USB
/// worker by about 15 ms. A 32 ms ring previously exposed a next-track progression
/// regression at 96 kHz, so use this intermediate 20 ms target while preserving the
/// existing EOF and track-transition tests.
#[cfg(any(target_os = "android", test))]
const CONSTANT_PACKET_RING_BUFFER_US: u64 = 20_000;
/// Buffering target for streams whose packets alternate between frame counts (44.1 kHz
/// and 88.2 kHz). An 8 ms ring was smaller than the 17.963 ms maximum submit gap observed
/// on a physical Android/DAC run, and the ring went dry despite a nearly full PCM queue.
/// Use 20 ms to cover that measured scheduling stall while staying below the 32 ms depth
/// that previously exposed packet-length mismatches on one DAC. Keep this experimental
/// target subject to physical validation; transport errors remain fatal.
#[cfg(any(target_os = "android", test))]
const FRACTIONAL_PACKET_RING_BUFFER_US: u64 = 20_000;
/// Requested nice values for the USB submit and PCM decode threads (Android
/// `THREAD_PRIORITY_URGENT_AUDIO` is -19). Best effort; see
/// [`raise_current_thread_priority`].
#[cfg(target_os = "android")]
const USB_WORKER_THREAD_NICE: i32 = -19;
#[cfg(target_os = "android")]
const PCM_DECODE_THREAD_NICE: i32 = -16;
#[cfg(any(target_os = "android", test))]
const PACKETS_PER_TRANSFER: usize = 8;
#[cfg(target_os = "android")]
const TRANSFER_COMPLETION_TIMEOUT: Duration = Duration::from_millis(500);
/// Require multiple consecutive valid explicit-feedback packets before clock lock.
#[cfg(target_os = "android")]
const REQUIRED_STABLE_FEEDBACK_SAMPLES: u8 = 3;
/// Quiesce the audio ring before the longer feedback-transfer timeout expires.
#[cfg(target_os = "android")]
const FEEDBACK_CLOCK_STALE_TIMEOUT: Duration = Duration::from_millis(250);
#[cfg(target_os = "android")]
const TRANSFER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(target_os = "android")]
const WORKER_JOIN_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "android")]
const PAUSE_DRAIN_TIMEOUT: Duration = Duration::from_millis(750);

#[cfg(any(target_os = "android", test))]
const PCM_QUEUE_CAPACITY_FRAMES: usize = 16_384;
#[cfg(any(target_os = "android", test))]
const PCM_PRODUCER_CHUNK_FRAMES: usize = 2_048;

#[cfg(any(target_os = "android", test))]
struct PcmQueue {
    producer: UnsafeCell<Producer<u8>>,
    consumer: UnsafeCell<Consumer<u8>>,
    queued_frames: AtomicU64,
    eof: AtomicBool,
    error: Mutex<Option<String>>,
    frame_bytes: usize,
    decoder_read_calls: AtomicU64,
    decoder_read_total_us: AtomicU64,
    decoder_read_max_us: AtomicU64,
    starvation_count: AtomicU64,
    queued_min_frames: AtomicU64,
}

// SAFETY: PcmQueue is used with exactly one decoder producer and one USB
// submit-worker consumer. Each SPSC endpoint is accessed mutably only by its
// designated thread. Occupancy and EOF are communicated through atomics; the
// optional decoder error is shared separately through its Mutex.
#[cfg(any(target_os = "android", test))]
unsafe impl Sync for PcmQueue {}

#[cfg(any(target_os = "android", test))]
impl PcmQueue {
    fn new(frame_bytes: usize) -> Result<Self, String> {
        if frame_bytes == 0 { return Err("PCM queue frame size is zero".into()); }
        let capacity_bytes = frame_bytes.checked_mul(PCM_QUEUE_CAPACITY_FRAMES)
            .ok_or("PCM queue capacity overflow")?;
        let (producer, consumer) = crate::pcm_transport::new_pcm_byte_ring(capacity_bytes)?;
        Ok(Self {
            producer: UnsafeCell::new(producer),
            consumer: UnsafeCell::new(consumer),
            queued_frames: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            error: Mutex::new(None),
            frame_bytes,
            decoder_read_calls: AtomicU64::new(0),
            decoder_read_total_us: AtomicU64::new(0),
            decoder_read_max_us: AtomicU64::new(0),
            starvation_count: AtomicU64::new(0),
            queued_min_frames: AtomicU64::new(u64::MAX),
        })
    }

    fn occupancy(&self) -> (usize, bool, Option<String>) {
        let queued_frames = self.queued_frames.load(Ordering::Acquire) as usize;
        let error = self.error.lock().unwrap_or_else(|poison| poison.into_inner()).clone();
        (queued_frames, self.eof.load(Ordering::Acquire), error)
    }

    #[cfg(any(target_os = "android", test))]
    fn record_occupancy(&self, frames: usize) {
        self.queued_min_frames.fetch_min(frames as u64, Ordering::Relaxed);
    }

    #[cfg(target_os = "android")]
    fn record_starvation(&self) {
        self.starvation_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Strict push: a full queue is reported as an error.
    ///
    /// Producers that can wait for the consumer must use [`Self::try_push`].
    #[cfg(test)]
    fn push(&self, bytes: &[u8]) -> Result<(), String> {
        if self.try_push(bytes)? {
            Ok(())
        } else {
            Err("PCM producer exceeded the bounded queue capacity".into())
        }
    }

    /// Attempts to enqueue `bytes` without blocking.
    ///
    /// Returns `Ok(true)` when the bytes were enqueued and `Ok(false)` when
    /// the queue currently lacks room for them. A full queue is a transient
    /// flow-control condition: the consumer releases ring space in
    /// `take_frames` before it decrements `queued_frames`, so the producer may
    /// observe free ring slots while the occupancy counter still includes
    /// frames that were already consumed. Only malformed input and terminal
    /// producer states are errors.
    fn try_push(&self, bytes: &[u8]) -> Result<bool, String> {
        if self.frame_bytes == 0 || !bytes.len().is_multiple_of(self.frame_bytes) {
            return Err("Decoder produced PCM that is not aligned to complete frames".into());
        }
        if self.eof.load(Ordering::Acquire) {
            return Err("PCM producer attempted to write after terminal state".into());
        }
        let frames = (bytes.len() / self.frame_bytes) as u64;
        let capacity = PCM_QUEUE_CAPACITY_FRAMES as u64;
        // Reserve bounded occupancy before publishing ring slots. A plain
        // fetch_add can transiently report more than capacity while a push
        // that the ring will reject is still being rolled back.
        let mut queued = self.queued_frames.load(Ordering::Acquire);
        loop {
            if frames > capacity.saturating_sub(queued) {
                return Ok(false);
            }
            match self.queued_frames.compare_exchange_weak(
                queued,
                queued + frames,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(observed) => queued = observed,
            }
        }
        let producer = unsafe { &mut *self.producer.get() };
        if producer.push_entire_slice(bytes).is_err() {
            self.queued_frames.fetch_sub(frames, Ordering::AcqRel);
            return Ok(false);
        }
        Ok(true)
    }

    fn finish(&self, error: Option<String>) {
        if let Some(message) = error {
            *self.error.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(message);
        }
        self.eof.store(true, Ordering::Release);
    }

    fn take_frames(&self, requested: usize, allow_partial: bool) -> Option<Vec<u8>> {
        let consumer = unsafe { &mut *self.consumer.get() };
        let available_bytes = consumer.slots();
        let available_frames = available_bytes / self.frame_bytes;
        if available_frames < requested && !allow_partial { return None; }
        let frames = available_frames.min(requested);
        let byte_count = frames.checked_mul(self.frame_bytes)?;
        let mut bytes = vec![0; byte_count];
        let popped_len = {
            let (popped, _) = consumer.pop_partial_slice(&mut bytes);
            popped.len()
        };
        bytes.truncate(popped_len);
        self.queued_frames.fetch_sub((popped_len / self.frame_bytes) as u64, Ordering::AcqRel);
        Some(bytes)
    }

    fn is_drained_eof(&self) -> bool {
        self.eof.load(Ordering::Acquire)
            && self.queued_frames.load(Ordering::Acquire) == 0
    }

    fn metrics(&self) -> (u64, u64, u64, u64, u64) {
        let calls = self.decoder_read_calls.load(Ordering::Relaxed);
        let total = self.decoder_read_total_us.load(Ordering::Relaxed);
        let max = self.decoder_read_max_us.load(Ordering::Relaxed);
        let starvation = self.starvation_count.load(Ordering::Relaxed);
        let minimum = self.queued_min_frames.load(Ordering::Relaxed);
        (calls, total.checked_div(calls).unwrap_or(0), max, starvation,
            if minimum == u64::MAX { 0 } else { minimum })
    }
}

/// True when every service interval carries a whole number of frames.
#[cfg(any(target_os = "android", test))]
fn has_constant_packet_frames(sample_rate: u32, interval_us: u32) -> bool {
    (u64::from(sample_rate) * u64::from(interval_us)).is_multiple_of(1_000_000)
}

/// Number of isochronous transfers to keep in flight for a stream, bounded to
/// [`MIN_TRANSFER_RING_SIZE`]..=[`MAX_TRANSFER_RING_SIZE`].
#[cfg(any(target_os = "android", test))]
fn transfer_ring_size(sample_rate: u32, interval_us: u32) -> Result<usize, String> {
    let target_us = if has_constant_packet_frames(sample_rate, interval_us) {
        CONSTANT_PACKET_RING_BUFFER_US
    } else {
        FRACTIONAL_PACKET_RING_BUFFER_US
    };
    transfer_ring_size_for(target_us, sample_rate, interval_us)
}

/// Ring depth for an explicit buffering target. Reject configurations where the
/// minimum in-flight ring cannot fit within half of the bounded PCM queue.
#[cfg(any(target_os = "android", test))]
fn transfer_ring_size_for(target_us: u64, sample_rate: u32, interval_us: u32) -> Result<usize, String> {
    let transfer_us = (PACKETS_PER_TRANSFER as u64)
        .checked_mul(u64::from(interval_us.max(1)))
        .ok_or("USB transfer duration overflow")?;
    if transfer_us == 0 {
        return Err("USB transfer duration must be non-zero".into());
    }
    let wanted_numerator = target_us.checked_add(transfer_us - 1)
        .ok_or("USB transfer ring target overflow")?;
    let wanted = (wanted_numerator / transfer_us)
        .clamp(MIN_TRANSFER_RING_SIZE as u64, MAX_TRANSFER_RING_SIZE as u64) as usize;
    // Explicit feedback is accepted within ±10% of the nominal rate. Size
    // the in-flight ring for the upper bound, not only the nominal rate, so
    // actual packet scheduling cannot exceed the PCM queue budget.
    // ceil(sample_rate * 1.10 * transfer_us / 1_000_000), kept integral.
    let frames_per_transfer = crate::usb_feedback::conservative_packet_frame_bound(sample_rate, transfer_us)?;
    let queue_limited = (PCM_QUEUE_CAPACITY_FRAMES as u64 / 2) / frames_per_transfer;
    if queue_limited < MIN_TRANSFER_RING_SIZE as u64 {
        return Err(format!(
            "USB transfer ring minimum of {MIN_TRANSFER_RING_SIZE} slots exceeds half of the PCM queue capacity"
        ));
    }
    Ok(wanted.min(queue_limited as usize).clamp(MIN_TRANSFER_RING_SIZE, MAX_TRANSFER_RING_SIZE))
}

/// Raises the scheduling priority of the calling thread (negative nice value).
///
/// Best effort: Android may refuse the request, in which case the thread keeps its
/// default priority and the outcome is logged.
#[cfg(target_os = "android")]
fn raise_current_thread_priority(label: &str, nice: i32) {
    let tid = unsafe { libc::gettid() };
    let result = unsafe { libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, nice) };
    let errno = if result == 0 { 0 } else { std::io::Error::last_os_error().raw_os_error().unwrap_or(-1) };
    log_usb_diagnostic(&format!(
        "USB_THREAD_PRIORITY thread={label} requestedNice={nice} result={result} errno={errno}"
    ));
}

#[cfg(any(target_os = "android", test))]
fn wait_for_pcm_prebuffer(
    queue: &PcmQueue,
    required_frames: usize,
    stop: &AtomicBool,
    timeout: Duration,
) -> Result<usize, String> {
    let started = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            return Err("USB PCM startup prebuffer cancelled".into());
        }
        let (queued_frames, producer_eof, producer_error) = queue.occupancy();
        if let Some(message) = producer_error {
            return Err(format!("USB PCM producer failed during startup prebuffer: {message}"));
        }
        if queued_frames >= required_frames || (producer_eof && queued_frames > 0) {
            return Ok(queued_frames);
        }
        if producer_eof {
            return Err("USB PCM producer reached EOF before producing startup audio".into());
        }
        if started.elapsed() >= timeout {
            return Err(format!(
                "Timed out waiting for USB PCM startup prebuffer: queued {queued_frames} frames, required {required_frames}"
            ));
        }
        thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(any(target_os = "android", test))]
fn read_decoder_chunk_if_running<T, E>(
    stop: &AtomicBool,
    read: impl FnOnce() -> Result<T, E>,
) -> Option<Result<T, E>> {
    if stop.load(Ordering::Acquire) {
        return None;
    }
    let result = read();
    if stop.load(Ordering::Acquire) { None } else { Some(result) }
}

#[cfg(any(target_os = "android", test))]
fn push_pcm_bytes_with_backpressure(
    queue: &PcmQueue,
    bytes: &[u8],
    stop: &AtomicBool,
) -> Result<bool, String> {
    if queue.frame_bytes == 0 || !bytes.len().is_multiple_of(queue.frame_bytes) {
        return Err("Converted USB PCM is not aligned to complete output frames".into());
    }
    let total_frames = bytes.len() / queue.frame_bytes;
    let mut offset_frames = 0usize;
    while offset_frames < total_frames {
        if stop.load(Ordering::Acquire) { return Ok(false); }
        let free_frames = unsafe { (&*queue.producer.get()).slots() } / queue.frame_bytes;
        if free_frames == 0 {
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        let frames = free_frames.min(PCM_PRODUCER_CHUNK_FRAMES)
            .min(total_frames - offset_frames);
        let start = offset_frames * queue.frame_bytes;
        let end = start + frames * queue.frame_bytes;
        // A full queue is transient back-pressure, not a failure: wait for the
        // USB submit worker to release space and retry the same chunk.
        if !queue.try_push(&bytes[start..end])? {
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        offset_frames += frames;
    }
    Ok(true)
}

#[cfg(any(target_os = "android", test))]
fn spawn_pcm_producer_worker<F, S>(
    spawn: S,
    worker: F,
) -> std::io::Result<JoinHandle<()>>
where
    F: FnOnce() + Send + 'static,
    S: FnOnce(F) -> std::io::Result<JoinHandle<()>>,
{
    spawn(worker)
}

#[cfg(any(target_os = "android", test))]
fn run_pcm_producer_worker<F>(queue: &PcmQueue, worker: F)
where
    F: FnOnce(),
{
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(worker)).is_err()
        && !queue.eof.load(Ordering::Acquire)
    {
        queue.finish(Some("USB PCM decoder producer panicked".into()));
    }
}

#[cfg(target_os = "android")]
type PcmProducerWorker = (Arc<PcmQueue>, JoinHandle<()>);

#[cfg(target_os = "android")]
fn start_pcm_producer(
    decoder_handle: i64,
    config: StreamConfig,
    stop: Arc<AtomicBool>,
) -> Result<Option<PcmProducerWorker>, String> {
    let decoder = crate::streaming::decoder_ref(decoder_handle)
        .ok_or("Unknown stream decoder handle")?;
    let (source_rate, source_channels, source_bits, source_data_format, is_dsd) = {
        let Some(mut decoder) = crate::streaming::lock_decoder_while_running(&decoder, &stop) else {
            return Ok(None);
        };
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        decoder.prime_output_format()?;
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        let metadata = decoder.playback_metadata();
        (metadata.0, metadata.1, metadata.2, metadata.3, decoder.is_dsd())
    };
    if source_channels != usize::from(config.channels) {
        return Err(format!(
            "USB output has {} channels but decoded source has {source_channels}",
            config.channels
        ));
    }
    let output_format = crate::pcm_format::PcmFormat {
        sample_rate: config.sample_rate,
        channels: u16::from(config.channels),
        valid_bits: config.valid_bits,
        subslot_bytes: config.subslot_bytes,
        little_endian: true,
    };
    if is_dsd {
        if matches!(config.data_format, 4..=6) {
            {
                let Some(mut guard) = crate::streaming::lock_decoder_while_running(&decoder, &stop) else {
                    return Ok(None);
                };
                if config.data_format == 6 {
                    let profile = config.uac2_profile
                        .ok_or("UAC2 Native DSD transfer is missing its validated device profile")?;
                    guard.configure_dsd_usb_output_with_uac2_profile(
                        config.sample_rate,
                        config.channels,
                        config.valid_bits,
                        config.subslot_bytes,
                        config.endpoint,
                        profile,
                    )?;
                } else {
                    guard.configure_dsd_usb_output(
                        config.data_format,
                        config.sample_rate,
                        config.channels,
                        config.valid_bits,
                        config.subslot_bytes,
                    )?;
                }
            }
            let transport = match config.data_format { 4 => "native-uac3", 6 => "native-uac2-profile", _ => "dop" };
            log_usb_diagnostic(&format!(
                "USB_DSD_DIRECT_PIPELINE mode={transport} preparedRateHz={source_rate} transportRateHz={} channels={} bits={} subslot={}",
                config.sample_rate, config.channels, config.valid_bits, config.subslot_bytes
            ));
            let frame_bytes = usize::from(config.channels)
                .checked_mul(usize::from(config.subslot_bytes))
                .ok_or("Direct DSD USB producer frame size overflow")?;
            let queue = Arc::new(PcmQueue::new(frame_bytes)?);
            let producer_queue = Arc::clone(&queue);
            let producer_stop = Arc::clone(&stop);
            let worker_decoder = Arc::clone(&decoder);
            let worker = spawn_pcm_producer_worker(
                |worker| thread::Builder::new()
                    .name("flowery-usb-dsd-direct".into())
                    .spawn(worker),
                move || {
                    run_pcm_producer_worker(&producer_queue, || {
                        raise_current_thread_priority("flowery-usb-dsd-direct", PCM_DECODE_THREAD_NICE);
                        while !producer_stop.load(Ordering::Acquire) {
                            if producer_queue.eof.load(Ordering::Acquire) { break; }
                            if producer_queue.error.lock().unwrap_or_else(|error| error.into_inner()).is_some() { break; }
                            let free_frames = unsafe { (&*producer_queue.producer.get()).slots() }
                                / producer_queue.frame_bytes;
                            if free_frames == 0 {
                                thread::sleep(Duration::from_millis(1));
                                continue;
                            }
                            let started = Instant::now();
                            let decoded = read_decoder_chunk_if_running(&producer_stop, || {
                                let Some(mut guard) = crate::streaming::lock_decoder_while_running(
                                    &worker_decoder, &producer_stop,
                                ) else {
                                    return Ok(None);
                                };
                                guard.read_dsd_usb_bytes(
                                    free_frames.min(PCM_PRODUCER_CHUNK_FRAMES)
                                )
                            });
                            let elapsed = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                            producer_queue.decoder_read_calls.fetch_add(1, Ordering::Relaxed);
                            producer_queue.decoder_read_total_us.fetch_add(elapsed, Ordering::Relaxed);
                            producer_queue.decoder_read_max_us.fetch_max(elapsed, Ordering::Relaxed);
                            let Some(decoded) = decoded else { break; };
                            match decoded {
                                Ok(Some(bytes)) if bytes.is_empty() => continue,
                                Ok(Some(bytes)) => match push_pcm_bytes_with_backpressure(
                                    &producer_queue, &bytes, &producer_stop,
                                ) {
                                    Ok(true) => {}
                                    Ok(false) => break,
                                    Err(message) => {
                                        producer_queue.finish(Some(message));
                                        break;
                                    }
                                },
                                Ok(None) => {
                                    producer_queue.finish(None);
                                    break;
                                }
                                Err(message) => {
                                    producer_queue.finish(Some(message));
                                    break;
                                }
                            }
                        }
                    });
                },
            ).map_err(|error| error.to_string())?;
            return Ok(Some((queue, worker)));
        }
        if matches!(config.data_format, 4..=6) {
            return Err("Native DSD and DoP USB transports require a DSD source".into());
        }
        if config.data_format != 1 {
            return Err("DSD PCM fallback requires a signed PCM USB output tuple".into());
        }
        let output_format = output_format.validate().map_err(str::to_string)?;
        let dither_seed = (decoder_handle as u64)
            ^ u64::from(config.sample_rate).rotate_left(17)
            ^ u64::from(config.valid_bits).rotate_left(31);
        {
            let Some(mut guard) = crate::streaming::lock_decoder_while_running(&decoder, &stop) else {
                return Ok(None);
            };
            guard.configure_dsd_pcm_output(output_format, dither_seed)?;
        }
        log_usb_diagnostic(&format!(
            "USB_DSD_PCM_PIPELINE preparedRateHz={source_rate} outputRateHz={} channels={} bits={} subslot={}",
            config.sample_rate, config.channels, config.valid_bits, config.subslot_bytes
        ));
        let frame_bytes = usize::from(config.channels)
            .checked_mul(usize::from(config.subslot_bytes))
            .ok_or("DSD PCM producer frame size overflow")?;
        let queue = Arc::new(PcmQueue::new(frame_bytes)?);
        let producer_queue = Arc::clone(&queue);
        let producer_stop = Arc::clone(&stop);
        let worker_decoder = Arc::clone(&decoder);
        let worker = spawn_pcm_producer_worker(
            |worker| thread::Builder::new()
                .name("flowery-usb-dsd-pcm".into())
                .spawn(worker),
            move || {
                run_pcm_producer_worker(&producer_queue, || {
                    raise_current_thread_priority("flowery-usb-dsd-pcm", PCM_DECODE_THREAD_NICE);
                    while !producer_stop.load(Ordering::Acquire) {
                        if producer_queue.eof.load(Ordering::Acquire) { break; }
                        if producer_queue.error.lock().unwrap_or_else(|error| error.into_inner()).is_some() { break; }
                        let free_frames = unsafe { (&*producer_queue.producer.get()).slots() }
                            / producer_queue.frame_bytes;
                        if free_frames == 0 {
                            thread::sleep(Duration::from_millis(1));
                            continue;
                        }
                        let started = Instant::now();
                        let decoded = read_decoder_chunk_if_running(&producer_stop, || {
                            let Some(mut guard) = crate::streaming::lock_decoder_while_running(
                                &worker_decoder, &producer_stop,
                            ) else {
                                return Ok(None);
                            };
                            guard.read_dsd_pcm_bytes(
                                free_frames.min(PCM_PRODUCER_CHUNK_FRAMES)
                            )
                        });
                        let elapsed = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                        producer_queue.decoder_read_calls.fetch_add(1, Ordering::Relaxed);
                        producer_queue.decoder_read_total_us.fetch_add(elapsed, Ordering::Relaxed);
                        producer_queue.decoder_read_max_us.fetch_max(elapsed, Ordering::Relaxed);
                        let Some(decoded) = decoded else { break; };
                        match decoded {
                            Ok(Some(bytes)) if bytes.is_empty() => continue,
                            Ok(Some(bytes)) => match push_pcm_bytes_with_backpressure(
                                &producer_queue, &bytes, &producer_stop,
                            ) {
                                Ok(true) => {}
                                Ok(false) => break,
                                Err(message) => {
                                    producer_queue.finish(Some(message));
                                    break;
                                }
                            },
                            Ok(None) => {
                                producer_queue.finish(None);
                                break;
                            }
                            Err(message) => {
                                producer_queue.finish(Some(message));
                                break;
                            }
                        }
                    }
                });
            },
        ).map_err(|error| error.to_string())?;
        return Ok(Some((queue, worker)));
    }
    let pipeline = crate::pcm_format::UsbPcmOutputPipeline::new(
        u32::try_from(source_rate).map_err(|_| "Source sample rate exceeds USB conversion range")?,
        source_bits,
        source_data_format,
        output_format,
        config.data_format,
        (decoder_handle as u64) ^ u64::from(source_rate as u32).rotate_left(17),
    ).map_err(str::to_string)?;
    log_usb_diagnostic(&format!(
        "USB_PCM_PIPELINE sourceRate={source_rate} sourceChannels={source_channels} sourceBits={source_bits} sourceFormat={source_data_format} outputRate={} outputChannels={} outputBits={} outputSubslot={} outputFormat={} resampling={} passthrough={}",
        config.sample_rate, config.channels, config.valid_bits, config.subslot_bytes,
        config.data_format, pipeline.is_resampling(), pipeline.is_passthrough()
    ));

    let frame_bytes = usize::from(config.channels)
        .checked_mul(usize::from(config.subslot_bytes))
        .ok_or("PCM producer frame size overflow")?;
    let queue = Arc::new(PcmQueue::new(frame_bytes)?);
    let producer_queue = Arc::clone(&queue);
    let producer_stop = Arc::clone(&stop);
    // Keep the decoder alive for the entire producer lifetime, including a
    // potentially blocked read. Closing its registry handle cannot invalidate
    // an in-flight worker's decoder reference.
    let worker_decoder = Arc::clone(&decoder);
    let worker = spawn_pcm_producer_worker(
        |worker| thread::Builder::new()
            .name("flowery-usb-pcm-decode".into())
            .spawn(worker),
        move || {
            run_pcm_producer_worker(&producer_queue, || {
            raise_current_thread_priority("flowery-usb-pcm-decode", PCM_DECODE_THREAD_NICE);
            let mut performance_hint = crate::performance_hint::WorkerHint::for_current_thread();
            log_usb_diagnostic(&format!(
                "USB_PERFORMANCE_HINT worker=pcm-decode enabled={}",
                performance_hint.as_ref().map(|hint| hint.is_enabled()).unwrap_or(false)
            ));
            let decoder = worker_decoder;
            let mut pipeline = pipeline;
            while !producer_stop.load(Ordering::Acquire) {
                if producer_queue.eof.load(Ordering::Acquire) { break; }
                if producer_queue.error.lock().unwrap_or_else(|error| error.into_inner()).is_some() { break; }

                // Leave headroom for the resampler's delayed filter tail and for
                // the output/input rate ratio. The queue is measured in DAC frames.
                let free_frames = unsafe { (&*producer_queue.producer.get()).slots() }
                    / producer_queue.frame_bytes;
                let usable_output_frames = free_frames.saturating_sub(128);
                if usable_output_frames == 0 {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let input_budget = ((usable_output_frames as u128)
                    .saturating_mul(u128::from(source_rate as u32))
                    / u128::from(config.sample_rate))
                    .max(1)
                    .min(PCM_PRODUCER_CHUNK_FRAMES as u128) as usize;

                let started = Instant::now();
                let decoded = read_decoder_chunk_if_running(&producer_stop, || {
                    crate::streaming::read_usb_output_chunk_from_decoder(
                        &decoder, input_budget, &mut pipeline, &producer_stop,
                    )
                });
                let elapsed = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                producer_queue.decoder_read_calls.fetch_add(1, Ordering::Relaxed);
                producer_queue.decoder_read_total_us.fetch_add(elapsed, Ordering::Relaxed);
                producer_queue.decoder_read_max_us.fetch_max(elapsed, Ordering::Relaxed);

                let Some(decoded) = decoded else { break; };
                match decoded {
                    Ok(Some(bytes)) if bytes.is_empty() => continue,
                    Ok(Some(bytes)) => {
                        match push_pcm_bytes_with_backpressure(&producer_queue, &bytes, &producer_stop) {
                            Ok(true) => {
                                if let Some(hint) = performance_hint.as_mut() {
                                    hint.report(started.elapsed());
                                }
                            }
                            Ok(false) => break,
                            Err(message) => {
                                producer_queue.finish(Some(message));
                                break;
                            }
                        }
                    }
                    Ok(None) => {
                        match pipeline.finish() {
                            Ok(tail) => match push_pcm_bytes_with_backpressure(
                                &producer_queue, &tail, &producer_stop,
                            ) {
                                Ok(true) => producer_queue.finish(None),
                                Ok(false) => {}
                                Err(message) => producer_queue.finish(Some(message)),
                            },
                            Err(message) => producer_queue.finish(Some(message.to_string())),
                        }
                        break;
                    }
                    Err(message) => {
                        producer_queue.finish(Some(message));
                        break;
                    }
                }
            }
            });
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(Some((queue, worker)))
}

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
}

#[cfg(target_os = "android")]
fn log_usb_diagnostic(message: &str) {
    let tag = CString::new("FloweryUsbNative").expect("static log tag");
    let safe_message = message.replace('\0', " ");
    let text = CString::new(safe_message).expect("NUL bytes were replaced");
    unsafe {
        __android_log_write(4, tag.as_ptr(), text.as_ptr());
    }
}

// Host-side unit tests compile the USB stream state machine without Android's
// liblog. Keep diagnostic call sites available while avoiding an Android link.
#[cfg(all(test, not(target_os = "android")))]
fn log_usb_diagnostic(message: &str) {
    eprintln!("{message}");
}

/// Whether a libusb transfer completion reports a transport-level failure.
#[cfg(any(target_os = "android", test))]
fn transfer_status_failed(status: i32) -> bool {
    status != 0
}

#[cfg(target_os = "android")]
fn transfer_packet_metrics(slot: &TransferSlot) -> (u64, u64, u32, i32) {
    unsafe {
        let transfer_status = (*slot.transfer).status;
        let descriptors = (*slot.transfer).iso_packet_desc.as_ptr();
        let mut expected_bytes = 0u64;
        let mut actual_bytes = 0u64;
        let mut packet_errors = 0u32;
        for index in 0..PACKETS_PER_TRANSFER {
            let descriptor = &*descriptors.add(index);
            expected_bytes = expected_bytes.saturating_add(u64::from(descriptor.length));
            actual_bytes = actual_bytes.saturating_add(u64::from(descriptor.actual_length));
            if descriptor.status != 0 || descriptor.actual_length != descriptor.length {
                packet_errors = packet_errors.saturating_add(1);
            }
        }
        (expected_bytes, actual_bytes, packet_errors, transfer_status)
    }
}

/// Per-packet `length/actual_length/status` of a completed transfer, for diagnostics.
#[cfg(target_os = "android")]
fn describe_transfer_packets(slot: &TransferSlot) -> String {
    unsafe {
        let descriptors = (*slot.transfer).iso_packet_desc.as_ptr();
        (0..PACKETS_PER_TRANSFER)
            .map(|index| {
                let descriptor = &*descriptors.add(index);
                format!("{}/{}/{}", descriptor.length, descriptor.actual_length, descriptor.status)
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[cfg(target_os = "android")]
struct TransferSignal {
    completed: AtomicBool,
    completed_at_us: AtomicU64,
}

#[cfg(target_os = "android")]
static CALLBACK_CLOCK_ORIGIN: OnceLock<Instant> = OnceLock::new();

#[cfg(target_os = "android")]
fn callback_clock_us() -> u64 {
    crate::usb_feedback::normalize_callback_timestamp_us(
        CALLBACK_CLOCK_ORIGIN.get_or_init(Instant::now)
            .elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
    )
}

#[cfg(target_os = "android")]
struct TransferSlot {
    transfer: *mut libusb1_sys::libusb_transfer,
    buffer: ManuallyDrop<Vec<u8>>,
    signal: ManuallyDrop<Box<TransferSignal>>,
    session: ManuallyDrop<Arc<crate::usb_libusb::UsbSession>>,
    submitted: bool,
    audio_frames: u64,
    submitted_at: Option<Instant>,
    fill_duration_us: u64,
    zero_padded_frames: u64,
    completion_at_us: Option<u64>,
}

#[cfg(target_os = "android")]
struct FeedbackSlot {
    transfer: *mut libusb1_sys::libusb_transfer,
    buffer: ManuallyDrop<Vec<u8>>,
    signal: ManuallyDrop<Box<TransferSignal>>,
    session: ManuallyDrop<Arc<crate::usb_libusb::UsbSession>>,
    submitted: bool,
    submitted_at: Option<Instant>,
}

#[cfg(target_os = "android")]
impl Drop for TransferSlot {
    fn drop(&mut self) {
        if crate::usb_isochronous::transfer_allocation_must_be_retained(self.submitted) {
            // libusb may still access the transfer, buffer, and callback state.
            // Retain the session/context as well; leaking is safer than unwinding
            // into a use-after-free if the worker panics before observing a callback.
            // Move every callback-visible allocation out of ManuallyDrop.
            // The submitted transfer itself is a raw pointer and remains
            // allocated; retain its buffer, callback state, and session too.
            let buffer = unsafe { ManuallyDrop::take(&mut self.buffer) };
            let signal = unsafe { ManuallyDrop::take(&mut self.signal) };
            let session = unsafe { ManuallyDrop::take(&mut self.session) };
            let _ = retain_submitted_resources(buffer, signal, session);
            return;
        }
        unsafe {
            if !self.transfer.is_null() {
                libusb1_sys::libusb_free_transfer(self.transfer);
                self.transfer = std::ptr::null_mut();
            }
            ManuallyDrop::drop(&mut self.buffer);
            ManuallyDrop::drop(&mut self.signal);
            ManuallyDrop::drop(&mut self.session);
        }
    }
}

#[cfg(target_os = "android")]
impl Drop for FeedbackSlot {
    fn drop(&mut self) {
        if crate::usb_isochronous::transfer_allocation_must_be_retained(self.submitted) {
            // Move every callback-visible allocation out of ManuallyDrop.
            // The submitted transfer itself is a raw pointer and remains
            // allocated; retain its buffer, callback state, and session too.
            let buffer = unsafe { ManuallyDrop::take(&mut self.buffer) };
            let signal = unsafe { ManuallyDrop::take(&mut self.signal) };
            let session = unsafe { ManuallyDrop::take(&mut self.session) };
            let _ = retain_submitted_resources(buffer, signal, session);
            return;
        }
        unsafe {
            if !self.transfer.is_null() {
                libusb1_sys::libusb_free_transfer(self.transfer);
                self.transfer = std::ptr::null_mut();
            }
            ManuallyDrop::drop(&mut self.buffer);
            ManuallyDrop::drop(&mut self.signal);
            ManuallyDrop::drop(&mut self.session);
        }
    }
}

#[cfg(target_os = "android")]
extern "system" fn transfer_callback(transfer: *mut libusb1_sys::libusb_transfer) {
    if transfer.is_null() { return; }
    unsafe {
        let signal = (*transfer).user_data as *const TransferSignal;
        if !signal.is_null() {
            (*signal).completed_at_us.store(callback_clock_us(), Ordering::Relaxed);
            (*signal).completed.store(true, Ordering::Release);
        }
    }
}

#[cfg(target_os = "android")]
#[derive(Clone, Copy)]
struct StreamConfig {
    endpoint: u8,
    sample_rate: u32,
    channels: u8,
    valid_bits: u8,
    subslot_bytes: u8,
    data_format: u8,
    uac2_profile: Option<crate::dsd_uac2_profiles::Uac2NativeDsdProfile>,
    max_packet_bytes: u32,
    interval_us: u32,
    feedback_endpoint: Option<u8>,
    feedback_packet_bytes: Option<u16>,
    feedback_interval_us: Option<u32>,
    feedback_refresh_interval_us: Option<u32>,
    feedback_speed: FeedbackBusSpeed,
}

#[cfg(target_os = "android")]
#[derive(Default)]
struct FeedbackTelemetry {
    estimated_rate_millihz: AtomicU64,
    observed_rate_millihz: AtomicU64,
    last_sample_at_us: AtomicU64,
    last_interval_us: AtomicU64,
    max_interval_us: AtomicU64,
    delayed_intervals: AtomicU64,
    sample_count: AtomicU64,
    rejected_samples: AtomicU64,
    /// Monotonic callback-clock timestamp of the last cadence log line.
    last_cadence_log_at_us: AtomicU64,
}

#[cfg(target_os = "android")]
impl FeedbackTelemetry {
    fn record_accepted(
        &self,
        observed_hz: f64,
        estimated_hz: f64,
        expected_interval_us: Option<u32>,
        callback_at_us: u64,
    ) {
        self.observed_rate_millihz.store((observed_hz * 1_000.0).round() as u64, Ordering::Release);
        self.estimated_rate_millihz.store((estimated_hz * 1_000.0).round() as u64, Ordering::Release);
        let previous = self.last_sample_at_us.swap(callback_at_us, Ordering::AcqRel);
        if let Some(interval_us) = crate::usb_feedback::feedback_cadence_interval_us(
            (previous != 0).then_some(previous), callback_at_us,
        ) {
            self.last_interval_us.store(interval_us, Ordering::Release);
            self.max_interval_us.fetch_max(interval_us, Ordering::AcqRel);
            if expected_interval_us.is_some_and(|expected| {
                crate::usb_feedback::feedback_interval_is_delayed(interval_us, expected)
            }) {
                self.delayed_intervals.fetch_add(1, Ordering::Relaxed);
            }
        }
        let count = self.sample_count.fetch_add(1, Ordering::Relaxed) + 1;
        // Cap cadence logs to roughly once per five seconds so long sessions
        // do not flood logcat on high-speed endpoints.
        const CADENCE_LOG_MIN_INTERVAL_US: u64 = 5_000_000;
        let previous_log = self.last_cadence_log_at_us.load(Ordering::Acquire);
        let due = previous_log == 0
            || callback_at_us.saturating_sub(previous_log) >= CADENCE_LOG_MIN_INTERVAL_US;
        if due
            && self
                .last_cadence_log_at_us
                .compare_exchange(previous_log, callback_at_us, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            log_usb_diagnostic(&format!(
                "USB_FEEDBACK_CADENCE samples={} lastIntervalUs={} maxIntervalUs={} delayedIntervals={} expectedIntervalUs={}",
                count,
                self.last_interval_us.load(Ordering::Acquire),
                self.max_interval_us.load(Ordering::Acquire),
                self.delayed_intervals.load(Ordering::Relaxed),
                expected_interval_us.map(u64::from).unwrap_or(0),
            ));
        }
    }

    /// Start a new cadence epoch after the previous clock estimate expires.
    /// Cumulative maxima and delayed counts remain available for diagnostics.
    fn reset_cadence_baseline(&self) {
        self.last_sample_at_us.store(0, Ordering::Release);
        self.last_interval_us.store(0, Ordering::Release);
    }

    fn record_rejected(&self) {
        self.rejected_samples.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> (Option<f64>, Option<f64>, Option<u64>, u64, u64, bool) {
        const FEEDBACK_STALE_AFTER_US: u64 = 500_000;
        let estimated_rate = self.estimated_rate_millihz.load(Ordering::Acquire);
        let observed_rate = self.observed_rate_millihz.load(Ordering::Acquire);
        let last_at = self.last_sample_at_us.load(Ordering::Acquire);
        let age_us = (last_at != 0).then(|| callback_clock_us().saturating_sub(last_at));
        let fresh = age_us.is_some_and(|age| age <= FEEDBACK_STALE_AFTER_US);
        (
            if fresh && estimated_rate > 0 { Some(estimated_rate as f64 / 1_000.0) } else { None },
            if observed_rate > 0 { Some(observed_rate as f64 / 1_000.0) } else { None },
            age_us.map(|age| age / 1_000),
            self.sample_count.load(Ordering::Relaxed),
            self.rejected_samples.load(Ordering::Relaxed),
            !fresh,
        )
    }
}

#[cfg(target_os = "android")]
struct UsbStreamWorker {
    decoder_handle: i64,
    config: StreamConfig,
    stop: Arc<AtomicBool>,
    status: Arc<AtomicI32>,
    played_frames: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
    pause_drained: Arc<AtomicBool>,
    pause_request_generation: Arc<AtomicU64>,
    pause_ack_generation: Arc<AtomicU64>,
    error: Arc<Mutex<String>>,
    feedback_telemetry: Arc<FeedbackTelemetry>,
    thread: JoinHandle<()>,
}

#[cfg(target_os = "android")]
static WORKERS: OnceLock<Mutex<HashMap<i64, UsbStreamWorker>>> = OnceLock::new();
#[cfg(target_os = "android")]
static LIFECYCLE: OnceLock<Mutex<()>> = OnceLock::new();
#[cfg(target_os = "android")]
static UNSAFE_SESSIONS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();
#[cfg(target_os = "android")]
static FAILED_SESSIONS: OnceLock<Mutex<HashSet<i64>>> = OnceLock::new();

#[cfg(target_os = "android")]
fn failed_sessions() -> &'static Mutex<HashSet<i64>> {
    FAILED_SESSIONS.get_or_init(|| Mutex::new(HashSet::new()))
}

#[cfg(target_os = "android")]
fn unsafe_sessions() -> &'static Mutex<HashSet<i64>> {
    UNSAFE_SESSIONS.get_or_init(|| Mutex::new(HashSet::new()))
}

#[cfg(target_os = "android")]
fn workers() -> &'static Mutex<HashMap<i64, UsbStreamWorker>> {
    WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "android")]
fn ensure_session_safe(session: i64) -> Result<(), String> {
    let unsafe_teardown = unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).contains(&session);
    if unsafe_teardown {
        return Err(
            "USB session previously failed to drain outstanding transfers and cannot be restarted; close it while retaining the Android USB connection"
                .into(),
        );
    }
    let previously_failed = failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).contains(&session);
    if !crate::usb_isochronous::session_reuse_allowed(previously_failed, unsafe_teardown) {
        return Err(
            "USB session has entered a terminal stream-failure state; close it and open a new USB session before playback can resume"
                .into(),
        );
    }
    Ok(())
}

#[cfg(target_os = "android")]
fn lifecycle() -> &'static Mutex<()> {
    LIFECYCLE.get_or_init(|| Mutex::new(()))
}

#[cfg(any(target_os = "android", test))]
fn record_terminal_stream_error(error: &Mutex<String>, status: &AtomicI32, message: String) {
    log_usb_diagnostic(&format!("USB_STREAM_ERROR {message}"));
    crate::usb_isochronous::preserve_first_error(
        &mut error.lock().unwrap_or_else(|e| e.into_inner()),
        message,
    );
    // Do not downgrade a terminal unsafe-teardown state or overwrite a
    // completed/stopped state if an asynchronous diagnostic arrives late.
    let _ = status.compare_exchange(0, -1, Ordering::AcqRel, Ordering::Acquire);
}

#[cfg(any(target_os = "android", test))]
fn propagate_pcm_producer_error(
    error: &Mutex<String>,
    status: &AtomicI32,
    producer_error: Option<String>,
) -> bool {
    if status.load(Ordering::Acquire) < 0 {
        return false;
    }
    let Some(message) = producer_error else { return false; };
    record_terminal_stream_error(
        error,
        status,
        format!("USB PCM decoder producer failed: {message}"),
    );
    true
}

#[cfg(any(target_os = "android", test))]
fn libusb_error_name(code: i32) -> &'static str {
    match code {
        -1 => "LIBUSB_ERROR_IO",
        -2 => "LIBUSB_ERROR_INVALID_PARAM",
        -3 => "LIBUSB_ERROR_ACCESS",
        -4 => "LIBUSB_ERROR_NO_DEVICE",
        -5 => "LIBUSB_ERROR_NOT_FOUND",
        -6 => "LIBUSB_ERROR_BUSY",
        -7 => "LIBUSB_ERROR_TIMEOUT",
        -8 => "LIBUSB_ERROR_OVERFLOW",
        -9 => "LIBUSB_ERROR_PIPE",
        -10 => "LIBUSB_ERROR_INTERRUPTED",
        -11 => "LIBUSB_ERROR_NO_MEM",
        -12 => "LIBUSB_ERROR_NOT_SUPPORTED",
        -99 => "LIBUSB_ERROR_OTHER",
        _ => "LIBUSB_ERROR_UNKNOWN",
    }
}

#[cfg(any(target_os = "android", test))]
fn format_submit_error(
    operation: &str,
    code: i32,
    endpoint: u8,
    interface_number: u8,
    sample_rate: u32,
    channels: u8,
    interval_us: u32,
) -> String {
    format!(
        "{operation}: code={code} name={} endpoint=0x{endpoint:02x} interface={interface_number} sampleRateHz={sample_rate} channels={channels} intervalUs={interval_us}",
        libusb_error_name(code),
    )
}

#[cfg(target_os = "android")]
fn set_error(error: &Arc<Mutex<String>>, status: &AtomicI32, message: String) {
    record_terminal_stream_error(error, status, message);
}

#[cfg(target_os = "android")]
fn create_slot(
    session: Arc<crate::usb_libusb::UsbSession>,
    endpoint: u8,
    max_packet_bytes: u32,
) -> Result<TransferSlot, String> {
    let handle = session.handle;
    let buffer_len = (max_packet_bytes as usize)
        .checked_mul(PACKETS_PER_TRANSFER)
        .ok_or("USB transfer buffer size overflow")?;
    if buffer_len > i32::MAX as usize {
        return Err("USB transfer buffer exceeds libusb limits".into());
    }
    let mut buffer = vec![0_u8; buffer_len];
    let signal = Box::new(TransferSignal { completed: AtomicBool::new(false), completed_at_us: AtomicU64::new(0) });
    let transfer = unsafe { libusb1_sys::libusb_alloc_transfer(PACKETS_PER_TRANSFER as i32) };
    if transfer.is_null() {
        return Err("libusb_alloc_transfer returned null".into());
    }
    unsafe {
        libusb1_sys::libusb_fill_iso_transfer(
            transfer,
            handle,
            endpoint,
            buffer.as_mut_ptr(),
            buffer_len as i32,
            PACKETS_PER_TRANSFER as i32,
            transfer_callback,
            (&*signal as *const TransferSignal).cast_mut().cast(),
            0,
        );
    }
    Ok(TransferSlot { transfer, buffer: ManuallyDrop::new(buffer), signal: ManuallyDrop::new(signal), session: ManuallyDrop::new(session), submitted: false, audio_frames: 0, submitted_at: None, fill_duration_us: 0, zero_padded_frames: 0, completion_at_us: None })
}

#[cfg(target_os = "android")]
fn create_feedback_slot(
    session: Arc<crate::usb_libusb::UsbSession>,
    endpoint: u8,
    packet_bytes: u16,
) -> Result<FeedbackSlot, String> {
    let handle = session.handle;
    let mut buffer = vec![0_u8; usize::from(packet_bytes)];
    let signal = Box::new(TransferSignal { completed: AtomicBool::new(false), completed_at_us: AtomicU64::new(0) });
    let transfer = unsafe { libusb1_sys::libusb_alloc_transfer(1) };
    if transfer.is_null() {
        return Err("libusb_alloc_transfer failed for the feedback endpoint".into());
    }
    unsafe {
        libusb1_sys::libusb_fill_iso_transfer(
            transfer, handle, endpoint, buffer.as_mut_ptr(), buffer.len() as i32,
            1, transfer_callback, (&*signal as *const TransferSignal).cast_mut().cast(), 0,
        );
        // libusb_fill_iso_transfer configures the transfer but does not set
        // individual isochronous packet lengths.
        // libusb exposes iso_packet_desc as a C flexible array. Its Rust
        // binding has length zero, so address the allocated trailing element
        // through the base pointer instead of indexing the zero-length field.
        let descriptor = (*transfer).iso_packet_desc.as_mut_ptr();
        (*descriptor).length = u32::from(packet_bytes);
    }
    Ok(FeedbackSlot { transfer, buffer: ManuallyDrop::new(buffer), signal: ManuallyDrop::new(signal), session: ManuallyDrop::new(session), submitted: false, submitted_at: None })
}

#[cfg(target_os = "android")]
fn submit_feedback(slot: &mut FeedbackSlot, config: StreamConfig) -> Result<(), String> {
    slot.signal.completed.store(false, Ordering::Release);
    let result = unsafe { libusb1_sys::libusb_submit_transfer(slot.transfer) };
    if result != 0 {
        return Err(format_submit_error(
            "Unable to submit USB feedback transfer",
            result,
            config.feedback_endpoint.unwrap_or(0),
            slot.session.interface_number,
            config.sample_rate,
            config.channels,
            config.feedback_interval_us.unwrap_or(config.interval_us),
        ));
    }
    slot.submitted = true;
    slot.submitted_at = Some(Instant::now());
    Ok(())
}

#[cfg(target_os = "android")]
fn fill_and_submit(
    slot: &mut TransferSlot,
    config: StreamConfig,
    pcm_queue: &PcmQueue,
    scheduler: &mut PacketFrameScheduler,
    eof: &mut bool,
    feedback_rate_hz: Option<f64>,
) -> Result<bool, String> {
    let frame_bytes = usize::from(config.channels)
        .checked_mul(usize::from(config.subslot_bytes))
        .ok_or("USB PCM frame size overflow")?;
    if frame_bytes == 0 { return Err("USB PCM frame size is zero".into()); }

    let (queued_frames, producer_eof, producer_error) = pcm_queue.occupancy();
    // Record zero as a real low-water mark; omitting empty observations
    // makes pcmQueuedMinFrames hide decoder starvation.
    pcm_queue.record_occupancy(queued_frames);
    if let Some(message) = producer_error {
        return Err(format!("USB PCM decoder producer failed: {message}"));
    }

    // Keep a complete transfer queued before advancing the fractional scheduler.
    // The margin covers fractional packet scheduling and small feedback changes.
    let conservative_packet_frames = usize::try_from(
        crate::usb_feedback::conservative_packet_frame_bound(
            config.sample_rate,
            u64::from(config.interval_us),
        )?
    ).map_err(|_| "USB conservative packet frame bound exceeds platform limits")?;
    let minimum_frames = conservative_packet_frames.saturating_mul(PACKETS_PER_TRANSFER);
    if queued_frames < minimum_frames && !producer_eof {
        pcm_queue.record_starvation();
        return Ok(false);
    }

    let fill_started_at = Instant::now();
    // Keep fractional phase transactional: a failed queue read must not consume
    // packet-scheduler time that was never submitted to the endpoint.
    let mut candidate_scheduler = *scheduler;
    let mut scheduled_packet_frames = [0usize; PACKETS_PER_TRANSFER];
    let mut scheduled_frames = 0usize;
    for (packet_index, packet_frames) in scheduled_packet_frames.iter_mut().enumerate() {
        let frames = candidate_scheduler.next_frames(
            feedback_rate_hz.unwrap_or(f64::from(config.sample_rate)),
            config.interval_us,
        )?;
        *packet_frames = frames;
        scheduled_frames = scheduled_frames.checked_add(frames)
            .ok_or("USB transfer frame count overflow")?;
        let expected = frames.checked_mul(frame_bytes).ok_or("USB packet byte count overflow")?;
        if expected > config.max_packet_bytes as usize {
            return Err(format!(
                "USB packet {packet_index} requires {expected} bytes; endpoint permits {}",
                config.max_packet_bytes
            ));
        }
    }

    let Some(pcm) = pcm_queue.take_frames(scheduled_frames, producer_eof) else {
        pcm_queue.record_starvation();
        return Ok(false);
    };
    if pcm.is_empty() {
        if pcm_queue.is_drained_eof() { *eof = true; }
        return Ok(false);
    }
    if pcm.len() % frame_bytes != 0 {
        return Err("PCM queue returned a partial USB frame".into());
    }
    *scheduler = candidate_scheduler;

    slot.buffer.fill(0);
    let mut source_offset = 0usize;
    let mut buffer_offset = 0usize;
    for (packet_index, frames) in scheduled_packet_frames.iter().copied().enumerate() {
        let expected = frames.checked_mul(frame_bytes).ok_or("USB packet byte count overflow")?;
        let copy_bytes = pcm.len().saturating_sub(source_offset).min(expected);
        if copy_bytes > 0 {
            let source_end = source_offset.checked_add(copy_bytes).ok_or("PCM source offset overflow")?;
            let destination_end = buffer_offset.checked_add(copy_bytes)
                .ok_or("USB packet destination offset overflow")?;
            slot.buffer[buffer_offset..destination_end]
                .copy_from_slice(&pcm[source_offset..source_end]);
            source_offset = source_end;
        }
        let descriptor = unsafe { (*slot.transfer).iso_packet_desc.as_mut_ptr().add(packet_index) };
        unsafe { (*descriptor).length = expected as u32; }
        buffer_offset = buffer_offset.checked_add(expected)
            .ok_or("USB packet buffer offset overflow")?;
    }

    slot.audio_frames = (pcm.len() / frame_bytes) as u64;
    slot.zero_padded_frames = scheduled_frames.saturating_sub(pcm.len() / frame_bytes) as u64;
    slot.fill_duration_us = fill_started_at.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
    *eof = pcm_queue.is_drained_eof();
    slot.signal.completed.store(false, Ordering::Release);
    let result = unsafe { libusb1_sys::libusb_submit_transfer(slot.transfer) };
    if result != 0 {
        return Err(format_submit_error(
            "libusb_submit_transfer failed",
            result,
            config.endpoint,
            slot.session.interface_number,
            config.sample_rate,
            config.channels,
            config.interval_us,
        ));
    }
    slot.submitted = true;
    slot.submitted_at = Some(Instant::now());
    Ok(true)
}

#[cfg(any(target_os = "android", test))]
fn feedback_sample_belongs_to_clock_epoch(
    submitted_at: Option<std::time::Instant>,
    epoch_started_at: Option<std::time::Instant>,
) -> bool {
    match epoch_started_at {
        None => true,
        Some(epoch_started_at) => submitted_at
            .map(|submitted_at| submitted_at >= epoch_started_at)
            .unwrap_or(false),
    }
}

#[cfg(target_os = "android")]
fn transfer_packets_succeeded(slot: &TransferSlot) -> Result<(), String> {
    unsafe {
        let transfer_status = (*slot.transfer).status;
        let descriptors = (*slot.transfer).iso_packet_desc.as_ptr();
        let mut packet_index = 0usize;
        let packets = std::iter::from_fn(|| {
            if packet_index >= PACKETS_PER_TRANSFER {
                return None;
            }
            let descriptor = &*descriptors.add(packet_index);
            packet_index += 1;
            Some(crate::usb_isochronous::IsochronousPacketCompletion {
                status: descriptor.status,
                actual_length: descriptor.actual_length,
                expected_length: descriptor.length,
            })
        });
        crate::usb_isochronous::validate_isochronous_completion_iter(transfer_status, packets)
    }
}

#[cfg(target_os = "android")]
struct WorkerStartupSignal(Option<std::sync::mpsc::SyncSender<Result<(), String>>>);

#[cfg(target_os = "android")]
impl WorkerStartupSignal {
    fn ready(&mut self) {
        if let Some(sender) = self.0.take() { let _ = sender.send(Ok(())); }
    }

    fn failed(&mut self, message: impl Into<String>) {
        if let Some(sender) = self.0.take() { let _ = sender.send(Err(message.into())); }
    }
}

#[cfg(target_os = "android")]
impl Drop for WorkerStartupSignal {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(Err("USB worker exited before startup validation completed".into()));
        }
    }
}

#[cfg(target_os = "android")]
struct WorkerContext {
    session: Arc<crate::usb_libusb::UsbSession>,
    decoder_handle: i64,
    config: StreamConfig,
    stop: Arc<AtomicBool>,
    status: Arc<AtomicI32>,
    played_frames: Arc<AtomicU64>,
    paused: Arc<AtomicBool>,
    pause_drained: Arc<AtomicBool>,
    pause_request_generation: Arc<AtomicU64>,
    pause_ack_generation: Arc<AtomicU64>,
    error: Arc<Mutex<String>>,
    feedback_telemetry: Arc<FeedbackTelemetry>,
    startup_tx: std::sync::mpsc::SyncSender<Result<(), String>>,
}

#[cfg(target_os = "android")]
fn run_worker(context: WorkerContext) {
    let WorkerContext {
        session, decoder_handle, config, stop, status, played_frames, paused,
        pause_drained, pause_request_generation, pause_ack_generation, error,
        feedback_telemetry, startup_tx,
    } = context;
    let mut startup_signal = WorkerStartupSignal(Some(startup_tx));
    // Initialize the monotonic callback clock before any transfer can complete.
    let _ = CALLBACK_CLOCK_ORIGIN.get_or_init(Instant::now);
    let mut performance_hint = crate::performance_hint::WorkerHint::for_current_thread();
    log_usb_diagnostic(&format!(
        "USB_PERFORMANCE_HINT worker=iso-out enabled={}",
        performance_hint.as_ref().map(|hint| hint.is_enabled()).unwrap_or(false)
    ));

    // Validate worker-local control state before allocating or submitting any
    // libusb transfer. A panic after submission could unwind callback-owned
    // buffers while libusb still references them.
    let mut feedback_tracker = match FeedbackRateTracker::new(0.25) {
        Ok(tracker) => tracker,
        Err(message) => {
            startup_signal.failed(format!("Unable to initialize USB feedback tracker: {message}"));
            set_error(&error, &status, format!("Unable to initialize USB feedback tracker: {message}"));
            return;
        }
    };
    let stream_started_at = Instant::now();
    let mut stale_feedback_logged = false;
    let mut feedback_outlier_guard = match FeedbackOutlierGuard::new(3) {
        Ok(guard) => guard,
        Err(message) => {
            startup_signal.failed(format!("Unable to initialize USB feedback outlier guard: {message}"));
            set_error(&error, &status, format!("Unable to initialize USB feedback outlier guard: {message}"));
            return;
        }
    };
    let producer_stop = Arc::new(AtomicBool::new(false));
    let (pcm_queue, producer_thread) = match start_pcm_producer(
        decoder_handle, config, Arc::clone(&producer_stop),
    ) {
        Ok(Some(worker)) => worker,
        Ok(None) => {
            // Stop may arrive while startup waits for the decoder lock.
            // Treat this as an orderly worker stop, not a decoder failure.
            startup_signal.failed("USB worker stopped before the decoder producer was ready");
            status.store(2, Ordering::Release);
            return;
        }
        Err(message) => {
            startup_signal.failed(format!("Unable to start USB PCM decoder producer: {message}"));
            set_error(&error, &status, format!("Unable to start USB PCM decoder producer: {message}"));
            return;
        }
    };
    let ring_size = match transfer_ring_size(config.sample_rate, config.interval_us) {
        Ok(size) => size,
        Err(message) => {
            startup_signal.failed(format!("Unable to size USB transfer ring: {message}"));
            producer_stop.store(true, Ordering::Release);
            let _ = producer_thread.join();
            set_error(&error, &status, format!("Unable to size USB transfer ring: {message}"));
            return;
        }
    };
    log_usb_diagnostic(&format!(
        "USB_TRANSFER_RING slots={} packetsPerTransfer={} bufferedUs={}",
        ring_size, PACKETS_PER_TRANSFER,
        (ring_size as u64) * (PACKETS_PER_TRANSFER as u64) * u64::from(config.interval_us)
    ));
    let mut slots = Vec::with_capacity(ring_size);
    for _ in 0..ring_size {
        match create_slot(Arc::clone(&session), config.endpoint, config.max_packet_bytes) {
            Ok(slot) => slots.push(slot),
            Err(message) => {
                startup_signal.failed(message.clone());
                producer_stop.store(true, Ordering::Release);
                let _ = producer_thread.join();
                set_error(&error, &status, message);
                slots.clear();
                return;
            }
        }
    }

    // Complete all deterministic scheduler sizing before submitting feedback
    // or audio transfers, so a setup error cannot return with live callbacks.
    let recovery_packet_frames = match crate::usb_feedback::conservative_packet_frame_bound(
        config.sample_rate,
        u64::from(config.interval_us),
    ).and_then(|frames| usize::try_from(frames)
        .map_err(|_| String::from("USB recovery packet frame bound exceeds platform limits"))) {
        Ok(frames) => frames,
        Err(message) => {
            startup_signal.failed(format!("Unable to size USB recovery prebuffer: {message}"));
            producer_stop.store(true, Ordering::Release);
            let _ = producer_thread.join();
            set_error(&error, &status, format!("Unable to size USB recovery prebuffer: {message}"));
            return;
        }
    };

    let recovery_prebuffer_frames = recovery_packet_frames
        .saturating_mul(PACKETS_PER_TRANSFER)
        .saturating_mul(2);

    // Do not start the isochronous ring while the decoder/resampler is still
    // priming. Reuse the recovery watermark so startup and underrun recovery
    // have the same reserve, while allowing a short final stream to drain at EOF.
    match wait_for_pcm_prebuffer(
        &pcm_queue,
        recovery_prebuffer_frames,
        &producer_stop,
        Duration::from_secs(2),
    ) {
        Ok(queued_frames) => log_usb_diagnostic(&format!(
            "USB_STARTUP_PREBUFFER_READY queuedFrames={queued_frames} requiredFrames={recovery_prebuffer_frames}"
        )),
        Err(message) => {
            startup_signal.failed(message.clone());
            producer_stop.store(true, Ordering::Release);
            let _ = producer_thread.join();
            set_error(&error, &status, message);
            return;
        }
    }

    let mut feedback_slot = match (config.feedback_endpoint, config.feedback_packet_bytes) {
        (Some(endpoint), Some(packet_bytes)) => match create_feedback_slot(Arc::clone(&session), endpoint, packet_bytes) {
            Ok(mut slot) => {
                if let Err(message) = submit_feedback(&mut slot, config) {
                    startup_signal.failed(message.clone());
                    producer_stop.store(true, Ordering::Release);
                    let _ = producer_thread.join();
                    set_error(&error, &status, message);
                    drop(slot);
                    slots.clear();
                    return;
                }
                Some(slot)
            }
            Err(message) => {
                startup_signal.failed(message.clone());
                producer_stop.store(true, Ordering::Release);
                let _ = producer_thread.join();
                set_error(&error, &status, message);
                slots.clear();
                return;
            }
        },
        _ => None,
    };
    let mut feedback_rate_hz: Option<f64> = None;
    let mut last_feedback_at: Option<Instant> = None;
    let mut feedback_samples = 0u64;
    let mut last_feedback_raw = String::from("none");
    let mut completed_transfers = 0u64;
    let mut completed_frames = 0u64;
    let mut expected_bytes = 0u64;
    let mut actual_bytes = 0u64;
    let mut packet_errors = 0u64;
    let mut transfer_errors = 0u64;
    let mut fill_calls = 0u64;
    let mut fill_total_us = 0u64;
    let mut fill_max_us = 0u64;
    let mut submit_gap_max_us = 0u64;
    let mut last_submit_at: Option<Instant> = None;
    let mut event_loop_max_us = 0u64;
    let mut pending_min = usize::MAX;
    let mut active_slots_min = usize::MAX;
    let mut ring_dry_events = 0u64;
    // Pause increments the request generation and acknowledges it only after
    // all submitted audio transfers have drained. Resume increments it again.
    // Remember the generation at worker start so the first post-resume empty
    // ring is classified as intentional rebuffering, not a playback underrun.
    let mut last_handled_pause_generation = pause_request_generation.load(Ordering::Acquire);
    let mut idle_wait_iterations = 0u64;
    let mut idle_wait_log_count = 0u32;
    let mut callback_dispatch_max_us = 0u64;
    let mut feedback_callback_dispatch_max_us = 0u64;
    let mut feedback_callback_dispatch_total_us = 0u64;
    let mut feedback_callback_dispatch_count = 0u64;
    let mut callback_to_resubmit_max_us = 0u64;
    let mut callback_to_resubmit_total_us = 0u64;
    let mut callback_to_resubmit_count = 0u64;
    let mut zero_padded_frames = 0u64;
    let mut last_diagnostic_at = Instant::now();
    let mut feedback_cancelling = false;
    let mut feedback_reacquisition = FeedbackReacquisitionState::default();
    // Feedback transfers submitted before a stale-clock transition belong to
    // the expired epoch even if their callbacks arrive after the audio ring drains.
    let mut feedback_fresh_epoch_started_at: Option<Instant> = None;
    let mut packet_scheduler = PacketFrameScheduler::default();
    let mut underrun_recovery = crate::usb_isochronous::PcmUnderrunRecovery::default();
    let mut eof = false;
    if feedback_reacquisition.audio_submission_allowed()
        && crate::usb_feedback::audio_clock_is_ready_with_lock(
                feedback_slot.is_some(),
                feedback_rate_hz,
                feedback_tracker.is_locked(REQUIRED_STABLE_FEEDBACK_SAMPLES),
            )
    {
        for slot in &mut slots {
            if eof || paused.load(Ordering::Acquire) { break; }
            match fill_and_submit(slot, config, &pcm_queue, &mut packet_scheduler, &mut eof, feedback_rate_hz) {
                Ok(true) => feedback_reacquisition.audio_submission_started(),
                Ok(false) => break,
                Err(message) => { set_error(&error, &status, message); break; }
            }
            fill_calls = fill_calls.saturating_add(1);
            fill_total_us = fill_total_us.saturating_add(slot.fill_duration_us);
            fill_max_us = fill_max_us.max(slot.fill_duration_us);
            zero_padded_frames = zero_padded_frames.saturating_add(slot.zero_padded_frames);
            let submitted_at = Instant::now();
            if let Some(previous) = last_submit_at {
                submit_gap_max_us = submit_gap_max_us.max(previous.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
            }
            last_submit_at = Some(submitted_at);
        }
    }

    if status.load(Ordering::Acquire) < 0 {
        let message = error.lock().unwrap_or_else(|e| e.into_inner()).clone();
        startup_signal.failed(if message.is_empty() {
            "USB worker failed while preparing its initial isochronous transfer ring".into()
        } else {
            message
        });
        // Do not return here: earlier slots or the feedback endpoint may
        // already be submitted. The normal worker loop must cancel and drain
        // every callback-owned transfer before the thread exits.
    } else {
        startup_signal.ready();
    }

    let mut cancelling = false;
    let mut drain_started_at: Option<Instant> = None;
    let mut unsafe_to_free = false;
    loop {
        let work_cycle_started = Instant::now();
        let (_, _, producer_error) = pcm_queue.occupancy();
        propagate_pcm_producer_error(&error, &status, producer_error);
        if let Some(started_at) = drain_started_at {
            let callbacks_observed = crate::usb_isochronous::all_transfer_callbacks_observed(
                slots.iter().map(|slot| slot.submitted),
                feedback_slot.as_ref().map(|slot| slot.submitted).unwrap_or(false),
            );
            match crate::usb_isochronous::transfer_drain_state(
                callbacks_observed,
                started_at.elapsed(),
                TRANSFER_DRAIN_TIMEOUT,
            ) {
                crate::usb_isochronous::TransferDrainState::Draining
                | crate::usb_isochronous::TransferDrainState::Drained => {}
                crate::usb_isochronous::TransferDrainState::TimedOutRetain => {
                    set_error(&error, &status, "Timed out draining cancelled USB transfers; retaining transfer buffers and libusb session to prevent use-after-free".into());
                    // Distinct terminal state: this session must not be reused for seek/restart.
                    // Dropping submitted slots below invokes their retention guard.
                    status.store(-2, Ordering::Release);
                    unsafe_to_free = true;
                    break;
                }
            }
        }
        if status.load(Ordering::Acquire) < 0 {
            feedback_reacquisition.fail();
        }
        if !cancelling {
            let audio_timed_out = slots.iter().any(|slot| {
                slot.submitted_at.map(|submitted| submitted.elapsed() > TRANSFER_COMPLETION_TIMEOUT).unwrap_or(false)
            });
            // Transfer completion follows endpoint polling cadence. UAC1's
            // bRefresh controls how often the feedback value is refreshed,
            // not how often the host polls the synch endpoint.
            let feedback_timeout = config.feedback_interval_us
                .map(crate::usb_feedback::feedback_completion_timeout)
                .unwrap_or(TRANSFER_COMPLETION_TIMEOUT);
            let feedback_timed_out = feedback_slot.as_ref().map(|slot| {
                slot.submitted && slot.submitted_at
                    .map(|submitted| submitted.elapsed() > feedback_timeout)
                    .unwrap_or(false)
            }).unwrap_or(false);
            if audio_timed_out {
                set_error(&error, &status, "USB isochronous OUT transfer timed out".into());
            } else if feedback_timed_out {
                set_error(&error, &status, "USB explicit feedback transfer timed out".into());
            }
            let clock_stale = feedback_rate_hz.is_some()
                && crate::usb_feedback::feedback_clock_is_stale(
                    last_feedback_at.map(|received| received.elapsed()),
                    config.feedback_refresh_interval_us
                        .map(crate::usb_feedback::feedback_clock_stale_timeout)
                        .unwrap_or(FEEDBACK_CLOCK_STALE_TIMEOUT),
                );
            if feedback_reacquisition.begin_if_stale(clock_stale) {
                feedback_fresh_epoch_started_at = None;
                // Do not use the expired estimate while the already-submitted
                // audio ring drains. The feedback IN transfer remains active.
                feedback_rate_hz = None;
                last_feedback_at = None;
                feedback_tracker.reset();
                feedback_telemetry.reset_cadence_baseline();
                feedback_outlier_guard.record_accepted();
                log_usb_diagnostic("USB_FEEDBACK_REACQUIRE phase=quiescing reason=clock_stale");
            }
        }
        if (stop.load(Ordering::Acquire) || status.load(Ordering::Acquire) < 0) && !cancelling {
            cancelling = true;
            producer_stop.store(true, Ordering::Release);
            drain_started_at = Some(Instant::now());
            for (index, slot) in slots.iter().enumerate() {
                if slot.submitted {
                    let result = unsafe { libusb1_sys::libusb_cancel_transfer(slot.transfer) };
                    // NOT_FOUND means libusb has already removed the transfer
                    // from its active set; its completion callback still owns
                    // the slot until the worker observes that callback.
                    if let Some(code) = crate::usb_isochronous::cancellation_request_error(result) {
                        set_error(
                            &error,
                            &status,
                            format!("Unable to cancel USB audio transfer {index}: libusb error {code}; waiting for callback before teardown"),
                        );
                    }
                }
            }
            if let Some(feedback) = feedback_slot.as_mut() {
                if feedback.submitted {
                    let result = unsafe { libusb1_sys::libusb_cancel_transfer(feedback.transfer) };
                    if let Some(code) = crate::usb_isochronous::cancellation_request_error(result) {
                        set_error(
                            &error,
                            &status,
                            format!("Unable to cancel USB feedback transfer: libusb error {code}; waiting for callback before teardown"),
                        );
                    }
                }
                feedback_cancelling = true;
            }
        }
        if eof && crate::usb_isochronous::all_transfer_callbacks_observed(
            slots.iter().map(|slot| slot.submitted),
            false,
        ) {
            if let Some(feedback) = feedback_slot.as_mut() {
                if feedback.submitted && !feedback_cancelling {
                    let result = unsafe { libusb1_sys::libusb_cancel_transfer(feedback.transfer) };
                    if let Some(code) = crate::usb_isochronous::cancellation_request_error(result) {
                        set_error(
                            &error,
                            &status,
                            format!("Unable to cancel completed-stream feedback transfer: libusb error {code}; waiting for callback before teardown"),
                        );
                    }
                    feedback_cancelling = true;
                }
            }
        }
        let active_before_refill = slots.iter().filter(|slot| slot.submitted).count();
        active_slots_min = active_slots_min.min(active_before_refill);
        // A deliberate Pause drains the transfer ring. On the first cycle after
        // Resume, rebuild the PCM reserve but do not count that expected empty ring
        // as an underrun or an audible transport gap.
        let pause_generation = pause_request_generation.load(Ordering::Acquire);
        let paused_now = paused.load(Ordering::Acquire);
        let resume_generation_changed = !paused_now
            && pause_generation != last_handled_pause_generation;
        if resume_generation_changed {
            last_handled_pause_generation = pause_generation;
        }
        let recovery_transition_allowed = crate::usb_isochronous::recovery_transition_allowed(
            cancelling,
            stop.load(Ordering::Acquire),
            status.load(Ordering::Acquire) < 0,
        );
        if recovery_transition_allowed && crate::usb_isochronous::should_begin_resume_rebuffering(
            active_before_refill,
            completed_transfers,
            eof,
            paused_now,
            resume_generation_changed,
        ) {
            if underrun_recovery.begin_rebuffering() {
                log_usb_diagnostic(&format!(
                    "USB_RESUME_REBUFFER completedTransfers={} queuedFrames={} recoveryWatermarkFrames={}",
                    completed_transfers,
                    pcm_queue.occupancy().0,
                    recovery_prebuffer_frames
                ));
            }
        } else if recovery_transition_allowed
            && crate::usb_isochronous::should_begin_pcm_underrun_recovery(
                active_before_refill,
                completed_transfers,
                eof,
                paused_now,
            )
            && underrun_recovery.begin_rebuffering()
        {
            ring_dry_events = ring_dry_events.saturating_add(1);
            log_usb_diagnostic(&format!(
                "USB_RING_DRY event={} completedTransfers={} sinceLastSubmitUs={} recoveryWatermarkFrames={}",
                ring_dry_events, completed_transfers,
                last_submit_at.map(|t| t.elapsed().as_micros()).unwrap_or(0),
                recovery_prebuffer_frames
            ));
        }
        let (queued_for_recovery, producer_eof_for_recovery, _) = pcm_queue.occupancy();
        if producer_eof_for_recovery {
            underrun_recovery.allow_eof_drain();
        } else if underrun_recovery.is_rebuffering()
            && underrun_recovery.try_resume(queued_for_recovery, recovery_prebuffer_frames)
        {
            log_usb_diagnostic(&format!(
                "USB_UNDERRUN_RECOVERY phase=running queuedFrames={} watermarkFrames={}",
                queued_for_recovery, recovery_prebuffer_frames
            ));
        }
        if feedback_reacquisition.audio_submission_allowed()
            && crate::usb_isochronous::audio_submission_allowed_with_recovery(
                underrun_recovery.is_rebuffering(),
                paused.load(Ordering::Acquire),
                cancelling,
                eof,
                stop.load(Ordering::Acquire),
                status.load(Ordering::Acquire) < 0,
            )
            && crate::usb_feedback::audio_clock_is_ready_with_lock(
                feedback_slot.is_some(),
                feedback_rate_hz,
                feedback_tracker.is_locked(REQUIRED_STABLE_FEEDBACK_SAMPLES),
            )
        {
            for slot in &mut slots {
                if !crate::usb_isochronous::audio_submission_allowed(
                    paused.load(Ordering::Acquire),
                    cancelling,
                    eof,
                    stop.load(Ordering::Acquire),
                    status.load(Ordering::Acquire) < 0,
                ) {
                    break;
                }
                if !slot.submitted {
                    match fill_and_submit(slot, config, &pcm_queue, &mut packet_scheduler, &mut eof, feedback_rate_hz) {
                        Ok(true) => feedback_reacquisition.audio_submission_started(),
                        Ok(false) => break,
                        Err(message) => { set_error(&error, &status, message); break; }
                    }
                    if let Some(completed_at_us) = slot.completion_at_us.take() {
                        let elapsed_us = callback_clock_us().saturating_sub(completed_at_us);
                        callback_to_resubmit_max_us = callback_to_resubmit_max_us.max(elapsed_us);
                        callback_to_resubmit_total_us = callback_to_resubmit_total_us.saturating_add(elapsed_us);
                        callback_to_resubmit_count = callback_to_resubmit_count.saturating_add(1);
                    }
                    fill_calls = fill_calls.saturating_add(1);
                    fill_total_us = fill_total_us.saturating_add(slot.fill_duration_us);
                    fill_max_us = fill_max_us.max(slot.fill_duration_us);
                    zero_padded_frames = zero_padded_frames.saturating_add(slot.zero_padded_frames);
                    let submitted_at = Instant::now();
                    if let Some(previous) = last_submit_at {
                        submit_gap_max_us = submit_gap_max_us.max(previous.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
                    }
                    last_submit_at = Some(submitted_at);
                    if eof { break; }
                }
            }
        }
        let audio_pending = slots.iter().any(|slot| slot.submitted);
        // Require a stable generation around the paused flag before acknowledging.
        let generation_before = pause_request_generation.load(Ordering::Acquire);
        let paused_now = paused.load(Ordering::Acquire);
        let generation_after = pause_request_generation.load(Ordering::Acquire);
        let drained = crate::usb_isochronous::pause_is_drained(paused_now, audio_pending);
        pause_drained.store(drained, Ordering::Release);
        if drained && generation_before == generation_after {
            // Exclude the intentional pause interval from callback-to-resubmit
            // and submit-gap latency metrics. All audio callbacks have drained,
            // so their completion timestamps cannot be used for a later resume.
            if pause_ack_generation.load(Ordering::Acquire) != generation_after {
                last_submit_at = None;
                for slot in &mut slots {
                    slot.completion_at_us = None;
                }
            }
            pause_ack_generation.store(generation_after, Ordering::Release);
        }
        let feedback_pending = feedback_slot.as_ref().map(|slot| slot.submitted).unwrap_or(false);
        let all_callbacks_observed = crate::usb_isochronous::all_transfer_callbacks_observed(
            slots.iter().map(|slot| slot.submitted),
            feedback_pending,
        );
        if all_callbacks_observed {
            if cancelling || eof || status.load(Ordering::Acquire) < 0 { break; }
            // No transfer is in flight and the stream has not ended. Record the PCM queue
            // state so a worker waiting for data that never arrives can be identified.
            idle_wait_iterations = idle_wait_iterations.saturating_add(1);
            if idle_wait_log_count < 10 && idle_wait_iterations % 1_000 == 1 {
                idle_wait_log_count += 1;
                let (queued_frames, producer_eof, producer_error) = pcm_queue.occupancy();
                log_usb_diagnostic(&format!(
                    "USB_STREAM_IDLE_WAIT paused={} queuedFrames={} producerEof={} producerError={} completedTransfers={}",
                    paused.load(Ordering::Acquire), queued_frames, producer_eof,
                    producer_error.as_deref().unwrap_or("none"), completed_transfers
                ));
            }
            thread::sleep(Duration::from_millis(1));
            if let Some(hint) = performance_hint.as_mut() {
                hint.report(work_cycle_started.elapsed());
            }
            continue;
        }
        let timeout = libc::timeval { tv_sec: 0, tv_usec: 10_000 };
        let event_started_at = Instant::now();
        let event_result = unsafe { libusb1_sys::libusb_handle_events_timeout_completed(session.context, &timeout, std::ptr::null_mut()) };
        event_loop_max_us = event_loop_max_us.max(event_started_at.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
        match crate::usb_isochronous::event_loop_action(event_result) {
            crate::usb_isochronous::EventLoopAction::Continue => {}
            crate::usb_isochronous::EventLoopAction::RetryInterrupted => {
                // INTERRUPTED is retryable, but repeated signals must not turn
                // the event loop into a busy spin while transfers remain active.
                thread::sleep(Duration::from_millis(1));
            }
            crate::usb_isochronous::EventLoopAction::Fail => {
                set_error(&error, &status, crate::usb_isochronous::event_error_message(event_result));
                // Still inspect completion signals after the event error: a
                // callback may have completed before libusb returned. The
                // next iteration cancels and drains every outstanding transfer.
                thread::sleep(Duration::from_millis(1));
            }
        }
        if let Some(feedback) = feedback_slot.as_mut() {
            if feedback.submitted && feedback.signal.completed.swap(false, Ordering::AcqRel) {
                let feedback_submitted_at = feedback.submitted_at.take();
                feedback.submitted = false;
                let feedback_callback_at_us = feedback.signal.completed_at_us.load(Ordering::Acquire);
                if let Some(feedback_dispatch_us) = crate::usb_feedback::feedback_callback_dispatch_latency_us(
                    feedback_callback_at_us,
                    callback_clock_us(),
                ) {
                    feedback_callback_dispatch_max_us = feedback_callback_dispatch_max_us.max(feedback_dispatch_us);
                    feedback_callback_dispatch_total_us = feedback_callback_dispatch_total_us.saturating_add(feedback_dispatch_us);
                    feedback_callback_dispatch_count = feedback_callback_dispatch_count.saturating_add(1);
                }
                if !cancelling && !feedback_cancelling {
                    let transfer_status = unsafe { (*feedback.transfer).status };
                    let descriptor = unsafe { &*(*feedback.transfer).iso_packet_desc.as_ptr() };
                    if let Err(message) = crate::usb_feedback::validate_feedback_completion(
                        transfer_status,
                        descriptor.status,
                        descriptor.actual_length,
                        feedback.buffer.len() as u32,
                    ) {
                        // Before the feedback clock locks, keep the IN endpoint
                        // alive and continue priming OUT at the nominal rate.
                        // A hard failure after lock remains terminal.
                        if feedback_tracker.is_locked(REQUIRED_STABLE_FEEDBACK_SAMPLES) {
                            set_error(&error, &status, message);
                        } else {
                            feedback_telemetry.record_rejected();
                            log_usb_diagnostic(&format!(
                                "USB_FEEDBACK_ACQUIRE_RETRY reason={message}"
                            ));
                        }
                    } else {
                        match crate::usb_feedback::decode_feedback_rate_hz(&feedback.buffer, config.feedback_speed) {
                            Ok(measured) => {
                                feedback_samples = feedback_samples.saturating_add(1);
                                last_feedback_raw = feedback.buffer.iter()
                                    .map(|byte| format!("{byte:02x}"))
                                    .collect::<String>();
                                if let Err(message) = crate::usb_feedback::validate_feedback_rate_hz(config.sample_rate, measured) {
                                    feedback_telemetry.record_rejected();
                                    if crate::usb_feedback::out_of_range_feedback_is_tolerated(
                                        feedback_tracker.is_locked(REQUIRED_STABLE_FEEDBACK_SAMPLES),
                                        stream_started_at.elapsed(),
                                    ) {
                                        // Stale value from the previous stream. Keep
                                        // priming at the nominal rate until the DAC
                                        // measures the new clock.
                                        if !stale_feedback_logged {
                                            stale_feedback_logged = true;
                                            log_usb_diagnostic(&format!(
                                                "USB_FEEDBACK_ACQUIRE_RETRY reason={message}"
                                            ));
                                        }
                                    } else {
                                        set_error(&error, &status, message);
                                    }
                                } else if !feedback_sample_belongs_to_clock_epoch(
                                    feedback_submitted_at,
                                    feedback_fresh_epoch_started_at,
                                ) {
                                    // This transfer was armed before the stale-clock
                                    // transition. Its callback can arrive after the old
                                    // audio ring drains, but it is still an old-epoch
                                    // measurement and must not seed the reacquired clock.
                                    feedback_telemetry.record_rejected();
                                } else if feedback_reacquisition.ignores_feedback_for_estimation() {
                                    // Keep the feedback endpoint alive while old
                                    // audio transfers drain, but do not seed the
                                    // new clock epoch until the ring is empty.
                                    feedback_telemetry.record_rejected();
                                } else {
                                    match feedback_tracker.update_checked(measured, 0.02) {
                                        Ok(Some(estimate)) => {
                                            feedback_rate_hz = Some(estimate);
                                            last_feedback_at = Some(Instant::now());
                                            feedback_telemetry.record_accepted(measured, estimate, config.feedback_interval_us, feedback_callback_at_us);
                                            feedback_outlier_guard.record_accepted();
                                            if feedback_reacquisition == FeedbackReacquisitionState::AwaitingFreshFeedback
                                                && feedback_tracker.is_locked(REQUIRED_STABLE_FEEDBACK_SAMPLES)
                                            {
                                                feedback_reacquisition.fresh_sample_accepted();
                                                log_usb_diagnostic(&format!(
                                                    "USB_FEEDBACK_REACQUIRE phase=repriming stableSamples={} freshRateHz={estimate:.3}",
                                                    feedback_tracker.consecutive_stable_samples()
                                                ));
                                            }
                                        }
                                        Ok(None) => {
                                            feedback_telemetry.record_rejected();
                                            if crate::usb_feedback::within_feedback_acquisition_grace(stream_started_at.elapsed()) {
                                                // The estimator may have been seeded by a
                                                // stale sample from the previous stream.
                                                // Re-seed it from the next sample and keep
                                                // sizing packets at the nominal rate.
                                                feedback_tracker.reset();
                                                feedback_rate_hz = None;
                                                feedback_outlier_guard.record_accepted();
                                            } else if feedback_outlier_guard.record_outlier() {
                                                set_error(&error, &status, "USB feedback clock produced repeated abrupt rate changes".into());
                                            }
                                        }
                                        Err(message) => set_error(&error, &status, message),
                                    }
                                }
                            }
                            Err(message) => {
                                feedback_telemetry.record_rejected();
                                set_error(&error, &status, message);
                            }
                        }
                    }
                    if crate::usb_feedback::feedback_transfer_should_resubmit(
                        cancelling,
                        feedback_cancelling,
                        eof,
                        status.load(Ordering::Acquire),
                    ) {
                        if let Err(message) = submit_feedback(feedback, config) {
                            set_error(&error, &status, message);
                        }
                    }
                }
            }
        }
        let slots_len = slots.len();
        for (slot_index, slot) in slots.iter_mut().enumerate() {
            if !slot.submitted || !slot.signal.completed.swap(false, Ordering::AcqRel) { continue; }
            slot.submitted = false;
            slot.submitted_at = None;
            let completed_at_us = slot.signal.completed_at_us.load(Ordering::Acquire);
            let observed_at_us = callback_clock_us();
            callback_dispatch_max_us = callback_dispatch_max_us.max(observed_at_us.saturating_sub(completed_at_us));
            slot.completion_at_us = Some(completed_at_us);
            if !cancelling {
                let (transfer_expected, transfer_actual, transfer_packet_errors, transfer_status) =
                    transfer_packet_metrics(slot);
                completed_transfers = completed_transfers.saturating_add(1);
                completed_frames = completed_frames.saturating_add(slot.audio_frames);
                expected_bytes = expected_bytes.saturating_add(transfer_expected);
                actual_bytes = actual_bytes.saturating_add(transfer_actual);
                packet_errors = packet_errors.saturating_add(u64::from(transfer_packet_errors));
                if transfer_status_failed(transfer_status) {
                    transfer_errors = transfer_errors.saturating_add(1);
                }
                if let Err(message) = transfer_packets_succeeded(slot) {
                    log_usb_diagnostic(&format!(
                        "TRANSFER_INVALID endpoint=0x{:02x} transferStatus={} packetErrors={} expectedBytes={} actualBytes={}",
                        config.endpoint, transfer_status, transfer_packet_errors,
                        transfer_expected, transfer_actual
                    ));
                    log_usb_diagnostic(&format!(
                        "USB_TRANSFER_INVALID_DETAIL slot={} ringSize={} completedTransfers={} audioFrames={} packets(length/actual/status)={}",
                        slot_index, slots_len, completed_transfers, slot.audio_frames,
                        describe_transfer_packets(slot)
                    ));
                    set_error(&error, &status, message);
                    continue;
                }
                played_frames.fetch_add(slot.audio_frames, Ordering::AcqRel);
            }
        }
        let pending_now = slots.iter().filter(|slot| slot.submitted).count();
        if pending_now == 0 && feedback_reacquisition == FeedbackReacquisitionState::Quiescing {
            // All packets submitted with the expired clock have completed.
            // Reset fractional phase before accepting the next feedback sample.
            packet_scheduler.reset();
            feedback_reacquisition.audio_ring_drained();
            // Feedback transfers armed while the old ring was draining may
            // still report the previous DAC clock. Only transfers submitted
            // after this boundary may seed the reacquired clock estimate.
            feedback_fresh_epoch_started_at = Some(Instant::now());
            log_usb_diagnostic("USB_FEEDBACK_REACQUIRE phase=awaiting_fresh_feedback audioRing=drained");
        }
        pending_min = pending_min.min(pending_now);
        active_slots_min = active_slots_min.min(pending_now);
        if last_diagnostic_at.elapsed() >= Duration::from_secs(5) {
            let (decoder_read_calls, decoder_read_avg_us, decoder_read_max_us,
                pcm_starvation_count, pcm_queued_min_frames) = pcm_queue.metrics();
            log_usb_diagnostic(&format!(
                "TRANSFER_SUMMARY endpoint=0x{:02x} sampleRate={} channels={} intervalUs={} maxPacketBytes={} busSpeed={:?} completedTransfers={} completedFrames={} expectedBytes={} actualBytes={} transferErrors={} packetErrors={} feedbackSamples={} feedbackRaw={} feedbackRateHz={} playedFrames={} fillCalls={} fillAvgUs={} fillMaxUs={} submitGapMaxUs={} pendingMin={} activeSlotsMin={} callbackDispatchMaxUs={} feedbackCallbackDispatchAvgUs={} feedbackCallbackDispatchMaxUs={} feedbackCallbackDispatchCount={} callbackToResubmitAvgUs={} callbackToResubmitMaxUs={} callbackToResubmitCount={} zeroPaddedFrames={} eventLoopMaxUs={} decoderReadCalls={} decoderReadAvgUs={} decoderReadMaxUs={} pcmQueueWaits={} pcmQueuedMinFrames={} ringDryEvents={}",
                config.endpoint, config.sample_rate, config.channels, config.interval_us,
                config.max_packet_bytes, config.feedback_speed, completed_transfers,
                completed_frames, expected_bytes, actual_bytes, transfer_errors, packet_errors,
                feedback_samples, last_feedback_raw,
                feedback_rate_hz.map(|rate| format!("{rate:.3}")).unwrap_or_else(|| "none".into()),
                played_frames.load(Ordering::Acquire),
                fill_calls,
                fill_total_us.checked_div(fill_calls).unwrap_or(0),
                fill_max_us,
                submit_gap_max_us,
                if pending_min == usize::MAX { 0 } else { pending_min },
                if active_slots_min == usize::MAX { 0 } else { active_slots_min },
                callback_dispatch_max_us,
                feedback_callback_dispatch_total_us.checked_div(feedback_callback_dispatch_count).unwrap_or(0),
                feedback_callback_dispatch_max_us,
                feedback_callback_dispatch_count,
                callback_to_resubmit_total_us.checked_div(callback_to_resubmit_count).unwrap_or(0),
                callback_to_resubmit_max_us,
                callback_to_resubmit_count,
                zero_padded_frames,
                event_loop_max_us,
                decoder_read_calls, decoder_read_avg_us, decoder_read_max_us,
                pcm_starvation_count, pcm_queued_min_frames, ring_dry_events
            ));
            last_diagnostic_at = Instant::now();
        }
        if let Some(hint) = performance_hint.as_mut() {
            hint.report(work_cycle_started.elapsed());
        }
    }

    producer_stop.store(true, Ordering::Release);
    if producer_thread.join().is_err() {
        set_error(&error, &status, "USB PCM decoder producer thread panicked".into());
    }

    if unsafe_to_free {
        // A callback may still dereference user_data and the transfer buffer.
        // Leak only outstanding slots and retain the session/context; safety is
        // preferred over reclaiming resources after a broken libusb event loop.
        if let Some(feedback) = feedback_slot {
            if feedback.submitted {
                // The Drop guard intentionally retains the submitted transfer and
                // every allocation that its callback may still access.
                std::mem::forget(feedback);
            } else {
                drop(feedback);
            }
        }
        for slot in slots {
            if slot.submitted {
                // Submitted slots are retained by the Drop guard's ownership policy.
                std::mem::forget(slot);
            } else {
                drop(slot);
            }
        }
        std::mem::forget(session);
        return;
    }
    // TransferSlot and FeedbackSlot own their libusb allocations. Their Drop
    // implementations free only unsubmitted transfers and retain submitted ones.
    drop(feedback_slot);
    drop(slots);
    let terminal_error = error.lock().unwrap_or_else(|e| e.into_inner()).clone();
    log_usb_diagnostic(&format!(
        "USB_STREAM_END eof={} stopRequested={} status={} completedTransfers={} playedFrames={} error={}",
        eof, stop.load(Ordering::Acquire), status.load(Ordering::Acquire),
        completed_transfers, played_frames.load(Ordering::Acquire),
        if terminal_error.is_empty() { "none" } else { terminal_error.as_str() }
    ));
    if status.load(Ordering::Acquire) >= 0 {
        status.store(if stop.load(Ordering::Acquire) { 2 } else { 1 }, Ordering::Release);
    }
}

#[cfg(target_os = "android")]
fn stop_worker_locked(session: i64) -> Result<(), String> {
    let worker = workers().lock().unwrap_or_else(|e| e.into_inner()).remove(&session);
    if let Some(worker) = worker {
        worker.stop.store(true, Ordering::Release);

        // Joining directly can block forever if the worker is stuck outside
        // libusb's bounded event loop (for example while producing a decoder
        // chunk). Bound the caller's wait as well as the transfer-drain wait.
        let join_deadline = Instant::now() + WORKER_JOIN_TIMEOUT;
        while !worker.thread.is_finished() && Instant::now() < join_deadline {
            thread::sleep(Duration::from_millis(1));
        }
        if !worker.thread.is_finished() {
            failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            // Dropping this JoinHandle detaches the still-running worker. Keep
            // the registry session and Java fd alive permanently: that worker
            // may still access the libusb context or device handle.
            if crate::usb_isochronous::session_connection_must_be_retained(
                true, false, false, false,
            ) {
                unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            }
            return Err(
                "USB stream worker did not stop before the bounded join deadline; retaining the Android USB connection to prevent use-after-free"
                    .into(),
            );
        }

        let worker_panicked = worker.thread.join().is_err();
        let worker_status = worker.status.load(Ordering::Acquire);
        let drain_timed_out = worker_status == -2;
        if crate::usb_isochronous::worker_status_is_failed(worker_status) || worker_panicked {
            // A terminal stream failure is recoverable only by closing this
            // fully drained session and opening a new session identity.
            failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
        }
        if crate::usb_isochronous::session_connection_must_be_retained(
            false, worker_panicked, drain_timed_out, false,
        ) {
            let message = crate::usb_isochronous::worker_teardown_error(
                worker_panicked,
                drain_timed_out,
            ).unwrap_or("USB worker ownership is uncertain; retain the Android USB connection");
            // A panic or incomplete cancellation drain leaves native ownership
            // uncertain. Keep the registry session and Java fd alive.
            unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            return Err(message.into());
        }
    }
    Ok(())
}

#[cfg(target_os = "android")]
pub(super) fn bus_speed(session_handle: i64) -> i32 {
    // Serialize the handle query with close so the Java-owned fd cannot be
    // released while libusb is resolving the device speed.
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    let Some(session) = crate::usb_libusb::session_ref(session_handle) else {
        return 0;
    };
    unsafe {
        let device = libusb1_sys::libusb_get_device(session.handle);
        if device.is_null() { 0 } else { libusb1_sys::libusb_get_device_speed(device) }
    }
}

#[cfg(target_os = "android")]
pub(super) fn stop_session(session: i64) -> Result<(), String> {
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    stop_worker_locked(session)
}

/// Stop the worker and remove the session while holding the same lifecycle
/// gate used by start/seek. This closes the lookup-vs-close race.
#[cfg(target_os = "android")]
pub(super) fn close_session(session: i64) -> Result<(), String> {
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    stop_worker_locked(session)?;
    let previously_unsafe = unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).contains(&session);
    if crate::usb_isochronous::session_connection_must_be_retained(
        false, false, false, previously_unsafe,
    ) {
        return Err("USB session has outstanding transfers that could not be drained; retain the Android USB connection".into());
    }
    crate::usb_libusb::remove_session(session);
    failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).remove(&session);
    Ok(())
}

// The timed-out handle is consumed by Android startup cleanup; host unit tests
// only assert the timeout state because that Android-only cleanup path is cfg-gated.
#[cfg_attr(test, allow(dead_code))]
#[cfg(any(target_os = "android", test))]
enum WorkerJoinOutcome {
    Joined,
    Panicked,
    TimedOut(JoinHandle<()>),
}

#[cfg(any(target_os = "android", test))]
fn join_worker_with_timeout(worker: JoinHandle<()>, timeout: Duration) -> WorkerJoinOutcome {
    let deadline = Instant::now() + timeout;
    while !worker.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    if !worker.is_finished() {
        WorkerJoinOutcome::TimedOut(worker)
    } else if worker.join().is_err() {
        WorkerJoinOutcome::Panicked
    } else {
        WorkerJoinOutcome::Joined
    }
}

#[cfg(target_os = "android")]
fn abort_startup_worker(
    session: i64,
    stop: &AtomicBool,
    worker: JoinHandle<()>,
    startup_error: String,
) -> String {
    stop.store(true, Ordering::Release);
    match join_worker_with_timeout(worker, WORKER_JOIN_TIMEOUT) {
        WorkerJoinOutcome::Joined => startup_error,
        WorkerJoinOutcome::Panicked => {
            failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            format!(
                "{startup_error}; USB worker panicked during startup cleanup, retaining the Android USB connection"
            )
        }
        WorkerJoinOutcome::TimedOut(worker) => {
            // Detach only after making the session permanently non-reusable.
            // The worker still owns its Arc<UsbSession>; keep the registry and
            // Java-owned fd alive because it may still reference libusb state.
            drop(worker);
            failed_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            unsafe_sessions().lock().unwrap_or_else(|e| e.into_inner()).insert(session);
            format!(
                "{startup_error}; USB worker did not stop before the bounded startup-cleanup deadline, retaining the Android USB connection"
            )
        }
    }
}

#[cfg(target_os = "android")]
fn spawn_worker(
    session_handle: i64,
    session: Arc<crate::usb_libusb::UsbSession>,
    decoder_handle: i64,
    config: StreamConfig,
    initially_paused: bool,
    initial_position_frames: u64,
) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    let status = Arc::new(AtomicI32::new(0));
    let played_frames = Arc::new(AtomicU64::new(initial_position_frames));
    let paused = Arc::new(AtomicBool::new(initially_paused));
    let pause_drained = Arc::new(AtomicBool::new(initially_paused));
    let initial_pause_generation = if initially_paused { 1 } else { 0 };
    let pause_request_generation = Arc::new(AtomicU64::new(initial_pause_generation));
    let pause_ack_generation = Arc::new(AtomicU64::new(initial_pause_generation));
    let error = Arc::new(Mutex::new(String::new()));
    let thread_stop = Arc::clone(&stop);
    let thread_status = Arc::clone(&status);
    let thread_played_frames = Arc::clone(&played_frames);
    let thread_paused = Arc::clone(&paused);
    let thread_pause_drained = Arc::clone(&pause_drained);
    let thread_pause_request_generation = Arc::clone(&pause_request_generation);
    let thread_pause_ack_generation = Arc::clone(&pause_ack_generation);
    let thread_error = Arc::clone(&error);
    let feedback_telemetry = Arc::new(FeedbackTelemetry::default());
    let thread_feedback_telemetry = Arc::clone(&feedback_telemetry);
    let (startup_tx, startup_rx) = std::sync::mpsc::sync_channel(1);
    let worker_thread = thread::Builder::new()
        .name("flowery-usb-iso-out".into())
        .spawn(move || {
            raise_current_thread_priority("flowery-usb-iso-out", USB_WORKER_THREAD_NICE);
            run_worker(WorkerContext {
                session, decoder_handle, config, stop: thread_stop, status: thread_status,
                played_frames: thread_played_frames, paused: thread_paused,
                pause_drained: thread_pause_drained,
                pause_request_generation: thread_pause_request_generation,
                pause_ack_generation: thread_pause_ack_generation,
                error: thread_error, feedback_telemetry: thread_feedback_telemetry,
                startup_tx,
            })
        })
        .map_err(|e| e.to_string())?;
    match startup_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {}
        Ok(Err(message)) => {
            return Err(abort_startup_worker(session_handle, &stop, worker_thread, message));
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            return Err(abort_startup_worker(
                session_handle,
                &stop,
                worker_thread,
                "Timed out waiting for USB decoder/serializer startup validation".into(),
            ));
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            return Err(abort_startup_worker(
                session_handle,
                &stop,
                worker_thread,
                "USB worker exited before reporting startup validation".into(),
            ));
        }
    }
    workers().lock().unwrap_or_else(|e| e.into_inner()).insert(
        session_handle,
        UsbStreamWorker {
            decoder_handle, config,
            stop, status, played_frames, paused, pause_drained,
            pause_request_generation, pause_ack_generation, error,
            feedback_telemetry, thread: worker_thread,
        },
    );
    Ok(())
}

#[cfg(target_os = "android")]
pub(super) struct StreamFormatRequest {
    pub(super) endpoint: u8,
    pub(super) raw_max_packet_size: u16,
    pub(super) interval: u8,
    pub(super) sample_rate: u32,
    pub(super) channels: u8,
    pub(super) valid_bits: u8,
    pub(super) subslot_bytes: u8,
    pub(super) data_format: u8,
    pub(super) uac2_profile: Option<crate::dsd_uac2_profiles::Uac2NativeDsdProfile>,
}

#[cfg(target_os = "android")]
pub(super) struct FeedbackEndpointRequest {
    pub(super) endpoint: u8,
    pub(super) max_packet_size: u16,
    pub(super) interval: u8,
    pub(super) interval_mode: u8,
}

#[cfg(target_os = "android")]
pub(super) struct StreamStartRequest {
    pub(super) session_handle: i64,
    pub(super) decoder_handle: i64,
    pub(super) format: StreamFormatRequest,
    pub(super) feedback: FeedbackEndpointRequest,
    pub(super) initial_position_ms: u64,
}

#[cfg(target_os = "android")]
pub(super) fn start(request: StreamStartRequest) -> Result<(), String> {
    use crate::usb_isochronous::{max_isochronous_payload, UsbBusSpeed};

    let StreamStartRequest {
        session_handle, decoder_handle, format, feedback, initial_position_ms,
    } = request;
    let StreamFormatRequest {
        endpoint, raw_max_packet_size, interval, sample_rate, channels, valid_bits,
        subslot_bytes, data_format, uac2_profile,
    } = format;
    let FeedbackEndpointRequest {
        endpoint: feedback_endpoint, max_packet_size: feedback_max_packet_size,
        interval: feedback_interval, interval_mode: feedback_interval_mode,
    } = feedback;

    if endpoint & 0x80 != 0 || endpoint & 0x0f == 0 {
        return Err("USB playback endpoint must be a non-zero OUT endpoint".into());
    }
    if !(1..=16).contains(&interval) || !(1_000..=3_072_000).contains(&sample_rate)
        || channels == 0 || channels > 8
    {
        return Err("Invalid USB stream parameters".into());
    }
    let valid_transport_format = match data_format {
        1 => matches!(valid_bits, 16 | 20 | 24 | 32) && (2..=4).contains(&subslot_bytes)
            && u16::from(subslot_bytes) * 8 >= u16::from(valid_bits),
        2 => valid_bits == 8 && subslot_bytes == 1,
        3 => valid_bits == 32 && subslot_bytes == 4,
        4 => valid_bits == 64 && subslot_bytes == 8,
        5 => valid_bits == 24 && matches!(subslot_bytes, 3 | 4),
        6 => uac2_profile.is_some_and(|profile| {
            profile.channels == channels
                && profile.bit_resolution == valid_bits
                && profile.subslot_bytes == subslot_bytes
                && profile.clock_divisor != 0
        }),
        _ => false,
    };
    if !valid_transport_format || (data_format != 6 && uac2_profile.is_some()) {
        return Err("Invalid USB PCM/DSD subslot, precision, or transport mode combination".into());
    }

    // Serialize session lookup with close: once close acquires this gate,
    // no new worker can retain a handle to the session being removed.
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    ensure_session_safe(session_handle)?;
    let session = crate::usb_libusb::session_ref(session_handle)
        .ok_or("Unknown USB session handle")?;
    let device = unsafe { libusb1_sys::libusb_get_device(session.handle) };
    if device.is_null() {
        return Err("libusb could not resolve the opened USB device".into());
    }
    if let Some(profile) = uac2_profile {
        let mut descriptor: libusb1_sys::libusb_device_descriptor = unsafe { std::mem::zeroed() };
        let result = unsafe { libusb1_sys::libusb_get_device_descriptor(device, &mut descriptor) };
        if result != 0 {
            return Err(format!("Unable to revalidate USB device descriptor before UAC2 transfer: libusb error {result}"));
        }
        if descriptor.idVendor != profile.vendor_id || descriptor.idProduct != profile.product_id {
            return Err("Opened libusb device VID/PID does not match the validated UAC2 Native DSD profile".into());
        }
    }
    let negotiated_speed = unsafe { libusb1_sys::libusb_get_device_speed(device) };
    let speed = match negotiated_speed {
        2 => UsbBusSpeed::Full,
        3 => UsbBusSpeed::High,
        // libusb: SUPER=4, SUPER_PLUS=5. Both use 125 µs isochronous units.
        4 | 5 => UsbBusSpeed::Super,
        0 => return Err("USB bus speed is unknown; refusing to guess the isochronous schedule".into()),
        1 => return Err("Low-Speed USB does not support this audio streaming mode".into()),
        other => return Err(format!("Unsupported libusb bus speed value {other}")),
    };
    let max_packet_bytes = max_isochronous_payload(raw_max_packet_size, speed)?;
    let interval_us = crate::usb_isochronous::isochronous_service_interval_us(interval, speed)?;
    let decoder = crate::streaming::decoder_ref(decoder_handle)
        .ok_or("Unknown stream decoder handle")?;
    {
        let mut decoder = decoder.lock().unwrap_or_else(|e| e.into_inner());
        decoder.prime_output_format()?;
        let (source_rate, decoder_channels, source_bits, source_data_format) = decoder.playback_metadata();
        if decoder_channels != channels as usize {
            return Err(format!(
                "USB output is {channels} channel(s), decoder is {decoder_channels} channel(s)"
            ));
        }
        let source_tuple_supported = matches!(
            (source_data_format, source_bits),
            (1, 16 | 20 | 24 | 32) | (2, 8) | (3, 32)
        );
        if !(1_000..=768_000).contains(&source_rate)
            || !source_tuple_supported
        {
            return Err("Decoded source PCM tuple is not supported by the adaptive USB pipeline".into());
        }
        log_usb_diagnostic(&format!(
            "USB_SOURCE_TUPLE sourceRate={source_rate} channels={decoder_channels} sourceBits={source_bits} sourceFormat={source_data_format} outputRate={sample_rate} outputBits={valid_bits} outputFormat={data_format}"
        ));
    }
    if feedback_endpoint != 0
        && (feedback_endpoint & 0x80 == 0 || feedback_endpoint & 0x0f == 0)
    {
        return Err("USB feedback endpoint must be a non-zero IN endpoint".into());
    }
    let feedback_endpoint = if feedback_endpoint == 0 { None } else { Some(feedback_endpoint) };
    let (feedback_packet_bytes, feedback_interval_us, feedback_refresh_interval_us) = if feedback_endpoint.is_some() {
        crate::usb_isochronous::validate_feedback_packet_size(feedback_max_packet_size, speed)?;
        let (poll_interval_us, refresh_interval_us) = match feedback_interval_mode {
            1 => (
                crate::usb_isochronous::isochronous_service_interval_us(1, speed)?,
                crate::usb_isochronous::uac1_feedback_refresh_interval_us(feedback_interval)?,
            ),
            2 if (1..=16).contains(&feedback_interval) => {
                let interval_us =
                    crate::usb_isochronous::isochronous_service_interval_us(feedback_interval, speed)?;
                (interval_us, interval_us)
            }
            2 => return Err("UAC2 feedback bInterval must be between 1 and 16".into()),
            _ => return Err("Feedback endpoint interval mode must identify UAC1 refresh or UAC2 polling".into()),
        };
        (Some(feedback_max_packet_size), Some(poll_interval_us), Some(refresh_interval_us))
    } else {
        if feedback_max_packet_size != 0 || feedback_interval != 0 || feedback_interval_mode != 0 {
            return Err("Feedback packet size/interval was provided without a feedback endpoint".into());
        }
        (None, None, None)
    };
    let required_packet_bytes = crate::usb_isochronous::required_isochronous_packet_capacity(
        sample_rate,
        channels,
        subslot_bytes,
        interval_us,
        feedback_endpoint.is_some(),
    )?;
    if required_packet_bytes > max_packet_bytes {
        return Err(format!(
            "Endpoint packet capacity {max_packet_bytes} bytes is below required {required_packet_bytes} bytes for this USB clock mode"
        ));
    }
    let config = StreamConfig {
        endpoint, sample_rate, channels, valid_bits, subslot_bytes, data_format, uac2_profile,
        max_packet_bytes, interval_us, feedback_endpoint, feedback_packet_bytes,
        feedback_interval_us, feedback_refresh_interval_us,
        feedback_speed: match speed {
            UsbBusSpeed::Full => FeedbackBusSpeed::Full,
            UsbBusSpeed::High | UsbBusSpeed::Super => FeedbackBusSpeed::High,
        },
    };
    let initial_position_frames = (u128::from(initial_position_ms)
        .saturating_mul(u128::from(sample_rate)) / 1_000)
        .min(u128::from(u64::MAX)) as u64;
    // Do not interrupt an existing stream until every new stream parameter
    // has passed validation.
    stop_worker_locked(session_handle)?;
    // The worker may have failed since the first health check. Revalidate
    // after joining it so this call cannot restart a newly terminal session.
    ensure_session_safe(session_handle)?;
    spawn_worker(
        session_handle, session, decoder_handle, config, false,
        initial_position_frames,
    )
}

#[cfg(target_os = "android")]
pub(super) fn seek(
    session_handle: i64,
    decoder_handle: i64,
    position_ms: u64,
) -> Result<u64, String> {
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    ensure_session_safe(session_handle)?;
    let (saved_decoder, config, was_paused) = {
        let map = workers().lock().unwrap_or_else(|e| e.into_inner());
        let worker = map.get(&session_handle).ok_or("USB stream worker is not running")?;
        (worker.decoder_handle, worker.config, worker.paused.load(Ordering::Acquire))
    };
    if saved_decoder != decoder_handle {
        return Err("USB seek decoder does not match the active stream".into());
    }
    let session = crate::usb_libusb::session_ref(session_handle)
        .ok_or("Unknown USB session handle")?;
    let decoder = crate::streaming::decoder_ref(decoder_handle)
        .ok_or("Unknown stream decoder handle")?;

    // Joining the worker drains cancellation callbacks before touching decoder state.
    stop_worker_locked(session_handle)?;
    let actual_position = decoder.lock().unwrap_or_else(|e| e.into_inner())
        .seek_to(position_ms)?;
    let initial_position_frames = (u128::from(actual_position)
        .saturating_mul(u128::from(config.sample_rate)) / 1_000)
        .min(u128::from(u64::MAX)) as u64;
    spawn_worker(
        session_handle, session, decoder_handle, config, was_paused,
        initial_position_frames,
    )?;
    Ok(actual_position)
}

#[cfg(target_os = "android")]
pub(super) fn set_paused(session: i64, paused: bool) -> Result<(), String> {
    // Serialize the state transition with stop/close, but never hold the
    // lifecycle gate while waiting for in-flight transfers to drain.
    let (worker_status, request_generation, ack_generation, requested_generation) = {
        let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
        let map = workers().lock().unwrap_or_else(|e| e.into_inner());
        let worker = map.get(&session).ok_or("USB stream worker is not running")?;
        if worker.status.load(Ordering::Acquire) != 0 {
            return Err("USB stream is not in a running state".into());
        }
        let state = (
            Arc::clone(&worker.status),
            Arc::clone(&worker.pause_request_generation),
            Arc::clone(&worker.pause_ack_generation),
        );
        let requested_generation = if paused {
            let generation = worker.pause_request_generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
            worker.paused.store(true, Ordering::Release);
            generation
        } else {
            worker.paused.store(false, Ordering::Release);
            worker.pause_request_generation.fetch_add(1, Ordering::AcqRel);
            worker.pause_drained.store(false, Ordering::Release);
            0
        };
        (state.0, state.1, state.2, requested_generation)
    };
    if !paused { return Ok(()); }

    let deadline = Instant::now() + PAUSE_DRAIN_TIMEOUT;
    loop {
        match crate::usb_isochronous::pause_wait_state(
            worker_status.load(Ordering::Acquire),
            requested_generation,
            request_generation.load(Ordering::Acquire),
            ack_generation.load(Ordering::Acquire),
        ) {
            crate::usb_isochronous::PauseWaitState::Drained => break,
            crate::usb_isochronous::PauseWaitState::Superseded => {
                return Err("USB pause request was superseded by a later state change".into());
            }
            crate::usb_isochronous::PauseWaitState::WorkerFailed => {
                return Err("USB stream failed while draining transfers for pause".into());
            }
            crate::usb_isochronous::PauseWaitState::WorkerStopped => {
                return Err("USB stream stopped before pause drain could be acknowledged".into());
            }
            crate::usb_isochronous::PauseWaitState::Waiting => {}
        }
        if Instant::now() >= deadline {
            return Err("Timed out waiting for submitted USB audio transfers to drain for pause".into());
        }
        thread::sleep(Duration::from_millis(1));
    }

    // Revalidate worker identity and the exact generation before reporting success.
    let _gate = lifecycle().lock().unwrap_or_else(|e| e.into_inner());
    let map = workers().lock().unwrap_or_else(|e| e.into_inner());
    let worker = map.get(&session).ok_or("USB stream stopped while pausing")?;
    if !crate::usb_isochronous::pause_completion_is_current(
        Arc::ptr_eq(&worker.status, &worker_status),
        worker.status.load(Ordering::Acquire),
        requested_generation,
        worker.pause_request_generation.load(Ordering::Acquire),
        worker.pause_ack_generation.load(Ordering::Acquire),
        worker.paused.load(Ordering::Acquire),
        worker.pause_drained.load(Ordering::Acquire),
    ) {
        return Err("USB stream changed state before pause completed".into());
    }
    Ok(())
}

/// A missing feedback sample is stale only when the selected stream actually requires feedback.
/// Synchronous/adaptive endpoints legitimately have no feedback endpoint or telemetry.
fn feedback_stale_for_status(feedback_configured: bool, tracker_stale: bool) -> bool {
    feedback_configured && tracker_stale
}

#[cfg(target_os = "android")]
pub(super) struct UsbStreamStatus {
    pub(super) status: i32,
    pub(super) error: String,
    pub(super) position_frames: u64,
    pub(super) paused: bool,
    pub(super) feedback_rate_hz: Option<f64>,
    pub(super) feedback_last_rate_hz: Option<f64>,
    pub(super) feedback_age_ms: Option<u64>,
    pub(super) feedback_sample_count: u64,
    pub(super) feedback_rejected_samples: u64,
    pub(super) feedback_stale: bool,
    pub(super) feedback_configured: bool,
}

#[cfg(target_os = "android")]
pub(super) fn status(session: i64) -> UsbStreamStatus {
    let map = workers().lock().unwrap_or_else(|e| e.into_inner());
    match map.get(&session) {
        Some(worker) => {
            let (rate, last_rate, age_ms, samples, rejected, tracker_stale) =
                worker.feedback_telemetry.snapshot();
            let feedback_configured = worker.config.feedback_endpoint.is_some();
            UsbStreamStatus {
                status: worker.status.load(Ordering::Acquire),
                error: worker.error.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                position_frames: worker.played_frames.load(Ordering::Acquire),
                paused: worker.pause_drained.load(Ordering::Acquire),
                feedback_rate_hz: rate,
                feedback_last_rate_hz: last_rate,
                feedback_age_ms: age_ms,
                feedback_sample_count: samples,
                feedback_rejected_samples: rejected,
                feedback_stale: feedback_stale_for_status(feedback_configured, tracker_stale),
                feedback_configured,
            }
        }
        None => UsbStreamStatus {
            status: -1,
            error: "USB stream worker is not running".into(),
            position_frames: 0,
            paused: false,
            feedback_rate_hz: None,
            feedback_last_rate_hz: None,
            feedback_age_ms: None,
            feedback_sample_count: 0,
            feedback_rejected_samples: 0,
            feedback_stale: true,
            feedback_configured: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::PcmQueue;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    #[test]
    fn bounded_worker_join_reports_clean_startup_shutdown() {
        let worker = std::thread::spawn(|| {});
        assert!(matches!(
            super::join_worker_with_timeout(worker, Duration::from_secs(1)),
            super::WorkerJoinOutcome::Joined
        ));
    }

    #[test]
    fn bounded_worker_join_reports_worker_panic() {
        let worker = std::thread::spawn(|| panic!("injected startup worker panic"));
        assert!(matches!(
            super::join_worker_with_timeout(worker, Duration::from_secs(1)),
            super::WorkerJoinOutcome::Panicked
        ));
    }

    #[test]
    fn bounded_worker_join_detaches_only_after_timeout() {
        let worker = std::thread::spawn(|| std::thread::sleep(Duration::from_millis(100)));
        let outcome = super::join_worker_with_timeout(worker, Duration::from_millis(2));
        assert!(matches!(outcome, super::WorkerJoinOutcome::TimedOut(_)));
        // Dropping the timed-out handle detaches the worker; it must not block
        // startup failure handling while the session is marked unsafe.
        drop(outcome);
    }

    #[test]
    fn absent_feedback_endpoint_is_not_reported_as_stale() {
        assert!(!super::feedback_stale_for_status(false, true));
        assert!(!super::feedback_stale_for_status(false, false));
    }

    #[test]
    fn configured_feedback_preserves_stale_tracking() {
        assert!(super::feedback_stale_for_status(true, true));
        assert!(!super::feedback_stale_for_status(true, false));
    }

    #[test]
    fn pcm_queue_minimum_occupancy_includes_empty_observations() {
        let queue = PcmQueue::new(4).unwrap();
        queue.record_occupancy(128);
        queue.record_occupancy(0);
        queue.record_occupancy(64);
        assert_eq!(queue.metrics().4, 0);
    }

    #[test]
    fn startup_prebuffer_waits_until_watermark_is_reached() {
        let queue = PcmQueue::new(1).unwrap();
        let stop = AtomicBool::new(false);
        queue.push(&[1, 2, 3]).unwrap();
        assert_eq!(
            super::wait_for_pcm_prebuffer(&queue, 3, &stop, Duration::from_millis(10)).unwrap(),
            3
        );
    }

    #[test]
    fn startup_prebuffer_accepts_short_stream_at_eof() {
        let queue = PcmQueue::new(1).unwrap();
        let stop = AtomicBool::new(false);
        queue.push(&[1, 2]).unwrap();
        queue.finish(None);
        assert_eq!(
            super::wait_for_pcm_prebuffer(&queue, 8, &stop, Duration::from_millis(10)).unwrap(),
            2
        );
    }

    #[test]
    fn startup_prebuffer_rejects_empty_eof_and_timeout() {
        let queue = PcmQueue::new(1).unwrap();
        let stop = AtomicBool::new(false);
        queue.finish(None);
        assert!(super::wait_for_pcm_prebuffer(
            &queue, 1, &stop, Duration::from_millis(10)
        ).unwrap_err().contains("before producing"));
        let queue = PcmQueue::new(1).unwrap();
        assert!(super::wait_for_pcm_prebuffer(
            &queue, 1, &stop, Duration::from_millis(2)
        ).unwrap_err().contains("Timed out"));
    }

    #[test]
    fn startup_prebuffer_observes_cancellation() {
        let queue = PcmQueue::new(1).unwrap();
        let stop = AtomicBool::new(true);
        assert!(super::wait_for_pcm_prebuffer(
            &queue, 1, &stop, Duration::from_millis(10)
        ).unwrap_err().contains("cancelled"));
    }

    #[test]
    fn libusb_submit_error_diagnostics_name_common_transport_failures() {
        assert_eq!(super::libusb_error_name(-4), "LIBUSB_ERROR_NO_DEVICE");
        assert_eq!(super::libusb_error_name(-7), "LIBUSB_ERROR_TIMEOUT");
        assert_eq!(super::libusb_error_name(-5), "LIBUSB_ERROR_NOT_FOUND");
        assert_eq!(super::libusb_error_name(-99), "LIBUSB_ERROR_OTHER");
        assert_eq!(super::libusb_error_name(-1234), "LIBUSB_ERROR_UNKNOWN");
    }

    #[test]
    fn submit_error_diagnostic_preserves_usb_transport_context() {
        let message = super::format_submit_error(
            "libusb_submit_transfer failed",
            -4,
            0x01,
            2,
            44_100,
            2,
            125,
        );
        assert!(message.contains("code=-4"));
        assert!(message.contains("name=LIBUSB_ERROR_NO_DEVICE"));
        assert!(message.contains("endpoint=0x01"));
        assert!(message.contains("interface=2"));
        assert!(message.contains("sampleRateHz=44100"));
        assert!(message.contains("channels=2"));
        assert!(message.contains("intervalUs=125"));
    }

    #[test]
    fn submitted_slot_retains_buffer_callback_state_and_exactly_one_session_reference() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };

        struct DropProbe(Arc<AtomicUsize>);
        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }

        let buffer_drops = Arc::new(AtomicUsize::new(0));
        let signal_drops = Arc::new(AtomicUsize::new(0));
        let session_drops = Arc::new(AtomicUsize::new(0));
        let session = Arc::new(DropProbe(Arc::clone(&session_drops)));
        let weak_session = Arc::downgrade(&session);
        let slot_reference = Arc::clone(&session);
        assert_eq!(Arc::strong_count(&session), 2);

        assert_eq!(
            crate::usb_isochronous::transfer_drain_state(
                false,
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(2),
            ),
            crate::usb_isochronous::TransferDrainState::TimedOutRetain,
        );
        let retained = super::retain_submitted_resources(
            vec![DropProbe(Arc::clone(&buffer_drops))],
            Box::new(DropProbe(Arc::clone(&signal_drops))),
            slot_reference,
        );
        assert_eq!(Arc::strong_count(&session), 2);
        drop(session);

        assert_eq!(buffer_drops.load(Ordering::SeqCst), 0);
        assert_eq!(signal_drops.load(Ordering::SeqCst), 0);
        assert_eq!(session_drops.load(Ordering::SeqCst), 0);
        assert!(weak_session.upgrade().is_some());

        // Reclaim the session reference in the test. Production intentionally
        // retains it because libusb has not proven callback access has ended.
        unsafe { drop(Arc::from_raw(retained)); }
        assert_eq!(session_drops.load(Ordering::SeqCst), 1);
        assert!(weak_session.upgrade().is_none());
    }

    #[test]
    fn transfer_ring_and_packet_batch_are_bounded() {
        assert_eq!(super::MIN_TRANSFER_RING_SIZE, 4);
        assert_eq!(super::MAX_TRANSFER_RING_SIZE, 32);
        assert_eq!(super::PACKETS_PER_TRANSFER, 8);
    }

    #[test]
    fn constant_packet_rates_use_intermediate_background_resilient_ring() {
        // At 125 us service intervals, eight packets make each transfer 1 ms.
        // Twenty in-flight transfers provide 20 ms of scheduling tolerance.
        assert_eq!(super::transfer_ring_size(48_000, 125).unwrap(), 20);
        assert_eq!(super::transfer_ring_size(96_000, 125).unwrap(), 20);
        assert_eq!(super::transfer_ring_size(192_000, 125).unwrap(), 20);
    }

    #[test]
    fn fractional_packet_rates_use_the_background_resilient_experimental_ring() {
        // The physical 44.1 kHz run reported an 8 ms ring but a 17.963 ms
        // maximum submit gap. Keep enough in-flight audio to cover that stall.
        assert_eq!(super::transfer_ring_size(44_100, 125).unwrap(), 20);
        assert_eq!(super::transfer_ring_size(88_200, 125).unwrap(), 20);
    }

    #[test]
    fn constant_packet_detection() {
        assert!(super::has_constant_packet_frames(48_000, 125));
        assert!(super::has_constant_packet_frames(96_000, 125));
        assert!(!super::has_constant_packet_frames(44_100, 125));
        assert!(!super::has_constant_packet_frames(88_200, 125));
    }

    #[test]
    fn ring_depth_scales_with_buffering_target() {
        // 8 packets x 125 us = 1 ms per transfer.
        assert_eq!(super::transfer_ring_size_for(32_000, 44_100, 125).unwrap(), 32);
        assert_eq!(super::transfer_ring_size_for(8_000, 44_100, 125).unwrap(), 8);
    }

    #[test]
    fn full_speed_ring_keeps_minimum() {
        // 8 packets x 1000 us = 8 ms per transfer -> 4 transfers = 32 ms.
        assert_eq!(super::transfer_ring_size_for(32_000, 44_100, 1_000).unwrap(), 4);
    }

    #[test]
    fn ring_is_limited_by_pcm_queue_at_high_sample_rates() {
        // Ring depth accounts for the +10% explicit-feedback acceptance bound.
        // 768 kHz -> ceil(844.8) + 1 = 846 frames/transfer, so 8192 / 846 = 9 slots.
        assert_eq!(super::transfer_ring_size_for(32_000, 768_000, 125).unwrap(), 9);
        // 384 kHz -> ceil(422.4) + 1 = 424 frames/transfer, so 8192 / 424 = 19 slots.
        assert_eq!(super::transfer_ring_size_for(32_000, 384_000, 125).unwrap(), 19);
    }

    #[test]
    fn ring_never_drops_below_minimum_or_divides_by_zero() {
        assert!(super::transfer_ring_size(44_100, 0).unwrap() >= super::MIN_TRANSFER_RING_SIZE);
        assert!(super::transfer_ring_size(u32::MAX, 125).is_err());
    }

    #[test]
    fn ring_rejects_queue_capacity_conflict_and_arithmetic_overflow() {
        assert!(super::transfer_ring_size_for(32_000, u32::MAX, 125).is_err());
        assert!(super::transfer_ring_size_for(u64::MAX, 48_000, 125).is_err());
    }
}

#[cfg(test)]
mod pcm_queue_tests {
    use super::{read_decoder_chunk_if_running, push_pcm_bytes_with_backpressure, PcmQueue, PCM_QUEUE_CAPACITY_FRAMES};
    use std::sync::Arc;

    #[test]
    fn ring_dry_with_nearly_full_pcm_queue_recovers_without_discarding_queued_audio() {
        use crate::usb_isochronous::{
            audio_submission_allowed_with_recovery, should_begin_pcm_underrun_recovery,
            PcmUnderrunRecovery,
        };

        // Reproduce the observed background-stall shape: no USB transfer remains
        // submitted, but the decoder queue is almost full (16,256 / 16,384 frames).
        let queue = PcmQueue::new(4).unwrap();
        let queued_before_recovery = 16_256;
        let pcm = vec![0x5a; queued_before_recovery * 4];
        queue.push(&pcm).unwrap();
        assert_eq!(queue.occupancy().0, queued_before_recovery);

        // Ring dryness is a transport scheduling failure even when PCM is ready.
        assert!(should_begin_pcm_underrun_recovery(0, 42_281, false, false));
        let mut recovery = PcmUnderrunRecovery::default();
        assert!(recovery.begin_rebuffering());
        assert!(!audio_submission_allowed_with_recovery(
            recovery.is_rebuffering(), false, false, false, false, false,
        ));

        // The existing queue already exceeds the two-transfer watermark, so
        // recovery can resume immediately without flushing or replaying stale data.
        assert!(recovery.try_resume(queue.occupancy().0, 128));
        assert!(audio_submission_allowed_with_recovery(
            recovery.is_rebuffering(), false, false, false, false, false,
        ));
        let first_recovered_frames = queue.take_frames(48, false).unwrap();
        assert_eq!(first_recovered_frames, vec![0x5a; 48 * 4]);
        assert_eq!(queue.occupancy().0, queued_before_recovery - 48);
    }

    #[test]
    fn pause_resume_after_long_lifecycle_gap_rebuffers_before_resubmission() {
        use crate::usb_isochronous::{
            audio_submission_allowed_with_recovery, pause_is_drained,
            should_begin_pcm_underrun_recovery, PcmUnderrunRecovery,
        };
        use std::time::Duration;

        let queue = PcmQueue::new(4).unwrap();
        let mut active_transfers = 2usize;
        let mut completed_transfers = 0u64;
        let mut paused = true;
        let watermark_frames = 128usize;

        // A successful pause is not acknowledged until every submitted audio
        // transfer has delivered its callback. While paused, an empty ring is
        // intentional and must not be classified as an underrun.
        assert!(!should_begin_pcm_underrun_recovery(
            active_transfers, completed_transfers, false, paused,
        ));
        active_transfers -= 1;
        completed_transfers += 1;
        assert!(!pause_is_drained(paused, active_transfers != 0));
        active_transfers -= 1;
        completed_transfers += 1;
        assert!(pause_is_drained(paused, active_transfers != 0));

        // Model a long Android lifecycle/scheduler suspension without sleeping
        // in the test. No transfer may be resubmitted merely because time passed.
        let lifecycle_gap = Duration::from_secs(30);
        assert!(lifecycle_gap > Duration::from_secs(1));
        assert_eq!(active_transfers, 0);
        assert!(!audio_submission_allowed_with_recovery(
            false, paused, false, false, false, false,
        ));

        // The decoder may have been delayed during the lifecycle transition.
        // Resume must enter rebuffering and wait for a complete reserve rather
        // than submitting one stale/undersized transfer immediately.
        paused = false;
        let mut recovery = PcmUnderrunRecovery::default();
        assert!(should_begin_pcm_underrun_recovery(
            active_transfers, completed_transfers, false, paused,
        ));
        assert!(recovery.begin_rebuffering());
        queue.push(&vec![0x6d; (watermark_frames - 1) * 4]).unwrap();
        assert!(!recovery.try_resume(queue.occupancy().0, watermark_frames));
        assert!(!audio_submission_allowed_with_recovery(
            recovery.is_rebuffering(), paused, false, false, false, false,
        ));

        // The exact watermark is sufficient; the first resumed payload comes
        // from the newly queued PCM and the worker can safely refill the ring.
        queue.push(&[0x6d; 4]).unwrap();
        assert!(recovery.try_resume(queue.occupancy().0, watermark_frames));
        assert!(audio_submission_allowed_with_recovery(
            recovery.is_rebuffering(), paused, false, false, false, false,
        ));
        let resumed_pcm = queue.take_frames(48, false).unwrap();
        assert_eq!(resumed_pcm, vec![0x6d; 48 * 4]);
        assert_eq!(queue.occupancy().0, watermark_frames - 48);
    }

    #[test]
    fn combined_late_feedback_clock_shift_and_repeated_underruns_recover_safely() {
        use crate::usb_feedback::{
            FeedbackRateTracker, FeedbackReacquisitionState, PacketFrameScheduler,
        };
        use crate::usb_isochronous::PcmUnderrunRecovery;

        fn submit_simulated_transfer(
            queue: &PcmQueue,
            feedback: &mut FeedbackReacquisitionState,
            tracker: &FeedbackRateTracker,
            scheduler: &mut PacketFrameScheduler,
            recovery: &PcmUnderrunRecovery,
            active: &mut usize,
        ) -> Option<Vec<u8>> {
            if !feedback.audio_submission_allowed() || recovery.is_rebuffering()
                || !crate::usb_feedback::audio_clock_is_ready_with_lock(
                    true,
                    tracker.estimate_hz(),
                    tracker.is_locked(3),
                )
            {
                return None;
            }

            let mut candidate = *scheduler;
            let rate = tracker.estimate_hz().unwrap_or(48_000.0);
            let mut requested_frames = 0usize;
            for _ in 0..8 {
                requested_frames += candidate.next_frames(rate, 125).unwrap();
            }
            let pcm = queue.take_frames(requested_frames, false)?;
            if pcm.is_empty() {
                return None;
            }

            *scheduler = candidate;
            *active += 1;
            feedback.audio_submission_started();
            Some(pcm)
        }

        fn complete_simulated_transfer(
            active: &mut usize,
            completed: &mut u64,
            feedback: &mut FeedbackReacquisitionState,
            tracker: &mut FeedbackRateTracker,
            scheduler: &mut PacketFrameScheduler,
        ) {
            assert!(*active > 0);
            *active -= 1;
            *completed += 1;
            if *active == 0 && *feedback == FeedbackReacquisitionState::Quiescing {
                scheduler.reset();
                tracker.reset();
                feedback.audio_ring_drained();
            }
        }

        let queue = PcmQueue::new(4).unwrap();
        let mut feedback = FeedbackReacquisitionState::Running;
        let mut tracker = FeedbackRateTracker::new(0.25).unwrap();
        let mut scheduler = PacketFrameScheduler::default();
        let mut underrun = PcmUnderrunRecovery::default();
        let mut active = 0usize;
        let mut completed = 0u64;

        // Begin at 48 kHz and submit two transfers. Eight 125-us packets
        // consume 48 frames per transfer.
        tracker.update_checked(48_000.0, 0.02).unwrap();
        queue.push(&vec![0x11; 96 * 4]).unwrap();
        let first = submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).unwrap();
        let second = submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).unwrap();
        assert_eq!(first.len(), 48 * 4);
        assert_eq!(second.len(), 48 * 4);
        assert!(first.iter().all(|byte| *byte == 0x11));
        assert!(second.iter().all(|byte| *byte == 0x11));
        assert_eq!(queue.occupancy().0, 0);
        assert_eq!(active, 2);

        // Feedback becomes stale while both old-clock transfers are pending.
        // The old estimate is invalidated and no further audio may be submitted.
        assert!(feedback.begin_if_stale(true));
        tracker.reset();
        assert!(feedback.ignores_feedback_for_estimation());
        assert!(submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).is_none());

        // A late sample during quiescing is deliberately ignored.
        assert!(feedback.ignores_feedback_for_estimation());
        assert_eq!(tracker.estimate_hz(), None);

        // Complete out of order. Reacquisition cannot begin until the final
        // transfer drains, at which point the old scheduler phase is discarded.
        complete_simulated_transfer(
            &mut active, &mut completed, &mut feedback, &mut tracker, &mut scheduler,
        );
        assert_eq!(feedback, FeedbackReacquisitionState::Quiescing);
        complete_simulated_transfer(
            &mut active, &mut completed, &mut feedback, &mut tracker, &mut scheduler,
        );
        assert_eq!(feedback, FeedbackReacquisitionState::AwaitingFreshFeedback);
        assert_eq!(tracker.estimate_hz(), None);

        // The dry ring starts underrun recovery even though the feedback clock
        // is independently waiting for reacquisition.
        assert!(crate::usb_isochronous::should_begin_pcm_underrun_recovery(
            active, completed, false, false,
        ));
        assert!(underrun.begin_rebuffering());

        // The DAC clock has shifted slightly. Three fresh, stable samples lock
        // the new epoch, but the PCM watermark must still gate audio submission.
        for rate in [48_200.0, 48_210.0, 48_190.0] {
            tracker.update_checked(rate, 0.02).unwrap();
            if tracker.is_locked(3) {
                feedback.fresh_sample_accepted();
            }
        }
        assert!(tracker.is_locked(3));
        assert_eq!(feedback, FeedbackReacquisitionState::Repriming);
        queue.push(&vec![0x5a; 127 * 4]).unwrap();
        assert!(!underrun.try_resume(queue.occupancy().0, 128));
        assert!(submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).is_none());

        // One additional frame reaches the watermark. The first recovered
        // transfer must contain only newly queued PCM, never the old ring data.
        queue.push(&[0x5a; 4]).unwrap();
        assert!(underrun.try_resume(queue.occupancy().0, 128));
        let recovered = submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).unwrap();
        assert!(recovered.iter().all(|byte| *byte == 0x5a));
        assert_eq!(feedback, FeedbackReacquisitionState::Running);
        assert_eq!(active, 1);

        // Drain the remaining valid queue in another transfer. Its completion
        // leaves fewer than one transfer's frames, producing a second underrun.
        complete_simulated_transfer(
            &mut active, &mut completed, &mut feedback, &mut tracker, &mut scheduler,
        );
        let tail = submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).unwrap();
        assert!(tail.iter().all(|byte| *byte == 0x5a));
        complete_simulated_transfer(
            &mut active, &mut completed, &mut feedback, &mut tracker, &mut scheduler,
        );
        assert_eq!(queue.occupancy().0, 32);
        assert!(crate::usb_isochronous::should_begin_pcm_underrun_recovery(
            active, completed, false, false,
        ));
        assert!(underrun.begin_rebuffering());
        assert!(!underrun.try_resume(queue.occupancy().0, 128));

        // A second producer refill resumes only at the watermark and preserves
        // FIFO order across the old queued tail and newly published frames.
        queue.push(&vec![0xa5; 96 * 4]).unwrap();
        assert!(underrun.try_resume(queue.occupancy().0, 128));
        let second_recovery = submit_simulated_transfer(
            &queue, &mut feedback, &tracker, &mut scheduler, &underrun, &mut active,
        ).unwrap();
        assert_eq!(&second_recovery[..32 * 4], vec![0x5a; 32 * 4]);
        assert_eq!(&second_recovery[32 * 4..], vec![0xa5; 16 * 4]);
        assert_eq!(active, 1);
    }

    #[test]
    fn feedback_callback_from_previous_clock_epoch_is_rejected_even_after_ring_drain() {
        use crate::usb_feedback::{FeedbackRateTracker, FeedbackReacquisitionState, PacketFrameScheduler};
        use super::feedback_sample_belongs_to_clock_epoch;
        use std::time::{Duration, Instant};

        let mut reacquisition = FeedbackReacquisitionState::default();
        let mut tracker = FeedbackRateTracker::new(1.0).unwrap();
        let mut scheduler = PacketFrameScheduler::default();
        tracker.update_checked(48_000.0, 0.02).unwrap();

        // Two old-clock audio callbacks remain pending when feedback becomes stale.
        let old_feedback_submission = Instant::now();
        assert!(reacquisition.begin_if_stale(true));
        assert_eq!(reacquisition, FeedbackReacquisitionState::Quiescing);
        assert!(reacquisition.ignores_feedback_for_estimation());

        // Audio callbacks may complete out of order. The old ring cannot be
        // declared drained until the final callback has been observed.
        let mut pending_audio = vec![0u8, 1u8];
        for callback in [1u8, 0u8] {
            let index = pending_audio.iter().position(|id| *id == callback).unwrap();
            pending_audio.swap_remove(index);
            if pending_audio.is_empty() {
                scheduler.reset();
                reacquisition.audio_ring_drained();
            }
        }
        assert!(pending_audio.is_empty());
        assert_eq!(reacquisition, FeedbackReacquisitionState::AwaitingFreshFeedback);
        let fresh_epoch_started_at = Instant::now();
        // Even a feedback transfer re-armed during quiescing is stale if it
        // was submitted before the old audio ring had fully drained.
        assert!(!feedback_sample_belongs_to_clock_epoch(
            Some(old_feedback_submission),
            Some(fresh_epoch_started_at),
        ));

        // The delayed old feedback callback must not mutate the newly reset
        // estimator. Only a transfer submitted in the new epoch may seed it.
        assert_eq!(tracker.estimate_hz(), Some(48_000.0));
        tracker.reset();
        assert_eq!(tracker.estimate_hz(), None);
        let new_feedback_submission = fresh_epoch_started_at + Duration::from_millis(1);
        assert!(feedback_sample_belongs_to_clock_epoch(
            Some(new_feedback_submission),
            Some(fresh_epoch_started_at),
        ));
        tracker.update_checked(48_900.0, 0.02).unwrap();
        for _ in 0..3 {
            tracker.update_checked(48_900.0, 0.02).unwrap();
        }
        assert!(tracker.is_locked(3));
        reacquisition.fresh_sample_accepted();
        assert_eq!(reacquisition, FeedbackReacquisitionState::Repriming);
        assert!(reacquisition.audio_submission_allowed());
        reacquisition.audio_submission_started();
        assert_eq!(reacquisition, FeedbackReacquisitionState::Running);
    }

    #[test]
    fn clock_drift_while_callbacks_are_pending_preserves_scheduler_phase_and_watermark_edges() {
        use crate::usb_feedback::{FeedbackRateTracker, PacketFrameScheduler};
        use crate::usb_isochronous::PcmUnderrunRecovery;

        let queue = PcmQueue::new(4).unwrap();
        let mut tracker = FeedbackRateTracker::new(1.0).unwrap();
        let mut scheduler = PacketFrameScheduler::default();
        let mut recovery = PcmUnderrunRecovery::default();
        let mut pending = Vec::<u8>::new();
        let mut active = 0usize;
        let mut completed = 0usize;
        let mut next_marker = 0u32;
        let watermark = crate::usb_feedback::conservative_packet_frame_bound(48_000, 125)
            .unwrap() as usize * 8 * 2;
        assert_eq!(watermark, 128);

        // Publish enough sequentially marked PCM for three transfers.
        let mut pcm = Vec::with_capacity(160 * 4);
        for marker in 0..160u32 {
            pcm.extend_from_slice(&marker.to_le_bytes());
        }
        queue.push(&pcm).unwrap();
        tracker.update_checked(48_000.0, 0.02).unwrap();

        let mut submit = |callback_id: u8, rate_hz: f64| {
            let mut candidate = scheduler;
            let mut requested_frames = 0usize;
            for _ in 0..8 {
                requested_frames += candidate.next_frames(rate_hz, 125).unwrap();
            }
            let bytes = queue.take_frames(requested_frames, false).unwrap();
            assert_eq!(bytes.len(), requested_frames * 4);
            for frame in bytes.as_chunks::<4>().0.iter() {
                let marker = u32::from_le_bytes(*frame);
                assert_eq!(marker, next_marker, "PCM order changed with callbacks pending");
                next_marker += 1;
            }
            scheduler = candidate;
            active += 1;
            pending.push(callback_id);
            requested_frames
        };

        // The first transfer remains in flight while feedback changes. Its
        // already scheduled packet count must not be retroactively modified.
        assert_eq!(submit(0, tracker.estimate_hz().unwrap()), 48);
        tracker.update_checked(48_900.0, 0.02).unwrap();
        assert_eq!(tracker.estimate_hz(), Some(48_900.0));

        // Continue submitting at the new clock before the older callback
        // arrives. Fractional scheduler phase must carry across both epochs.
        assert_eq!(submit(1, tracker.estimate_hz().unwrap()), 48);
        tracker.update_checked(48_900.0, 0.02).unwrap();
        assert_eq!(submit(2, tracker.estimate_hz().unwrap()), 49);
        assert_eq!(active, 3);
        assert_eq!(pending.len(), 3);
        assert_eq!(next_marker, 145);

        // Callback order is intentionally different from submission order.
        for callback_id in [1u8, 0, 2] {
            let index = pending.iter().position(|id| *id == callback_id).unwrap();
            pending.swap_remove(index);
            active -= 1;
            completed += 1;
        }
        assert_eq!(active, 0);
        assert_eq!(completed, 3);
        assert!(pending.is_empty());

        // Recovery is strictly gated at the watermark boundary, then can
        // repeat without discarding the queued tail or corrupting FIFO order.
        assert!(recovery.begin_rebuffering());
        queue.push(&vec![0x7b; 112 * 4]).unwrap();
        assert_eq!(queue.occupancy().0, watermark - 1);
        assert!(!recovery.try_resume(queue.occupancy().0, watermark));
        queue.push(&[0x7b; 4]).unwrap();
        assert_eq!(queue.occupancy().0, watermark);
        assert!(recovery.try_resume(queue.occupancy().0, watermark));

        let mut candidate = scheduler;
        let mut requested_frames = 0usize;
        for _ in 0..8 {
            requested_frames += candidate.next_frames(48_900.0, 125).unwrap();
        }
        assert_eq!(requested_frames, 49);
        let resumed = queue.take_frames(requested_frames, false).unwrap();
        assert_eq!(resumed.len(), requested_frames * 4);
        for (index, frame) in resumed.as_chunks::<4>().0.iter().enumerate() {
            if index < 15 {
                assert_eq!(u32::from_le_bytes(*frame), 145 + index as u32);
            } else {
                assert_eq!(*frame, [0x7b; 4]);
            }
        }

        // A second recovery again rejects 127 and accepts exactly 128 frames.
        recovery.begin_rebuffering();
        queue.push(&[0x7b; 48 * 4]).unwrap();
        assert_eq!(queue.occupancy().0, watermark - 1);
        assert!(!recovery.try_resume(queue.occupancy().0, watermark));
        queue.push(&[0x7b; 4]).unwrap();
        assert_eq!(queue.occupancy().0, watermark);
        assert!(recovery.try_resume(queue.occupancy().0, watermark));
    }

    #[test]
    fn long_running_usb_stream_stress_survives_clock_edges_delayed_callbacks_and_rebuffer_cycles() {
        use crate::usb_feedback::{FeedbackRateTracker, PacketFrameScheduler, validate_feedback_rate_hz};
        use crate::usb_isochronous::{should_begin_pcm_underrun_recovery, PcmUnderrunRecovery};
        

        const CYCLES: usize = 2_048;
        const WATERMARK: usize = 128;
        const FRAMES_PER_TRANSFER_AT_48K: usize = 48;

        let queue = PcmQueue::new(4).unwrap();
        let mut tracker = FeedbackRateTracker::new(1.0).unwrap();
        let mut scheduler = PacketFrameScheduler::default();
        let mut recovery = PcmUnderrunRecovery::default();
        let mut pending_callbacks = Vec::<(usize, u8)>::new();
        let mut active_transfers = 0usize;
        let mut completed_transfers = 0u64;
        let mut callback_tick = 0usize;
        let mut last_frame_marker = 0u32;
        let mut total_submitted_frames = 0usize;

        for cycle in 0..CYCLES {
            // Sweep repeatedly between -9.9% and +9.9% of nominal. The
            // per-sample movement stays below the estimator's 2% step guard.
            let sweep_position = cycle % 2_048;
            let triangle = if sweep_position <= 1_023 {
                sweep_position as f64 / 1_023.0
            } else {
                (2_047 - sweep_position) as f64 / 1_023.0
            };
            let rate_hz = 48_000.0 * (0.901 + triangle * 0.198);
            validate_feedback_rate_hz(48_000, rate_hz).unwrap();
            assert!(tracker.update_checked(rate_hz, 0.02).unwrap().is_some());
            if cycle + 1 >= 3 {
                assert!(tracker.is_locked(3));
            } else {
                assert!(!tracker.is_locked(3));
            }

            // Refill only to the recovery watermark. Each frame carries a
            // monotonically increasing marker so FIFO corruption or stale
            // replay across recovery boundaries is observable.
            let queued = queue.occupancy().0;
            if queued < WATERMARK {
                let refill = WATERMARK - queued;
                let marker = (cycle + 1) as u32;
                let mut pcm = Vec::with_capacity(refill * 4);
                for _ in 0..refill {
                    pcm.extend_from_slice(&marker.to_le_bytes());
                }
                queue.push(&pcm).unwrap();
            }
            assert!(recovery.try_resume(queue.occupancy().0, WATERMARK));

            // Submit two transfers while retaining their completion callbacks.
            // Their callbacks are dispatched later and in alternating order.
            for _ in 0..2 {
                let mut candidate = scheduler;
                let mut requested_frames = 0usize;
                for _ in 0..8 {
                    requested_frames += candidate.next_frames(rate_hz, 125).unwrap();
                }
                let pcm = queue.take_frames(requested_frames, false)
                    .expect("watermark must contain at least two complete transfers");
                assert_eq!(pcm.len(), requested_frames * 4);
                for frame in pcm.as_chunks::<4>().0.iter() {
                    let marker = u32::from_le_bytes(*frame);
                    assert!(marker >= last_frame_marker,
                        "PCM FIFO marker regressed at cycle {cycle}");
                    last_frame_marker = marker;
                }
                scheduler = candidate;
                total_submitted_frames += requested_frames;
                active_transfers += 1;
                let delay = 1 + ((cycle + active_transfers) % 7);
                pending_callbacks.push((callback_tick + delay, (cycle % 2) as u8));
            }

            // The remaining queue is deliberately shorter than a full
            // transfer. No further submission is possible while callbacks
            // remain outstanding; an empty active ring is required before
            // underrun recovery may begin.
            let mut candidate = scheduler;
            let mut next_frames = 0usize;
            for _ in 0..8 {
                next_frames += candidate.next_frames(rate_hz, 125).unwrap();
            }
            assert!(queue.take_frames(next_frames, false).is_none());
            assert!(!should_begin_pcm_underrun_recovery(
                active_transfers, completed_transfers, false, false,
            ));

            while !pending_callbacks.is_empty() {
                callback_tick += 1;
                // Scan all callbacks rather than assuming FIFO completion order:
                // libusb callbacks may arrive out of submission order.
                while let Some(index) = pending_callbacks.iter()
                    .position(|(deadline, _)| *deadline <= callback_tick)
                {
                    pending_callbacks.swap_remove(index);
                    assert!(active_transfers > 0);
                    active_transfers -= 1;
                    completed_transfers += 1;
                }
            }

            assert_eq!(active_transfers, 0);
            assert!(should_begin_pcm_underrun_recovery(
                active_transfers, completed_transfers, false, false,
            ));
            assert!(recovery.begin_rebuffering());
            assert!(recovery.is_rebuffering());
            assert!(!recovery.try_resume(queue.occupancy().0, WATERMARK));
            assert!(queue.occupancy().0 < FRAMES_PER_TRANSFER_AT_48K * 2);
        }

        assert_eq!(active_transfers, 0);
        assert!(pending_callbacks.is_empty());
        assert_eq!(completed_transfers, (CYCLES * 2) as u64);
        assert!(total_submitted_frames > CYCLES * 80);
        assert!(queue.occupancy().0 < WATERMARK);
    }

    #[test]
    fn transfer_status_error_classification_is_independent_of_packet_metrics() {
        assert!(!super::transfer_status_failed(0));
        for status in [1, 2, 3, 4, 5, 6, -1] {
            assert!(super::transfer_status_failed(status), "status={status}");
        }
    }

    #[test]
    fn try_push_reports_full_queue_as_back_pressure_not_error() {
        let queue = PcmQueue::new(4).unwrap();
        let full = vec![0u8; PCM_QUEUE_CAPACITY_FRAMES * 4];
        assert_eq!(queue.try_push(&full), Ok(true));
        assert_eq!(queue.try_push(&[1, 2, 3, 4]), Ok(false));
        assert!(queue.try_push(&[1, 2, 3]).is_err());
        queue.take_frames(1, false).unwrap();
        assert_eq!(queue.try_push(&[1, 2, 3, 4]), Ok(true));
    }

    #[test]
    fn backpressure_push_waits_for_consumer_instead_of_failing() {
        let queue = Arc::new(PcmQueue::new(4).unwrap());
        let stop = std::sync::atomic::AtomicBool::new(false);
        let first = vec![0u8; PCM_QUEUE_CAPACITY_FRAMES * 4];
        assert_eq!(push_pcm_bytes_with_backpressure(&queue, &first, &stop), Ok(true));
        let consumer_queue = Arc::clone(&queue);
        let consumer = std::thread::spawn(move || {
            let mut taken = 0usize;
            while taken < 4_096 {
                if let Some(bytes) = consumer_queue.take_frames(512, true) {
                    taken += bytes.len() / 4;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        let second = vec![1u8; 4_096 * 4];
        assert_eq!(push_pcm_bytes_with_backpressure(&queue, &second, &stop), Ok(true));
        consumer.join().unwrap();
    }

    #[test]
    fn pcm_queue_enforces_frame_alignment_and_drains_eof() {
        let queue = PcmQueue::new(4).unwrap();
        assert!(queue.push(&[1, 2, 3]).is_err());
        queue.push(&[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        assert_eq!(queue.occupancy().0, 2);
        assert_eq!(queue.take_frames(1, false).unwrap(), [1, 2, 3, 4]);
        assert_eq!(queue.occupancy().0, 1);
        queue.finish(None);
        assert_eq!(queue.take_frames(8, true).unwrap(), [5, 6, 7, 8]);
        assert!(queue.is_drained_eof());
    }

    #[test]
    fn pcm_queue_reports_bounded_capacity_without_partial_publication() {
        let queue = PcmQueue::new(1).unwrap();
        let full = vec![0x5a; super::PCM_QUEUE_CAPACITY_FRAMES];
        queue.push(&full).unwrap();
        assert!(queue.push(&[0x6b]).is_err());
        assert_eq!(queue.occupancy().0, super::PCM_QUEUE_CAPACITY_FRAMES);
        assert_eq!(queue.take_frames(1, false).unwrap(), [0x5a]);
        assert_eq!(queue.occupancy().0, super::PCM_QUEUE_CAPACITY_FRAMES - 1);
    }

    #[test]
    fn pcm_queue_spsc_endpoints_transfer_ordered_frames_across_threads() {
        let queue = Arc::new(PcmQueue::new(4).unwrap());
        let expected: Vec<u8> = (0..(64 * 512 * 4)).map(|value| (value % 251) as u8).collect();
        let producer_queue = Arc::clone(&queue);
        let producer_data = expected.clone();
        let producer = std::thread::spawn(move || {
            for chunk in producer_data.chunks(256 * 4) {
                loop {
                    if producer_queue.push(chunk).is_ok() {
                        break;
                    }
                    std::thread::yield_now();
                }
            }
            producer_queue.finish(None);
        });

        let mut received = Vec::with_capacity(expected.len());
        loop {
            let (_, eof, _) = queue.occupancy();
            if let Some(chunk) = queue.take_frames(256, eof) {
                received.extend_from_slice(&chunk);
            } else {
                std::thread::yield_now();
            }
            if eof && queue.is_drained_eof() {
                break;
            }
        }
        producer.join().unwrap();
        assert_eq!(received, expected);
    }

    #[test]
    fn pcm_queue_variable_chunks_preserve_frame_order_across_repeated_wraparound() {
        let queue = Arc::new(PcmQueue::new(4).unwrap());
        let frame_count = 32_768usize;
        let expected: Vec<u8> = (0..frame_count * 4)
            .map(|value| ((value * 37 + value / 11) % 251) as u8)
            .collect();
        let producer_queue = Arc::clone(&queue);
        let producer_data = expected.clone();
        let producer = std::thread::spawn(move || {
            let chunk_frames = [1usize, 7, 31, 2, 127, 13, 64, 3, 251, 5, 19];
            let mut offset = 0usize;
            let mut index = 0usize;
            while offset < frame_count {
                let frames = chunk_frames[index % chunk_frames.len()]
                    .min(frame_count - offset);
                let start = offset * 4;
                let end = start + frames * 4;
                if producer_queue.push(&producer_data[start..end]).is_ok() {
                    offset += frames;
                    index += 1;
                } else {
                    std::thread::yield_now();
                }
            }
            producer_queue.finish(None);
        });

        let mut received = Vec::with_capacity(expected.len());
        let mut take_index = 0usize;
        loop {
            let (_, eof, _) = queue.occupancy();
            let requested = [3usize, 29, 1, 113, 17, 64, 5][take_index % 7];
            if let Some(chunk) = queue.take_frames(requested, eof) {
                assert_eq!(chunk.len() % 4, 0);
                received.extend_from_slice(&chunk);
                take_index += 1;
            } else {
                std::thread::yield_now();
            }
            let (queued, eof, _) = queue.occupancy();
            assert!(queued <= PCM_QUEUE_CAPACITY_FRAMES);
            if eof && queue.is_drained_eof() {
                break;
            }
        }
        producer.join().unwrap();
        assert_eq!(received, expected);
        assert_eq!(queue.metrics().3, 0);
    }

    #[test]
    fn delayed_decoder_read_observes_stop_and_retains_decoder_until_exit() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Barrier,
        };
        use std::time::Duration;

        struct DecoderLease;
        let decoder = Arc::new(std::sync::Mutex::new(DecoderLease));
        let weak_decoder = Arc::downgrade(&decoder);
        let worker_decoder = Arc::clone(&decoder);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let entered_read = Arc::new(Barrier::new(2));
        let release_read = Arc::new(Barrier::new(2));
        let worker_entered = Arc::clone(&entered_read);
        let worker_release = Arc::clone(&release_read);

        let worker = std::thread::spawn(move || {
            read_decoder_chunk_if_running(&worker_stop, || {
                let _decoder_guard = worker_decoder.lock().unwrap();
                worker_entered.wait();
                worker_release.wait();
                Ok::<_, ()>(vec![1, 2, 3])
            })
        });

        entered_read.wait();
        stop.store(true, Ordering::Release);
        drop(decoder);
        assert!(weak_decoder.upgrade().is_some());

        release_read.wait();
        assert!(worker.join().unwrap().is_none());
        assert!(weak_decoder.upgrade().is_none());
        std::thread::sleep(Duration::from_millis(1));
    }

    #[test]
    fn pcm_producer_backpressure_exits_promptly_after_stop_request() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Barrier,
        };
        use std::time::Duration;

        let queue = Arc::new(PcmQueue::new(1).unwrap());
        queue.push(&vec![0; PCM_QUEUE_CAPACITY_FRAMES]).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let started = Arc::new(Barrier::new(2));

        let worker_queue = Arc::clone(&queue);
        let worker_stop = Arc::clone(&stop);
        let worker_started = Arc::clone(&started);
        let worker = std::thread::spawn(move || {
            worker_started.wait();
            push_pcm_bytes_with_backpressure(&worker_queue, &[1], &worker_stop)
        });

        started.wait();
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(queue.occupancy().0, PCM_QUEUE_CAPACITY_FRAMES);
        stop.store(true, Ordering::Release);

        assert!(!worker.join().unwrap().unwrap());
        assert_eq!(queue.occupancy().0, PCM_QUEUE_CAPACITY_FRAMES);
    }

    #[test]
    fn producer_spawn_failure_drops_unstarted_worker_captures() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        struct DropFlag(Arc<AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }

        let dropped = Arc::new(AtomicBool::new(false));
        let capture = DropFlag(Arc::clone(&dropped));
        let result = super::spawn_pcm_producer_worker(
            |worker| {
                // Model Builder::spawn returning an OS thread-creation error.
                drop(worker);
                Err(std::io::Error::other("simulated thread creation failure"))
            },
            move || drop(capture),
        );

        assert!(result.is_err());
        assert!(dropped.load(Ordering::Acquire));
    }

    #[test]
    fn producer_panic_publishes_terminal_error_and_preserves_queued_pcm() {
        use std::sync::Arc;

        let queue = Arc::new(PcmQueue::new(2).unwrap());
        queue.push(&[1, 2, 3, 4]).unwrap();
        let worker_queue = Arc::clone(&queue);
        let worker = std::thread::spawn(move || {
            super::run_pcm_producer_worker(&worker_queue, || {
                panic!("simulated decoder producer panic");
            });
        });

        worker.join().expect("panic must be contained by producer boundary");
        let (queued, eof, error) = queue.occupancy();
        assert_eq!(queued, 2);
        assert!(eof);
        assert_eq!(error.as_deref(), Some("USB PCM decoder producer panicked"));
        assert_eq!(queue.take_frames(2, true).unwrap(), [1, 2, 3, 4]);
        assert!(queue.is_drained_eof());
    }

    #[test]
    fn pcm_queue_rejects_writes_after_eof_without_corrupting_queued_frames() {
        let queue = PcmQueue::new(2).unwrap();
        queue.push(&[1, 2, 3, 4]).unwrap();
        queue.finish(None);
        assert!(queue.push(&[5, 6]).is_err());
        assert_eq!(queue.occupancy().0, 2);
        assert_eq!(queue.take_frames(2, true).unwrap(), [1, 2, 3, 4]);
        assert!(queue.is_drained_eof());
    }

    #[test]
    fn pcm_queue_preserves_terminal_decoder_error() {
        let queue = PcmQueue::new(2).unwrap();
        queue.push(&[1, 2]).unwrap();
        queue.finish(Some("decoder failure".into()));
        let (_, eof, error) = queue.occupancy();
        assert!(eof);
        assert_eq!(error.as_deref(), Some("decoder failure"));
        assert_eq!(queue.take_frames(1, true).unwrap(), [1, 2]);
        assert!(queue.is_drained_eof());
    }

    #[test]
    fn producer_failure_transitions_stream_to_terminal_cancellation() {
        use std::sync::atomic::{AtomicI32, Ordering};

        let error = std::sync::Mutex::new(String::new());
        let status = AtomicI32::new(0);
        let queue = PcmQueue::new(2).unwrap();
        queue.finish(Some("USB PCM decoder producer panicked".into()));

        let (_, _, producer_error) = queue.occupancy();
        assert!(super::propagate_pcm_producer_error(
            &error,
            &status,
            producer_error,
        ));
        assert_eq!(status.load(Ordering::Acquire), -1);
        assert_eq!(
            error.lock().unwrap().as_str(),
            "USB PCM decoder producer failed: USB PCM decoder producer panicked",
        );

        // A terminal stream status prevents the submit worker from refilling
        // the ring; its normal cancellation path drains submitted callbacks.
        assert!(status.load(Ordering::Acquire) < 0);
        assert!(!super::propagate_pcm_producer_error(
            &error,
            &status,
            Some("late secondary producer error".into()),
        ));
        assert_eq!(
            error.lock().unwrap().as_str(),
            "USB PCM decoder producer failed: USB PCM decoder producer panicked",
        );
    }

    #[test]
    fn producer_failure_cancels_audio_and_feedback_and_waits_for_all_callbacks() {
        use std::sync::atomic::{AtomicI32, Ordering};
        use std::sync::Mutex;
        use std::time::Duration;

        let queue = PcmQueue::new(2).unwrap();
        queue.finish(Some("USB PCM decoder producer panicked".into()));
        let error = Mutex::new(String::new());
        let status = AtomicI32::new(0);

        let (_, _, producer_error) = queue.occupancy();
        assert!(super::propagate_pcm_producer_error(
            &error,
            &status,
            producer_error,
        ));
        assert_eq!(status.load(Ordering::Acquire), -1);

        // A failed stream is a hard barrier against refilling the audio ring.
        assert!(!crate::usb_isochronous::audio_submission_allowed(
            false, false, false, false, status.load(Ordering::Acquire) < 0,
        ));

        // Cancellation requests (including NOT_FOUND) do not complete callbacks.
        let mut audio_submitted = [true, true, false, true];
        let mut feedback_submitted = true;
        for result in [0, -5] {
            assert_eq!(crate::usb_isochronous::cancellation_request_error(result), None);
            assert!(!crate::usb_isochronous::all_transfer_callbacks_observed(
                audio_submitted,
                feedback_submitted,
            ));
        }

        // Out-of-order audio and feedback callbacks are all required before release.
        audio_submitted[1] = false;
        assert!(!crate::usb_isochronous::all_transfer_callbacks_observed(
            audio_submitted,
            feedback_submitted,
        ));
        feedback_submitted = false;
        assert!(!crate::usb_isochronous::all_transfer_callbacks_observed(
            audio_submitted,
            feedback_submitted,
        ));
        audio_submitted[0] = false;
        assert!(!crate::usb_isochronous::all_transfer_callbacks_observed(
            audio_submitted,
            feedback_submitted,
        ));
        audio_submitted[3] = false;
        let callbacks_observed = crate::usb_isochronous::all_transfer_callbacks_observed(
            audio_submitted,
            feedback_submitted,
        );
        assert!(callbacks_observed);
        assert_eq!(
            crate::usb_isochronous::transfer_drain_state(
                callbacks_observed,
                Duration::from_secs(3),
                Duration::from_secs(2),
            ),
            crate::usb_isochronous::TransferDrainState::Drained,
        );

        // If any callback is still outstanding at the deadline, resources are retained.
        assert_eq!(
            crate::usb_isochronous::transfer_drain_state(
                false,
                Duration::from_secs(2),
                Duration::from_secs(2),
            ),
            crate::usb_isochronous::TransferDrainState::TimedOutRetain,
        );
        assert_eq!(error.lock().unwrap().as_str(), "USB PCM decoder producer failed: USB PCM decoder producer panicked");
    }

}