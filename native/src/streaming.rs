use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
#[cfg(target_os = "android")]
use std::io::ErrorKind;
#[cfg(target_os = "android")]
use std::time::Duration;
#[cfg(target_os = "android")]
use std::time::Instant;
use std::collections::HashMap;
#[cfg(target_os = "android")]
use crate::write_text_to_java;
use std::sync::{Arc, Mutex, OnceLock};
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
#[cfg(target_os = "android")]
use std::thread::{self, JoinHandle};
#[cfg(target_os = "android")]
use crate::playback_session::session_ref;
use std::os::fd::FromRawFd;

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}
#[cfg(target_os = "android")]
use std::io::{Seek, SeekFrom};

use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong};
use jni::EnvUnowned;
#[cfg(target_os = "android")]
use jni::sys::jstring;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia_opus::OpusDecoder;
#[cfg(target_os = "android")]
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::formats::probe::Hint;

#[cfg(target_os = "android")]
static AAUDIO_TYPED_BUFFER_GROWTH_EVENTS: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "android")]
static AAUDIO_TYPED_BUFFER_PEAK_CAPACITY: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "android")]
static AAUDIO_BYTE_BUFFER_GROWTH_EVENTS: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "android")]
static AAUDIO_BYTE_BUFFER_PEAK_CAPACITY: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "android")]
static AAUDIO_BUFFER_CHUNKS: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "android")]
fn reset_aaudio_buffer_growth_diagnostics() {
    AAUDIO_TYPED_BUFFER_GROWTH_EVENTS.store(0, Ordering::Release);
    AAUDIO_TYPED_BUFFER_PEAK_CAPACITY.store(0, Ordering::Release);
    AAUDIO_BYTE_BUFFER_GROWTH_EVENTS.store(0, Ordering::Release);
    AAUDIO_BYTE_BUFFER_PEAK_CAPACITY.store(0, Ordering::Release);
    AAUDIO_BUFFER_CHUNKS.store(0, Ordering::Release);
}

/// Returns worker-side allocation-growth counters for the active AAudio session.
/// Capacities are measured in typed samples and encoded bytes respectively.
#[cfg(target_os = "android")]
pub(super) fn aaudio_buffer_growth_diagnostics() -> [u64; 5] {
    [
        AAUDIO_TYPED_BUFFER_GROWTH_EVENTS.load(Ordering::Acquire),
        AAUDIO_TYPED_BUFFER_PEAK_CAPACITY.load(Ordering::Acquire),
        AAUDIO_BYTE_BUFFER_GROWTH_EVENTS.load(Ordering::Acquire),
        AAUDIO_BYTE_BUFFER_PEAK_CAPACITY.load(Ordering::Acquire),
        AAUDIO_BUFFER_CHUNKS.load(Ordering::Acquire),
    ]
}

#[cfg(target_os = "android")]
fn record_aaudio_buffer_capacities(
    typed_before: usize,
    typed_after: usize,
    bytes_before: usize,
    bytes_after: usize,
) {
    if typed_after > typed_before {
        AAUDIO_TYPED_BUFFER_GROWTH_EVENTS.fetch_add(1, Ordering::Relaxed);
    }
    if bytes_after > bytes_before {
        AAUDIO_BYTE_BUFFER_GROWTH_EVENTS.fetch_add(1, Ordering::Relaxed);
    }
    AAUDIO_TYPED_BUFFER_PEAK_CAPACITY.fetch_max(typed_after as u64, Ordering::Relaxed);
    AAUDIO_BYTE_BUFFER_PEAK_CAPACITY.fetch_max(bytes_after as u64, Ordering::Relaxed);
}

fn alac_magic_cookie(extra_data: Option<&[u8]>) -> Option<&[u8]> {
    let cookie = extra_data?;
    // Symphonia's ALAC decoder accepts the 24-byte mandatory configuration
    // or the 48-byte configuration with optional channel-layout information.
    matches!(cookie.len(), 24 | 48).then_some(cookie)
}

fn alac_channel_count(extra_data: Option<&[u8]>) -> Option<usize> {
    let channels = *alac_magic_cookie(extra_data)?.get(9)? as usize;
    (1..=8).contains(&channels).then_some(channels)
}

fn alac_bit_depth(extra_data: Option<&[u8]>) -> Option<u8> {
    let bit_depth = *alac_magic_cookie(extra_data)?.get(5)?;
    matches!(bit_depth, 16 | 20 | 24 | 32).then_some(bit_depth)
}


/// True once enough PCM is queued, or a short track has reached EOF with
/// its remaining PCM already available to the output callback.
fn stream_prebuffer_ready(queued_frames: usize, minimum_frames: usize, pump_status: i32) -> bool {
    queued_frames >= minimum_frames || (pump_status == 1 && queued_frames > 0)
}

fn milliseconds_to_frames(milliseconds: u64, sample_rate: usize) -> u64 {
    ((milliseconds as u128 * sample_rate as u128) / 1000)
        .min(u64::MAX as u128) as u64
}

/// Converts a container timestamp to milliseconds without floating-point rounding.
fn timestamp_to_milliseconds(
    timestamp: u64,
    time_base: Option<symphonia::core::units::TimeBase>,
    fallback_ms: u64,
) -> u64 {
    let Some(time_base) = time_base else {
        return fallback_ms;
    };
    (u128::from(timestamp)
        .saturating_mul(u128::from(time_base.numer.get()))
        .saturating_mul(1_000)
        / u128::from(time_base.denom.get()))
        .min(u128::from(u64::MAX)) as u64
}

/// Converts an absolute seek timestamp into the output-frame window of a segment.
fn aaudio_seek_frame_window(
    actual_ms: u64,
    segment_start_ms: u64,
    segment_end_ms: Option<u64>,
    output_rate: usize,
) -> (u64, Option<u64>) {
    let relative_target_ms = actual_ms.saturating_sub(segment_start_ms);
    let target_frame = milliseconds_to_frames(relative_target_ms, output_rate);
    let remaining_frames = segment_end_ms.map(|end_ms| {
        let segment_end_frame = milliseconds_to_frames(
            end_ms.saturating_sub(segment_start_ms),
            output_rate,
        );
        segment_end_frame.saturating_sub(target_frame)
    });
    (target_frame, remaining_frames)
}

#[cfg(test)]
fn presentation_frame_count(
    decoded_frames: Option<u64>,
    encoder_delay: Option<u32>,
    encoder_padding: Option<u32>,
) -> Option<u64> {
    decoded_frames.map(|frames| {
        frames
            .saturating_sub(u64::from(encoder_delay.unwrap_or(0)))
            .saturating_sub(u64::from(encoder_padding.unwrap_or(0)))
    })
}

#[cfg(test)]
fn presentation_duration_ms(
    decoded_frames: Option<u64>,
    encoder_delay: Option<u32>,
    encoder_padding: Option<u32>,
    sample_rate: u32,
) -> u64 {
    if sample_rate == 0 {
        return 0;
    }

    presentation_frame_count(decoded_frames, encoder_delay, encoder_padding)
        .map(|frames| {
            ((frames as u128 * 1000) / u128::from(sample_rate))
                .min(u64::MAX as u128) as u64
        })
        .unwrap_or(0)
}



/// Positional file reader: independent cursors without changing the shared
/// Android document descriptor offset. This permits deterministic DSD seek/reopen.
struct PositionalFileReader {
    file: File,
    offset: u64,
}

impl PositionalFileReader {
    fn new(file: File) -> Self { Self { file, offset: 0 } }
}

impl Read for PositionalFileReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read_at(output, self.offset)?;
        self.offset = self.offset.saturating_add(read as u64);
        Ok(read)
    }
}

pub(super) struct StreamDecoder {
    format: Option<Box<dyn FormatReader>>,
    decoder: Option<Box<dyn AudioDecoder>>,
    wavpack: Option<crate::wavpack::WavpackDecoder>,
    dsd_source: Option<File>,
    dsd_reader: Option<crate::dsd_file_reader::DsdFileReader<PositionalFileReader>>,
    dsd_pcm_producer: Option<crate::dsd_pipeline::DsdPcmByteProducer<PositionalFileReader>>,
    dsd_output_format: Option<crate::pcm_format::PcmFormat>,
    dsd_usb_producer: Option<crate::dsd_pipeline::DsdUsbByteProducer<PositionalFileReader>>,
    dsd_usb_plan: Option<crate::dsd_pipeline::DsdUsbOutputPlan>,
    dsd_usb_pending_bytes: Vec<u8>,
    dsd_dither_seed: u64,
    dsd_pending_bytes: Vec<u8>,
    dsd_eof: bool,
    dsd_rate: u32,
    dsd_default_pcm_rate: usize,
    dsd_position_frames: u64,
    dsd_position_source_samples: u64,
    dsd_position_ms: u64,
    dsd_pending_seek_ms: u64,
    track_id: u32,
    source_rate: usize,
    source_bits: u8,
    source_data_format: u8,
    channels: usize,
    usb_pending: Option<crate::pcm_format::UsbPcmSamples>,
    eof: bool,
    duration_ms: u64,
    time_base: Option<symphonia::core::units::TimeBase>,
    discard_source_frames: u64,
    consecutive_decode_errors: u32,
    #[cfg(target_os = "android")]
    replay_gain_metadata: crate::replay_gain::ReplayGainMetadata,
}

/// Read standard ReplayGain tags from a duplicated descriptor before the decoder
/// starts consuming the stream. Lofty normalizes ID3 TXXX, Vorbis comments and
/// MP4 freeform metadata into the same ItemKey values.
fn apply_stream_replay_gain(
    samples: &mut crate::pcm_format::UsbPcmSamples,
    metadata: crate::replay_gain::ReplayGainMetadata,
    settings: crate::replay_gain::ReplayGainSettings,
) -> Result<(), &'static str> {
    let plan = metadata.plan(settings);
    crate::pcm_format::apply_replay_gain(samples, plan.linear_gain)
}

#[cfg(target_os = "android")]
fn read_replay_gain_metadata(fd: i32) -> crate::replay_gain::ReplayGainMetadata {
    let duplicate = unsafe { libc::dup(fd) };
    if duplicate < 0 {
        return crate::replay_gain::ReplayGainMetadata::default();
    }

    let mut file = unsafe { File::from_raw_fd(duplicate) };
    // dup() shares the underlying file offset. Rewind before parsing and restore
    // it afterward so Symphonia always starts from the beginning of the asset.
    let _ = file.seek(SeekFrom::Start(0));
    let metadata = lofty::read_from(&mut file)
        .ok()
        .and_then(|tagged| {
            use lofty::file::TaggedFileExt;
            use lofty::tag::ItemKey;
            let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
            Some(crate::replay_gain::ReplayGainMetadata::from_values(
                tag.get_string(ItemKey::ReplayGainTrackGain),
                tag.get_string(ItemKey::ReplayGainTrackPeak),
                tag.get_string(ItemKey::ReplayGainAlbumGain),
                tag.get_string(ItemKey::ReplayGainAlbumPeak),
            ))
        })
        .unwrap_or_default();
    let _ = file.seek(SeekFrom::Start(0));

    // One structured record per opened decoder, not per PCM chunk.
    let settings = crate::replay_gain::settings();
    let plan = metadata.plan(settings);
    let (selected_gain, selected_peak, selected_preamp, source) = match settings.mode {
        crate::replay_gain::ReplayGainMode::Off => (None, None, 0.0, "off"),
        crate::replay_gain::ReplayGainMode::Track => (
            metadata.track_gain_db, metadata.track_peak,
            if metadata.track_gain_db.is_some() { settings.track_preamp_db } else { settings.non_replaygain_preamp_db },
            if metadata.track_gain_db.is_some() { "track_metadata" } else { "non_replaygain_fallback" },
        ),
        crate::replay_gain::ReplayGainMode::Album => {
            let gain = metadata.album_gain_db.or(metadata.track_gain_db);
            let peak = metadata.album_peak.or(metadata.track_peak);
            (
                gain, peak,
                if gain.is_some() { settings.album_preamp_db } else { settings.non_replaygain_preamp_db },
                if metadata.album_gain_db.is_some() { "album_metadata" }
                    else if metadata.track_gain_db.is_some() { "track_metadata_fallback" }
                    else { "non_replaygain_fallback" },
            )
        }
    };
    let message = std::ffi::CString::new(format!(
        "mode={:?} source={} tagGainDb={} selectedPreampDb={:.2} nonReplayGainPreampDb={:.2} peak={} effectiveGainDb={:.2} linearGain={:.6} peakLimitApplied={} preventClipping={}",
        settings.mode,
        source,
        selected_gain.map(|v| format!("{v:.2}")).unwrap_or_else(|| "missing".to_string()),
        selected_preamp,
        settings.non_replaygain_preamp_db,
        selected_peak.map(|v| format!("{v:.6}")).unwrap_or_else(|| "missing".to_string()),
        plan.gain_db,
        plan.linear_gain,
        plan.peak_limit_applied,
        settings.prevent_clipping,
    )).unwrap_or_default();
    let tag = b"FloweryReplayGain\\0";
    unsafe {
        __android_log_write(4, tag.as_ptr().cast(), message.as_ptr());
    }
    metadata
}

fn gapless_format_options() -> FormatOptions {
    // Symphonia 0.6 carries gapless trim metadata on packets/tracks.
    FormatOptions::default()
}

impl StreamDecoder {
    fn new(fd: i32, correction_fd: i32, extension: &str) -> Result<Self,String> {
        #[cfg(target_os = "android")]
        let replay_gain_metadata = read_replay_gain_metadata(fd);

        let normalized_extension = extension.trim_start_matches('.').to_ascii_lowercase();
        if normalized_extension == "wv" {
            let wavpack = crate::wavpack::WavpackDecoder::new(fd, correction_fd)?;
            let source_rate = wavpack.sample_rate();
            let channels = wavpack.channels();
            let source_bits = wavpack.bits_per_sample();
            let source_data_format = wavpack.data_format();
            let duration_ms = wavpack.duration_ms();
            return Ok(Self {
                format: None,
                decoder: None,
                wavpack: Some(wavpack),
                dsd_source: None, dsd_reader: None, dsd_pcm_producer: None,
                dsd_output_format: None, dsd_usb_producer: None, dsd_usb_plan: None,
                dsd_usb_pending_bytes: Vec::new(), dsd_dither_seed: 0,
                dsd_pending_bytes: Vec::new(), dsd_eof: false, dsd_rate: 0,
                dsd_default_pcm_rate: 0, dsd_position_frames: 0,
                dsd_position_source_samples: 0, dsd_position_ms: 0,
                dsd_pending_seek_ms: 0, track_id: 0, source_rate,
                source_bits, source_data_format, channels, usb_pending: None,
                eof: false, duration_ms, time_base: None,
                discard_source_frames: 0, consecutive_decode_errors: 0,
                #[cfg(target_os = "android")]
                replay_gain_metadata,
            });
        }
        if matches!(normalized_extension.as_str(), "dsf" | "dff") {
            let duplicate = unsafe { libc::dup(fd) };
            if duplicate < 0 {
                return Err("Unable to duplicate the selected DSD document descriptor".into());
            }
            let source = unsafe { File::from_raw_fd(duplicate) };
            let reader = crate::dsd_file_reader::DsdFileReader::new(
                PositionalFileReader::new(source.try_clone().map_err(|error| error.to_string())?)
            )?;
            let dsd_rate = reader.sample_rate();
            let channels = reader.channels();
            let duration_ms = if dsd_rate == 0 { 0 } else {
                (u128::from(reader.sample_count()) * 1_000 / u128::from(dsd_rate))
                    .min(u128::from(u64::MAX)) as u64
            };
            let default_converter = crate::dsd_engine::DsdPcmConverter::new(
                dsd_rate, channels, 96_000, 24, 0,
            )?;
            let output_rate = default_converter.output_rate() as usize;
            return Ok(Self {
                format: None,
                decoder: None,
                wavpack: None,
                dsd_source: Some(source),
                dsd_reader: Some(reader),
                dsd_pcm_producer: None,
                dsd_output_format: None,
                dsd_usb_producer: None,
                dsd_usb_plan: None,
                dsd_usb_pending_bytes: Vec::new(),
                dsd_dither_seed: 0,
                dsd_pending_bytes: Vec::new(),
                dsd_eof: false,
                dsd_rate,
                dsd_default_pcm_rate: output_rate,
                dsd_position_frames: 0,
                dsd_position_source_samples: 0,
                dsd_position_ms: 0,
                dsd_pending_seek_ms: 0,
                track_id: 0,
                source_rate: output_rate,
                source_bits: 24,
                source_data_format: 1,
                channels,
                usb_pending: None,
                eof: false,
                duration_ms,
                time_base: None,
                discard_source_frames: 0,
                consecutive_decode_errors: 0,
                #[cfg(target_os = "android")]
                replay_gain_metadata,
            });
        }
        let duplicate = unsafe { libc::dup(fd) };
        if duplicate < 0 { return Err("Unable to duplicate the selected document descriptor".into()); }
        let file = unsafe { File::from_raw_fd(duplicate) };
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if !extension.is_empty() { hint.with_extension(extension.trim_start_matches('.')); }
        let probed = symphonia::default::get_probe().probe(&hint, source, gapless_format_options(), MetadataOptions::default())
            .map_err(|e| format!("Unable to open audio stream: {e}"))?;
        let format = probed;
        let track = format.default_track(symphonia::core::formats::TrackType::Audio).ok_or("No default audio track found")?;
        let track_id = track.id;
        let codec_params = track.codec_params.as_ref().ok_or("Audio codec parameters are unavailable")?;
        let params = codec_params.audio().ok_or("Selected track does not contain audio codec parameters")?.clone();
        let time_base = track.time_base;
        let source_rate = params.sample_rate.ok_or("Audio sample rate is unavailable")? as usize;
        let source_data_format = if matches!(params.codec,
            symphonia::core::codecs::audio::well_known::CODEC_ID_MP3
                | symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS
        ) {
            // MP3 and Opus decoders produce f32 PCM, even when codec metadata
            // does not declare a sample format.
            3 // UAC IEEE_FLOAT
        } else if matches!(
            params.codec,
            symphonia::core::codecs::audio::well_known::CODEC_ID_FLAC | symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC
        ) {
            // Symphonia exposes FLAC and ALAC decoded integer samples as
            // left-aligned i32, independent of the encoded bit depth.
            1
        } else {
            match params.sample_format {
                Some(symphonia::core::audio::sample::SampleFormat::U8) => 2, // UAC PCM8
                Some(symphonia::core::audio::sample::SampleFormat::S16)
                | Some(symphonia::core::audio::sample::SampleFormat::S24)
                | Some(symphonia::core::audio::sample::SampleFormat::S32) => 1, // UAC PCM
                Some(symphonia::core::audio::sample::SampleFormat::F32) => 3, // UAC IEEE_FLOAT
                Some(symphonia::core::audio::sample::SampleFormat::F64) => 4, // not a standard UAC Type I float format
                _ => 0, // unknown or unsupported typed output; never guess
            }
        };
        let source_bits = if params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_PCM_F32LE {
            32
        } else if params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC {
            // MP4/M4A ALAC tracks commonly omit bits_per_sample from the
            // container parameters. The mandatory magic cookie stores the
            // encoded PCM depth at byte 5.
            alac_bit_depth(params.extra_data.as_deref())
                .or_else(|| params.bits_per_coded_sample.or(params.bits_per_sample)
                    .map(|bits| bits.min(u8::MAX as u32) as u8))
                .unwrap_or(0)
        } else if params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_MP3 {
            // MP3 decodes to IEEE-float PCM in Symphonia; this is the decoded
            // output width, not a claim about the lossy source's quantization.
            32
        } else {
            params.bits_per_coded_sample.or(params.bits_per_sample).unwrap_or(0).min(u8::MAX as u32) as u8
        };
        // CodecParameters::n_frames includes the encoded stream extent. Delay and
        // padding identify decoded frames that must not contribute to presentation time.
        // Symphonia 0.6 Track::num_frames already excludes encoder delay
        // and padding, unlike the legacy CodecParameters::n_frames field.
        let duration_ms = track.num_frames.map(|frames| {
            ((u128::from(frames) * 1000) / u128::from(source_rate as u32))
                .min(u128::from(u64::MAX)) as u64
        }).unwrap_or(0);
        // Some MP4/M4A ALAC tracks expose neither a channel bitmask nor a
        // channel layout in Symphonia's track parameters. The mandatory ALAC
        // magic-cookie configuration still declares the channel count.
        let channels = params.channels.as_ref().map(|channels| channels.count())
            .or_else(|| {
                (params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC)
                    .then(|| alac_channel_count(params.extra_data.as_deref()))
                    .flatten()
            })
            .ok_or("Audio channel layout is unavailable in track metadata and codec configuration")?;
        if channels == 0 || channels > 8 { return Err(format!("Audio stream channel count is outside the supported 1–8 channel envelope: {channels}")); }
        let mut codec_registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut codec_registry);
        codec_registry.register_audio_decoder_at_tier::<OpusDecoder>(Tier::Fallback);
        let decoder = Some(codec_registry.make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|error| format!("Unsupported audio codec: {error}"))?);
        Ok(Self {
            format: Some(format), decoder, wavpack: None,
            dsd_source: None, dsd_reader: None, dsd_pcm_producer: None,
            dsd_output_format: None, dsd_usb_producer: None, dsd_usb_plan: None,
            dsd_usb_pending_bytes: Vec::new(), dsd_dither_seed: 0,
            dsd_pending_bytes: Vec::new(), dsd_eof: false, dsd_rate: 0, dsd_default_pcm_rate: 0,
            dsd_position_frames: 0, dsd_position_source_samples: 0, dsd_position_ms: 0, dsd_pending_seek_ms: 0,
            track_id, source_rate, source_bits, source_data_format, channels,
            usb_pending: None, eof: false,
            duration_ms, time_base, discard_source_frames: 0,
            consecutive_decode_errors: 0,
            #[cfg(target_os = "android")]
            replay_gain_metadata,
        })
    }

    pub(super) fn seek_to(&mut self, position_ms: u64) -> Result<u64,String> {
        let requested_ms = if self.duration_ms > 0 { position_ms.min(self.duration_ms) } else { position_ms };
        if let Some(wavpack) = self.wavpack.as_mut() {
            let actual_ms = wavpack.seek_to_ms(requested_ms)?;
            self.usb_pending = None;
            self.eof = false;
            self.discard_source_frames = 0;
            self.consecutive_decode_errors = 0;
            return Ok(actual_ms);
        }
        if self.dsd_source.is_some() {
            self.seek_dsd_to(requested_ms)?;
            return Ok(self.dsd_position_ms);
        }
        let format = self.format.as_mut().ok_or("No container reader is configured for this stream")?;
        let seeked = format.seek(
            SeekMode::Accurate,
            SeekTo::Time { time: symphonia::core::units::Time::from_millis_u64(requested_ms), track_id: Some(self.track_id) }
        ).map_err(|e| format!("Container seek failed: {e}"))?;
        if let Some(decoder) = self.decoder.as_mut() { decoder.reset(); }
        self.usb_pending = None;
        self.eof = false;
        self.consecutive_decode_errors = 0;
        let actual_ms = u64::try_from(seeked.actual_ts.get())
            .ok()
            .map(|timestamp| timestamp_to_milliseconds(timestamp, self.time_base, requested_ms))
            .unwrap_or(requested_ms);
        let actual_source_frames = milliseconds_to_frames(actual_ms, self.source_rate);
        let requested_source_frames = milliseconds_to_frames(requested_ms, self.source_rate);
        self.discard_source_frames = requested_source_frames.saturating_sub(actual_source_frames);
        Ok(requested_ms)
    }


    pub(super) fn is_dsd(&self) -> bool { self.dsd_source.is_some() }

    pub(super) fn dsd_source_info(&self) -> Option<(u32, usize, u64)> {
        self.dsd_source.as_ref()?;
        Some((self.dsd_rate, self.channels, self.duration_ms))
    }

    fn make_dsd_reader(&self) -> Result<crate::dsd_file_reader::DsdFileReader<PositionalFileReader>, String> {
        let source = self.dsd_source.as_ref().ok_or("Stream is not a DSD source")?;
        let file = source.try_clone().map_err(|error| error.to_string())?;
        crate::dsd_file_reader::DsdFileReader::new(PositionalFileReader::new(file))
    }

    pub(super) fn configure_dsd_pcm_output(
        &mut self,
        format: crate::pcm_format::PcmFormat,
        dither_seed: u64,
    ) -> Result<(), String> {
        self.dsd_usb_producer = None;
        self.dsd_usb_plan = None;
        self.dsd_usb_pending_bytes.clear();
        self.source_rate = self.dsd_default_pcm_rate;
        if self.dsd_source.is_some() {
            self.source_bits = 24;
            self.source_data_format = 1;
        }
        if self.dsd_pcm_producer.is_some() && self.dsd_output_format == Some(format) {
            return Ok(());
        }
        self.dsd_pending_bytes.clear();
        let reader = match self.dsd_reader.take() {
            Some(reader) => reader,
            None => self.make_dsd_reader()?,
        };
        let mut producer = crate::dsd_pipeline::DsdPcmByteProducer::from_dsd_reader(
            reader, format, dither_seed,
        )?;
        let seek_source_samples = if self.dsd_pending_seek_ms > 0 {
            (u128::from(self.dsd_pending_seek_ms) * u128::from(self.dsd_rate) / 1_000)
                .min(u128::from(u64::MAX)) as u64
        } else {
            self.dsd_position_source_samples
        };
        let seek_frames = if self.dsd_rate == 0 {
            0
        } else {
            ((u128::from(seek_source_samples) * u128::from(format.sample_rate)
                + u128::from(self.dsd_rate) - 1)
                / u128::from(self.dsd_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        let frame_bytes = usize::from(format.channels) * usize::from(format.subslot_bytes);
        if frame_bytes == 0 { return Err("DSD PCM output frame size is zero".into()); }
        let mut frames_to_skip = seek_frames;
        let mut pending = Vec::new();
        while frames_to_skip > 0 {
            let Some(bytes) = producer.next_bytes()? else { break; };
            if bytes.len() % frame_bytes != 0 {
                return Err("DSD PCM seek encountered an incomplete output frame".into());
            }
            let chunk_frames = (bytes.len() / frame_bytes) as u64;
            if chunk_frames <= frames_to_skip {
                frames_to_skip -= chunk_frames;
            } else {
                let skip_bytes = frames_to_skip as usize * frame_bytes;
                pending.extend_from_slice(&bytes[skip_bytes..]);
                frames_to_skip = 0;
            }
        }
        self.dsd_pcm_producer = Some(producer);
        self.dsd_output_format = Some(format);
        self.dsd_dither_seed = dither_seed;
        self.dsd_pending_bytes = pending;
        self.dsd_eof = false;
        self.dsd_position_frames = seek_frames.saturating_sub(frames_to_skip);
        self.dsd_position_source_samples = if format.sample_rate == 0 {
            0
        } else {
            (u128::from(self.dsd_position_frames) * u128::from(self.dsd_rate)
                / u128::from(format.sample_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        self.dsd_position_ms = if self.dsd_rate == 0 { 0 } else {
            (u128::from(self.dsd_position_source_samples) * 1_000 / u128::from(self.dsd_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        self.dsd_pending_seek_ms = 0;
        Ok(())
    }

    pub(super) fn configure_dsd_usb_output(
        &mut self,
        data_format: u8,
        output_rate: u32,
        channels: u8,
        valid_bits: u8,
        subslot_bytes: u8,
    ) -> Result<(), String> {
        if self.dsd_source.is_none() {
            return Err("Direct DSD USB transport requires a DSF or DFF source".into());
        }
        if usize::from(channels) != self.channels {
            return Err("DSD source channel count does not match the USB DSD alternate".into());
        }
        let plan = match data_format {
            4 => {
                if valid_bits != 64 || subslot_bytes != 8 || !self.dsd_rate.is_multiple_of(64)
                    || output_rate != self.dsd_rate / 64
                {
                    return Err("Native DSD requires the negotiated UAC3 64-bit slot and DSD/64 clock".into());
                }
                crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac3(
                    crate::dsd_usb_transport::NativeDsdUac3Plan {
                        interface_number: 0,
                        alternate_setting: 0,
                        endpoint_address: 0x01,
                        channels: self.channels,
                        dsd_rate: self.dsd_rate,
                        transport_rate: output_rate,
                    },
                )
            }
            5 => {
                if valid_bits != 24 || !matches!(subslot_bytes, 3 | 4)
                    || !self.dsd_rate.is_multiple_of(16)
                    || output_rate != self.dsd_rate / 16
                {
                    return Err("DoP requires an authorized 24-bit PCM subslot and DSD/16 carrier clock".into());
                }
                crate::dsd_pipeline::DsdUsbOutputPlan::Dop(
                    crate::dsd_usb_transport::DopUsbPlan {
                        interface_number: 0,
                        alternate_setting: 0,
                        endpoint_address: 0x01,
                        channels: self.channels,
                        dsd_rate: self.dsd_rate,
                        carrier_rate: output_rate,
                        subslot_bytes: usize::from(subslot_bytes),
                    },
                )
            }
            _ => return Err("Unknown direct DSD USB transport mode".into()),
        };
        self.configure_dsd_usb_plan(plan)
    }

    pub(super) fn configure_dsd_usb_output_with_uac2_profile(
        &mut self,
        output_rate: u32,
        channels: u8,
        valid_bits: u8,
        subslot_bytes: u8,
        endpoint_address: u8,
        profile: crate::dsd_uac2_profiles::Uac2NativeDsdProfile,
    ) -> Result<(), String> {
        if self.dsd_source.is_none() {
            return Err("Direct DSD USB transport requires a DSF or DFF source".into());
        }
        if usize::from(channels) != self.channels
            || channels != profile.channels
            || valid_bits != profile.bit_resolution
            || subslot_bytes != profile.subslot_bytes
            || endpoint_address & 0x80 != 0 || endpoint_address & 0x0f == 0
        {
            return Err("UAC2 metadata profile does not match the active DSD source or USB transport tuple".into());
        }
        let divisor = u32::from(profile.clock_divisor);
        if divisor == 0 || self.dsd_rate == 0 || !self.dsd_rate.is_multiple_of(divisor)
            || output_rate != self.dsd_rate / divisor
        {
            return Err("UAC2 profile clock divisor does not match the DSD source and negotiated transport rate".into());
        }
        let plan = crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac2(
            crate::dsd_uac2_profiles::Uac2NativeDsdPlan {
                profile,
                dsd_rate: self.dsd_rate,
                transport_rate: output_rate,
                endpoint_address,
            },
        );
        self.configure_dsd_usb_plan(plan)
    }

    fn configure_dsd_usb_plan(
        &mut self,
        plan: crate::dsd_pipeline::DsdUsbOutputPlan,
    ) -> Result<(), String> {
        if self.dsd_usb_producer.is_some() && self.dsd_usb_plan == Some(plan) {
            return Ok(());
        }
        self.dsd_pending_bytes.clear();
        self.dsd_usb_pending_bytes.clear();
        let reader = match self.dsd_reader.take() {
            Some(reader) => reader,
            None => self.make_dsd_reader()?,
        };
        let mut producer = crate::dsd_pipeline::DsdUsbByteProducer::from_dsd_reader(reader, plan)?;
        let (channels, subslot_bytes, slot_bits) = match plan {
            crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac3(plan) =>
                (plan.channels, 8usize, 64u64),
            crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac2(plan) => (
                usize::from(plan.profile.channels),
                usize::from(plan.profile.subslot_bytes),
                u64::from(plan.profile.clock_divisor),
            ),
            crate::dsd_pipeline::DsdUsbOutputPlan::Dop(plan) =>
                (plan.channels, plan.subslot_bytes, 16u64),
        };
        let seek_source_samples = if self.dsd_pending_seek_ms > 0 {
            (u128::from(self.dsd_pending_seek_ms) * u128::from(self.dsd_rate) / 1_000)
                .min(u128::from(u64::MAX)) as u64
        } else {
            self.dsd_position_source_samples
        };
        let seek_frames = seek_source_samples.saturating_add(slot_bits - 1) / slot_bits;
        let frame_bytes = channels.checked_mul(subslot_bytes)
            .ok_or_else(|| "Direct DSD USB frame size overflow".to_string())?;
        let mut frames_to_skip = seek_frames;
        let mut pending = Vec::new();
        while frames_to_skip > 0 {
            let Some(bytes) = producer.next_bytes()? else { break; };
            if bytes.len() % frame_bytes != 0 {
                return Err("Direct DSD USB producer returned a partial transport frame".into());
            }
            let chunk_frames = (bytes.len() / frame_bytes) as u64;
            if chunk_frames <= frames_to_skip {
                frames_to_skip -= chunk_frames;
            } else {
                let skip_bytes = frames_to_skip as usize * frame_bytes;
                pending.extend_from_slice(&bytes[skip_bytes..]);
                frames_to_skip = 0;
            }
        }
        let emitted_frames = seek_frames.saturating_sub(frames_to_skip);
        self.dsd_pcm_producer = None;
        self.dsd_output_format = None;
        self.dsd_usb_producer = Some(producer);
        self.dsd_usb_plan = Some(plan);
        self.dsd_usb_pending_bytes = pending;
        self.dsd_eof = false;
        self.dsd_position_frames = emitted_frames;
        self.dsd_position_source_samples = emitted_frames.saturating_mul(slot_bits);
        self.dsd_position_ms = if self.dsd_rate == 0 { 0 } else {
            (u128::from(self.dsd_position_source_samples) * 1_000 / u128::from(self.dsd_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        self.dsd_pending_seek_ms = 0;
        Ok(())
    }

    pub(super) fn read_dsd_usb_bytes(&mut self, requested_frames: usize) -> Result<Option<Vec<u8>>, String> {
        if requested_frames == 0 || requested_frames > 16_384 {
            return Err("Direct DSD USB request must be between 1 and 16384 frames".into());
        }
        let plan = self.dsd_usb_plan.ok_or("Direct DSD USB output plan is not configured")?;
        let (channels, subslot_bytes, slot_bits) = match plan {
            crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac3(plan) =>
                (plan.channels, 8usize, 64u64),
            crate::dsd_pipeline::DsdUsbOutputPlan::NativeUac2(plan) => (
                usize::from(plan.profile.channels),
                usize::from(plan.profile.subslot_bytes),
                u64::from(plan.profile.clock_divisor),
            ),
            crate::dsd_pipeline::DsdUsbOutputPlan::Dop(plan) =>
                (plan.channels, plan.subslot_bytes, 16u64),
        };
        let frame_bytes = channels.checked_mul(subslot_bytes)
            .ok_or_else(|| "Direct DSD USB frame size overflow".to_string())?;
        let wanted = requested_frames.checked_mul(frame_bytes)
            .ok_or_else(|| "Direct DSD USB request size overflow".to_string())?;
        while self.dsd_usb_pending_bytes.len() < wanted && !self.dsd_eof {
            let producer = self.dsd_usb_producer.as_mut()
                .ok_or("Direct DSD USB producer is not initialized")?;
            match producer.next_bytes()? {
                Some(bytes) => self.dsd_usb_pending_bytes.extend_from_slice(&bytes),
                None => self.dsd_eof = true,
            }
        }
        let available = self.dsd_usb_pending_bytes.len() / frame_bytes * frame_bytes;
        let take = available.min(wanted);
        if take == 0 { return Ok(None); }
        let output: Vec<u8> = self.dsd_usb_pending_bytes.drain(..take).collect();
        let frames_read = (take / frame_bytes) as u64;
        self.dsd_position_frames = self.dsd_position_frames.saturating_add(frames_read);
        self.dsd_position_source_samples = self.dsd_position_source_samples
            .saturating_add(frames_read.saturating_mul(slot_bits));
        self.dsd_position_ms = if self.dsd_rate == 0 { 0 } else {
            (u128::from(self.dsd_position_source_samples) * 1_000 / u128::from(self.dsd_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        Ok(Some(output))
    }

    pub(super) fn read_dsd_pcm_bytes(&mut self, requested_frames: usize) -> Result<Option<Vec<u8>>, String> {
        if self.dsd_usb_plan.is_some() {
            return Err("Direct DSD USB mode cannot be read through the PCM producer".into());
        }
        if requested_frames == 0 || requested_frames > 16_384 {
            return Err("DSD PCM output request must be between 1 and 16384 frames".into());
        }
        let format = self.dsd_output_format.ok_or("DSD PCM output format is not configured")?;
        let frame_bytes = usize::from(format.channels) * usize::from(format.subslot_bytes);
        let wanted = requested_frames.checked_mul(frame_bytes)
            .ok_or_else(|| "DSD PCM output request size overflow".to_string())?;
        while self.dsd_pending_bytes.len() < wanted && !self.dsd_eof {
            let producer = self.dsd_pcm_producer.as_mut().ok_or("DSD PCM producer is not initialized")?;
            match producer.next_bytes()? {
                Some(bytes) => self.dsd_pending_bytes.extend_from_slice(&bytes),
                None => self.dsd_eof = true,
            }
        }
        let available = self.dsd_pending_bytes.len() / frame_bytes * frame_bytes;
        let take = available.min(wanted);
        if take == 0 {
            return Ok(None);
        }
        let output: Vec<u8> = self.dsd_pending_bytes.drain(..take).collect();
        let frames_read = (take / frame_bytes) as u64;
        self.dsd_position_frames = self.dsd_position_frames.saturating_add(frames_read);
        if format.sample_rate != 0 {
            let source_samples = u128::from(frames_read) * u128::from(self.dsd_rate)
                / u128::from(format.sample_rate);
            self.dsd_position_source_samples = self.dsd_position_source_samples
                .saturating_add(source_samples.min(u128::from(u64::MAX)) as u64);
        }
        self.dsd_position_ms = if self.dsd_rate == 0 { 0 } else {
            (u128::from(self.dsd_position_source_samples) * 1_000 / u128::from(self.dsd_rate))
                .min(u128::from(u64::MAX)) as u64
        };
        Ok(Some(output))
    }

    fn seek_dsd_to(&mut self, requested_ms: u64) -> Result<(), String> {
        self.dsd_pcm_producer = None;
        self.dsd_usb_producer = None;
        self.dsd_usb_pending_bytes.clear();
        self.dsd_pending_bytes.clear();
        self.dsd_eof = false;
        self.dsd_position_frames = 0;
        self.dsd_position_source_samples = if self.dsd_rate == 0 { 0 } else {
            (u128::from(requested_ms) * u128::from(self.dsd_rate) / 1_000)
                .min(u128::from(u64::MAX)) as u64
        };
        self.dsd_position_ms = requested_ms;
        self.dsd_pending_seek_ms = requested_ms;
        self.usb_pending = None;
        self.eof = false;
        if let Some(plan) = self.dsd_usb_plan {
            self.configure_dsd_usb_plan(plan)?;
        } else if let Some(format) = self.dsd_output_format {
            self.configure_dsd_pcm_output(format, self.dsd_dither_seed)?;
        } else {
            self.dsd_reader = Some(self.make_dsd_reader()?);
        }
        Ok(())
    }

    pub(super) fn playback_metadata(&self) -> (usize, usize, u8, u8) {
        (self.source_rate, self.channels, self.source_bits, self.source_data_format)
    }

    /// Decode and retain the first non-empty PCM packet before publishing output
    /// metadata. The typed decoder buffer is authoritative when codec parameters
    /// omit the decoded sample representation.
    #[cfg(target_os = "android")]
    pub(super) fn prime_output_format(&mut self) -> Result<(), String> {
        if self.dsd_source.is_some() { return Ok(()); }
        while self.usb_pending.as_ref().map(|samples| samples.len() == 0).unwrap_or(true)
            && !self.eof
        {
            self.decode_packet()?;
        }
        let samples = self.usb_pending.as_ref()
            .ok_or_else(|| "Audio decoder reached EOF before producing PCM samples".to_string())?;
        let (bits, data_format) = crate::pcm_format::decoded_output_format(
            samples,
            self.source_bits,
        ).map_err(str::to_string)?;
        self.source_bits = bits;
        self.source_data_format = data_format;
        Ok(())
    }






    #[cfg(target_os = "android")]
    fn decode_packet(&mut self) -> Result<bool,String> {
        if let Some(wavpack) = self.wavpack.as_mut() {
            let Some(samples) = wavpack.read_pcm()? else {
                self.eof = true;
                return Ok(false);
            };
            if let Some(pending) = self.usb_pending.as_mut() {
                pending.append(samples).map_err(str::to_string)?;
            } else {
                self.usb_pending = Some(samples);
            }
            return Ok(true);
        }
        loop {
            let format = self.format.as_mut().ok_or_else(|| "DSD source must use the DSD pipeline, not the packet decoder".to_string())?;
            let packet = match format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => { self.eof = true; return Ok(false); }
                Err(Error::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                    self.eof = true;
                    return Ok(false);
                }
                Err(Error::ResetRequired) => {
                    if let Some(decoder) = self.decoder.as_mut() { decoder.reset(); }
                    continue;
                }
                Err(Error::IoError(error)) => return Err(format!("Audio stream I/O failed: {error}")),
                Err(e) => return Err(format!("Audio packet read failed: {e}")),
            };
            if packet.track_id != self.track_id { continue; }
            let decoder = self.decoder.as_mut().ok_or_else(|| "No PCM decoder is registered for this codec".to_string())?;
            match decoder.decode(&packet) {
                Ok(decoded) => {
                    self.consecutive_decode_errors = 0;
                    let spec = decoded.spec();
                    if spec.channels().count() != self.channels {
                        return Err("The audio stream changed channel layout mid-track".into());
                    }
                    // Keep Symphonia's native decoded sample representation. Both
                    // USB and Android-managed output consume this typed PCM queue.
                    let mut samples = crate::pcm_format::UsbPcmSamples::from_audio_buffer(decoded)
                        .map_err(str::to_string)?;
                    let decoded_frames = (samples.len() / self.channels) as u64;
                    let discard_samples = self.discard_source_frames.min(decoded_frames) as usize * self.channels;
                    if discard_samples > 0 {
                        let discarded = samples.discard_prefix(discard_samples);
                        debug_assert_eq!(discarded, discard_samples);
                        self.discard_source_frames -= (discarded / self.channels) as u64;
                    }
                    if let Some(pending) = self.usb_pending.as_mut() {
                        pending.append(samples).map_err(str::to_string)?;
                    } else {
                        self.usb_pending = Some(samples);
                    }
                    return Ok(true);
                }
                Err(Error::DecodeError(reason)) => {
                    self.consecutive_decode_errors = self.consecutive_decode_errors.saturating_add(1);
                    if self.consecutive_decode_errors >= 8 {
                        return Err(format!(
                            "Audio decoder rejected 8 consecutive packets; last error: {reason}",
                        ));
                    }
                    continue;
                }
                Err(e) => return Err(format!("Audio packet decode failed: {e}")),
            }
        }
    }

    #[cfg(target_os = "android")]
    fn read_aaudio_pcm_frames_into(
        &mut self,
        requested: usize,
        samples: &mut crate::pcm_format::UsbPcmSamples,
        bytes: &mut Vec<u8>,
    ) -> Result<bool,String> {
        bytes.clear();
        if self.dsd_source.is_some() {
            // AAudio always uses the decoder's stable default PCM format.
            // Do not reuse a USB-specific rate/depth after an output-route change.
            let format = crate::pcm_format::PcmFormat {
                sample_rate: self.dsd_default_pcm_rate as u32,
                channels: self.channels as u16,
                valid_bits: 24,
                subslot_bytes: 3,
                little_endian: true,
            };
            self.configure_dsd_pcm_output(format, self.dsd_dither_seed)?;
            let Some(chunk) = self.read_dsd_pcm_bytes(requested)? else {
                samples.clear();
                return Ok(false);
            };
            samples.clear();
            bytes.extend_from_slice(&chunk);
            return Ok(true);
        }
        let is_integer_pcm = matches!(self.source_bits, 16 | 20 | 24 | 32)
            && self.source_data_format == 1;
        let is_float_pcm = self.source_bits == 32 && self.source_data_format == 3;
        if !is_integer_pcm && !is_float_pcm {
            return Err(format!(
                "Android AAudio output requires supported integer PCM (16/20/24/32-bit) or float PCM32; source is {}-bit data format {}",
                self.source_bits, self.source_data_format
            ));
        }
        // The worker retains this typed buffer between chunks. The decoder's
        // pending PCM queue is also retained when drained so its allocation can
        // accept subsequent decoded packets without being discarded at each boundary.
        if !self.read_usb_frames_into(requested, samples)? {
            return Ok(false);
        }
        let settings = crate::replay_gain::settings();
        apply_stream_replay_gain(samples, self.replay_gain_metadata, settings)
            .map_err(str::to_string)?;
        let format = crate::pcm_format::PcmFormat {
            sample_rate: self.source_rate as u32,
            channels: self.channels as u16,
            valid_bits: self.source_bits,
            subslot_bytes: self.source_bits / 8,
            little_endian: true,
        }.validate().map_err(str::to_string)?;
        // Keep the output allocation across decode iterations. The worker owns
        // this buffer, so reuse does not introduce sharing or synchronization.
        let required = samples.len() * usize::from(format.subslot_bytes);
        if bytes.capacity() < required {
            bytes.reserve(required);
        }
        if is_float_pcm {
            crate::pcm_format::encode_usb_float_pcm(samples, format, bytes)
                .map_err(str::to_string)?;
        } else {
            crate::pcm_format::encode_usb_pcm(samples, format, bytes)
                .map_err(str::to_string)?;
        }
        Ok(true)
    }

    #[cfg(target_os = "android")]
    fn read_usb_frames_into(
        &mut self,
        requested: usize,
        output: &mut crate::pcm_format::UsbPcmSamples,
    ) -> Result<bool,String> {
        while self.usb_pending.as_ref().map(|samples| samples.len() == 0).unwrap_or(true) && !self.eof {
            self.decode_packet()?;
        }
        let Some(pending) = self.usb_pending.as_mut() else {
            if self.eof {
                output.clear();
                return Ok(false);
            }
            return Err("USB decoder produced no typed PCM buffer".into());
        };
        let take = requested.saturating_mul(self.channels).min(pending.len());
        pending.drain_into(take, output).map_err(str::to_string)?;
        // Keep an empty pending vector alive: the next decoded packet can append
        // into its existing allocation instead of allocating a new queue.
        Ok(output.len() != 0)
    }

    #[cfg(target_os = "android")]
    fn read_usb_frames(&mut self, requested: usize) -> Result<crate::pcm_format::UsbPcmSamples,String> {
        while self.usb_pending.as_ref().map(|samples| samples.len() == 0).unwrap_or(true) && !self.eof {
            self.decode_packet()?;
        }
        let Some(pending) = self.usb_pending.as_mut() else {
            return if self.eof {
                Ok(crate::pcm_format::UsbPcmSamples::Empty)
            } else {
                Err("USB decoder produced no typed PCM buffer".into())
            };
        };
        let take = (requested * self.channels).min(pending.len());
        let chunk = pending.drain(take);
        if pending.len() == 0 {
            self.usb_pending = None;
        }
        Ok(chunk)
    }




}

static STREAM_DECODERS: OnceLock<Mutex<HashMap<i64, Arc<Mutex<StreamDecoder>>>>> = OnceLock::new();
static NEXT_STREAM_DECODER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn decoder_registry() -> &'static Mutex<HashMap<i64, Arc<Mutex<StreamDecoder>>>> {
    STREAM_DECODERS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn decoder_ref(handle: jlong) -> Option<Arc<Mutex<StreamDecoder>>> {
    if handle <= 0 { return None; }
    decoder_registry().lock().unwrap_or_else(|error| error.into_inner()).get(&handle).cloned()
}

/// Acquire the decoder without making shutdown wait indefinitely behind another
/// decoder user. A stop request cancels lock acquisition; once acquired, the
/// caller still owns the guard until the current decode operation completes.
pub(super) fn lock_decoder_while_running<'a, T>(
    decoder: &'a Mutex<T>,
    stop: &std::sync::atomic::AtomicBool,
) -> Option<std::sync::MutexGuard<'a, T>> {
    loop {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        match decoder.try_lock() {
            Ok(guard) => return Some(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                // Bound lock-polling frequency while keeping stop latency low.
                std::thread::sleep(std::time::Duration::from_millis(1));
            },
            Err(std::sync::TryLockError::Poisoned(error)) => return Some(error.into_inner()),
        }
    }
}

/// Decode source frames and convert them through the persistent negotiated USB
/// output pipeline. None marks decoder EOF; the caller must flush the pipeline.
#[cfg(target_os = "android")]
pub(super) fn read_usb_output_chunk_from_decoder(
    decoder: &Arc<Mutex<StreamDecoder>>,
    max_source_frames: usize,
    pipeline: &mut crate::pcm_format::UsbPcmOutputPipeline,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<Option<Vec<u8>>, String> {
    if max_source_frames == 0 || max_source_frames > 16_384 {
        return Err("USB source chunk frame count must be between 1 and 16384".into());
    }
    let Some(mut decoder) = lock_decoder_while_running(decoder, stop) else {
        return Ok(None);
    };
    let samples = decoder.read_usb_frames(max_source_frames)?;
    if matches!(samples, crate::pcm_format::UsbPcmSamples::Empty) {
        return Ok(None);
    }
    pipeline.process(&samples).map(Some).map_err(str::to_string)
}

#[cfg(target_os = "android")]
struct StreamPumpWorker {
    stop: Arc<AtomicBool>,
    status: Arc<AtomicI32>,
    error: Arc<Mutex<String>>,
    epoch: u64,
    thread: JoinHandle<()>,
}

#[cfg(target_os = "android")]
static STREAM_PUMP_WORKERS: OnceLock<Mutex<HashMap<i64, StreamPumpWorker>>> = OnceLock::new();

#[cfg(target_os = "android")]
static STREAM_PUMP_LIFECYCLE: OnceLock<Mutex<()>> = OnceLock::new();

#[cfg(target_os = "android")]
fn stream_pump_workers() -> &'static Mutex<HashMap<i64, StreamPumpWorker>> {
    STREAM_PUMP_WORKERS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(target_os = "android")]
fn stream_pump_lifecycle() -> &'static Mutex<()> {
    STREAM_PUMP_LIFECYCLE.get_or_init(|| Mutex::new(()))
}

#[cfg(target_os = "android")]
pub(super) fn stream_pump_status(handle: jlong) -> Option<(i32, u64)> {
    stream_pump_workers()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&handle)
        .map(|worker| (worker.status.load(Ordering::Acquire), worker.epoch))
}

#[cfg(target_os = "android")]
fn stop_stream_pump_worker_locked(handle: jlong) {
    let worker = stream_pump_workers()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&handle);
    if let Some(worker) = worker {
        worker.stop.store(true, Ordering::Release);
        let _ = worker.thread.join();
    }
}

#[cfg(target_os = "android")]
pub(super) fn stop_stream_pump_worker(handle: jlong) {
    let _lifecycle = stream_pump_lifecycle()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    stop_stream_pump_worker_locked(handle);
}

fn register_decoder(decoder: StreamDecoder) -> jlong {
    let decoder = Arc::new(Mutex::new(decoder));
    loop {
        let candidate = NEXT_STREAM_DECODER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if candidate == 0 || candidate > i64::MAX as u64 { return 0; }
        let handle = candidate as i64;
        let mut registry = decoder_registry().lock().unwrap_or_else(|error| error.into_inner());
        if let std::collections::hash_map::Entry::Vacant(entry) = registry.entry(handle) {
            entry.insert(Arc::clone(&decoder));
            return handle as jlong;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeCreateStreamDecoder(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, fd: jint, correction_fd: jint, extension: JString
) -> jlong {
    unowned_env.with_env(|env| -> jni::errors::Result<jlong> {
        Ok({
    let ext=match extension.try_to_string(env) { Ok(v)=>v.to_string(),Err(_)=>return Ok(0) };
    match StreamDecoder::new(fd, correction_fd, &ext) {
        Ok(decoder)=>register_decoder(decoder),
        Err(error)=>{let _=crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException",error);0}
    }

        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeSetReplayGainSettings(
    _env: EnvUnowned<'_>,
    _class: JClass,
    mode: jint,
    track_preamp_db: f32,
    album_preamp_db: f32,
    non_replaygain_preamp_db: f32,
    prevent_clipping: jni::sys::jboolean,
) -> jint {
    let settings = match crate::replay_gain::settings_from_native_values(
        mode,
        track_preamp_db,
        album_preamp_db,
        non_replaygain_preamp_db,
        prevent_clipping,
    ) {
        Ok(settings) => settings,
        Err(_) => return -1,
    };
    crate::replay_gain::set_settings(settings);
    0
}

fn aaudio_seek_request_is_current(
    request: &crate::playback_session::AAudioSeekRequest,
    current_epoch: u64,
    cancelled: bool,
) -> bool {
    !cancelled && request.epoch == current_epoch
}

fn clamp_aaudio_seek_target(request: &crate::playback_session::AAudioSeekRequest) -> i64 {
    request.position_ms.max(request.segment_start_ms)
        .min(if request.segment_end_ms >= 0 { request.segment_end_ms } else { i64::MAX })
}

/// Applies a queued AAudio seek on the native output scheduler thread.
#[cfg(target_os = "android")]
pub(super) fn process_aaudio_seek(
    session: Arc<crate::playback_session::SessionState>,
    request: crate::playback_session::AAudioSeekRequest,
) -> Result<i64, String> {
    if session.route != 0 || !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        return Ok(-1);
    }
    let decoder_handle = session.decoder_handle;
    let decoder = Arc::clone(&session.decoder);
    let source_rate = decoder.lock().unwrap_or_else(|error| error.into_inner()).source_rate;
    if source_rate == 0 {
        return Err("The stream decoder has not been configured".into());
    }
    let target_ms = clamp_aaudio_seek_target(&request);
    stop_stream_pump_worker(decoder_handle);
    if !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        return Ok(-1);
    }
    let seek_result = {
        let mut guard = decoder.lock().unwrap_or_else(|error| error.into_inner());
        guard.seek_to(target_ms as u64).map_err(|error| error.to_string())
    };
    let actual = match seek_result {
        Ok(position) => position as i64,
        Err(_) if !aaudio_seek_request_is_current(
            &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
        ) => return Ok(-1),
        Err(error) => return Err(error),
    };
    if !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        return Ok(-1);
    }
    let (target_frame, remaining_frames) = aaudio_seek_frame_window(
        actual.max(0) as u64,
        request.segment_start_ms as u64,
        (request.segment_end_ms >= 0).then_some(request.segment_end_ms as u64),
        source_rate,
    );
    if !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        return Ok(-1);
    }
    let flush_position = i64::try_from(target_frame).unwrap_or(i64::MAX);
    let flush_result = crate::aaudio::flush_output_for_seek(flush_position);
    if flush_result != 0 {
        if !aaudio_seek_request_is_current(
            &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
        ) {
            return Ok(-1);
        }
        return Err(format!("Unable to flush AAudio output for seek (error {flush_result})"));
    }
    if !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        return Ok(-1);
    }
    if let Err(error) = start_stream_pump_worker(
        decoder_handle, decoder, Arc::clone(&session), request.max_frames, remaining_frames,
    ) {
        if !aaudio_seek_request_is_current(
            &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
        ) {
            return Ok(-1);
        }
        return Err(error);
    }
    let position_gate = session.gate.lock().unwrap_or_else(|error| error.into_inner());
    if !aaudio_seek_request_is_current(
        &request, session.epoch.load(Ordering::Acquire), session.cancelled.load(Ordering::Acquire),
    ) {
        drop(position_gate);
        stop_stream_pump_worker(decoder_handle);
        return Ok(-1);
    }
    session.last_seek_position_ms.store(actual, Ordering::Release);
    drop(position_gate);
    Ok(actual)
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeSeekStreamDecoder(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, handle: jlong, position_ms: jlong
) -> jlong {
    unowned_env.with_env(|env| -> jni::errors::Result<jlong> {
        Ok((|| -> jlong {
    if position_ms < 0 { return -1; }
    let Some(decoder) = decoder_ref(handle) else { return -1; };
    let result = { let mut guard = decoder.lock().unwrap_or_else(|error| error.into_inner()); guard.seek_to(position_ms as u64) };
    match result {
        Ok(position) => position as jlong,
        Err(error) => { let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error); -1 }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetStreamDurationMs(
    _env: EnvUnowned<'_>, _class: JClass, handle: jlong
) -> jlong {
    let Some(decoder) = decoder_ref(handle) else { return 0; };
    let duration = decoder.lock().unwrap_or_else(|error| error.into_inner()).duration_ms as jlong;
    duration
}

/// Starts a Rust-owned scheduler that incrementally decodes into the bounded AAudio ring.
/// total_frames < 0 means decode until the source reaches EOF.
#[cfg(target_os = "android")]
fn start_stream_pump_worker(
    handle: jlong,
    decoder: Arc<Mutex<StreamDecoder>>,
    session: Arc<crate::playback_session::SessionState>,
    chunk_frames: usize,
    frame_limit: Option<u64>,
) -> Result<(), String> {
    // Serialize the complete replace operation, not just map removal. Without
    // this gate, concurrent starts can both observe an empty slot and one can
    // detach the other worker by replacing its JoinHandle before it is joined.
    let _lifecycle = stream_pump_lifecycle()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    stop_stream_pump_worker_locked(handle);
    if session.cancelled.load(Ordering::Acquire) {
        return Err("Playback session is cancelled".into());
    }
    let worker_epoch = session.epoch.load(Ordering::Acquire);
    let output_epoch = crate::aaudio::output_producer_epoch()
        .ok_or_else(|| "AAudio output producer is unavailable".to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let status = Arc::new(AtomicI32::new(0));
    let error = Arc::new(Mutex::new(String::new()));
    let thread_stop = Arc::clone(&stop);
    let thread_status = Arc::clone(&status);
    let thread_error = Arc::clone(&error);
    let thread_session = Arc::clone(&session);
    let worker = thread::Builder::new().name("flowery-aaudio-decode".into()).spawn(move || {
        let mut produced_frames = 0_u64;
        // Reused for every chunk to avoid allocating a fresh byte Vec on the
        // streaming hot path.
        reset_aaudio_buffer_growth_diagnostics();
        let mut pcm_buffer = Vec::new();
        let mut pcm_samples = crate::pcm_format::UsbPcmSamples::Empty;
        while !thread_stop.load(Ordering::Acquire) {
            if thread_session.cancelled.load(Ordering::Acquire) ||
                thread_session.epoch.load(Ordering::Acquire) != worker_epoch ||
                crate::aaudio::output_producer_epoch() != Some(output_epoch) {
                thread_status.store(2, Ordering::Release);
                break;
            }
            let Some((queued, available, queue_target)) = crate::aaudio::output_queue_budget(output_epoch) else {
                thread::sleep(Duration::from_millis(2));
                continue;
            };
            let remaining_budget = queue_target.saturating_sub(queued);
            if available == 0 || remaining_budget == 0 {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            let mut decoder = decoder.lock().unwrap_or_else(|error| error.into_inner());
            if decoder.channels > 2 {
                *thread_error.lock().unwrap_or_else(|poison| poison.into_inner()) =
                    format!("AAudio streaming does not support {} output channels", decoder.channels);
                thread_status.store(-2, Ordering::Release);
                break;
            }
            let mut frames = chunk_frames.min(available).min(remaining_budget);
            if let Some(limit) = frame_limit {
                let remaining = limit.saturating_sub(produced_frames);
                if remaining == 0 {
                    crate::aaudio::signal_stream_track_eof(output_epoch);
                    thread_status.store(1, Ordering::Release);
                    break;
                }
                frames = frames.min(remaining as usize);
            }
            let typed_capacity_before = pcm_samples.capacity();
            let byte_capacity_before = pcm_buffer.capacity();
            let has_samples = match decoder.read_aaudio_pcm_frames_into(frames, &mut pcm_samples, &mut pcm_buffer) {
                Ok(has_samples) => has_samples,
                Err(decode_error) => {
                    *thread_error.lock().unwrap_or_else(|poison| poison.into_inner()) = decode_error;
                    thread_status.store(-2, Ordering::Release);
                    break;
                }
            };
            if !has_samples {
                crate::aaudio::signal_stream_track_eof(output_epoch);
                thread_status.store(1, Ordering::Release);
                break;
            }
            record_aaudio_buffer_capacities(
                typed_capacity_before,
                pcm_samples.capacity(),
                byte_capacity_before,
                pcm_buffer.capacity(),
            );
            AAUDIO_BUFFER_CHUNKS.fetch_add(1, Ordering::Relaxed);
            let channels = decoder.channels;
            let bytes_per_sample = usize::from(decoder.source_bits / 8);
            let bytes_per_frame = channels * bytes_per_sample;
            drop(decoder);
            if bytes_per_frame == 0 || pcm_buffer.len() % bytes_per_frame != 0 {
                *thread_error.lock().unwrap_or_else(|poison| poison.into_inner()) =
                    "AAudio PCM byte chunk is not aligned to complete source frames".into();
                thread_status.store(-2, Ordering::Release);
                break;
            }
            match crate::aaudio::write_output_pcm_bytes(output_epoch, &pcm_buffer) {
                Ok(written) if written == pcm_buffer.len() / bytes_per_frame => {
                    produced_frames = produced_frames.saturating_add(written as u64);
                }
                Ok(written) => {
                    *thread_error.lock().unwrap_or_else(|poison| poison.into_inner()) = format!(
                        "AAudio ring buffer accepted an incomplete PCM chunk ({written} of {} frames)",
                        pcm_buffer.len() / bytes_per_frame
                    );
                    thread_status.store(-2, Ordering::Release);
                    break;
                }
                Err(write_error) => {
                    if crate::aaudio::output_producer_epoch() != Some(output_epoch) {
                        thread_status.store(2, Ordering::Release);
                        break;
                    }
                    *thread_error.lock().unwrap_or_else(|poison| poison.into_inner()) =
                        format!("AAudio ring buffer write failed: {write_error}");
                    thread_status.store(-2, Ordering::Release);
                    break;
                }
            }
            if frame_limit.is_some_and(|limit| produced_frames >= limit) {
                crate::aaudio::signal_stream_track_eof(output_epoch);
                thread_status.store(1, Ordering::Release);
                break;
            }
        }
        if thread_stop.load(Ordering::Acquire) {
            thread_status.store(2, Ordering::Release);
        }
    }).map_err(|error| error.to_string())?;
    let session_gate = session.gate.lock().unwrap_or_else(|error| error.into_inner());
    if session.cancelled.load(Ordering::Acquire) ||
        session.epoch.load(Ordering::Acquire) != worker_epoch {
        stop.store(true, Ordering::Release);
        drop(session_gate);
        let _ = worker.join();
        return Err("Playback session changed while the AAudio decode worker was starting".into());
    }
    stream_pump_workers().lock().unwrap_or_else(|error| error.into_inner())
        .insert(handle, StreamPumpWorker { stop, status, error, epoch: worker_epoch, thread: worker });
    drop(session_gate);
    Ok(())
}

/// Starts the AAudio decode worker for an absolute-time segment. Rust seeks to
/// the segment start and derives the output-frame limit from the configured rate.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeStartSegmentedStreamPump(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, handle: jlong, session_handle: jlong,
    max_frames: jint, segment_start_ms: jlong, segment_end_ms: jlong,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok((|| -> jint {
    if handle <= 0 || session_handle <= 0 || max_frames <= 0 ||
        segment_start_ms < 0 || segment_end_ms < -1 ||
        (segment_end_ms >= 0 && segment_end_ms < segment_start_ms) {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Invalid native stream segment");
        return -1;
    }
    let Some(decoder) = decoder_ref(handle) else { return -1; };
    let Some(session) = session_ref(session_handle) else { return -1; };
    if !Arc::ptr_eq(&decoder, &session.decoder) || session.cancelled.load(Ordering::Acquire) {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "Playback session does not own an active decoder");
        return -1;
    }
    let (source_rate, duration_ms) = {
        let guard = decoder.lock().unwrap_or_else(|error| error.into_inner());
        (guard.source_rate, guard.duration_ms)
    };
    if source_rate == 0 {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "The stream decoder has not been configured");
        return -1;
    }
    let actual_start = {
        let mut guard = decoder.lock().unwrap_or_else(|error| error.into_inner());
        match guard.seek_to(segment_start_ms as u64) {
            Ok(position) => position,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                return -1;
            }
        }
    };
    let effective_end = if segment_end_ms >= 0 { segment_end_ms as u64 } else { duration_ms };
    let start_frame = milliseconds_to_frames(actual_start, source_rate);
    let end_frame = milliseconds_to_frames(effective_end.max(actual_start), source_rate);
    let frame_limit = if segment_end_ms >= 0 || duration_ms > 0 {
        Some(end_frame.saturating_sub(start_frame))
    } else { None };
    match start_stream_pump_worker(handle, decoder, session, max_frames as usize, frame_limit) {
        Ok(()) => 0,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
            -1
        }
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}


/// Waits briefly for the segmented producer to prebuffer before a retained
/// AAudio output scheduler is restarted. Returns queued frames, 0 for an
/// empty completed track, -1 on timeout, or -2 if the producer failed/stopped.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeWaitForStreamPrebuffer(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, handle: jlong, minimum_frames: jint, timeout_ms: jint,
) -> jint {
    unowned_env.with_env(|env| -> jni::errors::Result<jint> {
        Ok((|| -> jint {
    if handle <= 0 || minimum_frames <= 0 || timeout_ms <= 0 {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", "Invalid AAudio prebuffer wait configuration");
        return -2;
    }
    let Some(output_epoch) = crate::aaudio::output_producer_epoch() else {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "AAudio output producer disappeared before prebuffer");
        return -2;
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.min(2_000) as u64);
    loop {
        let Some((queued, output_rate_hz)) = crate::aaudio::output_queue_snapshot(output_epoch) else {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "AAudio output producer changed during prebuffer");
            return -2;
        };
        if output_rate_hz == 0 {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "AAudio output rate became invalid during prebuffer");
            return -2;
        }
        let Some((status, _)) = stream_pump_status(handle) else { return -2; };
        if status < 0 || status == 2 { return -2; }
        if status == 1 {
            return queued.min(i32::MAX as usize) as jint;
        }
        if stream_prebuffer_ready(queued, minimum_frames as usize, status) {
            return queued.min(i32::MAX as usize) as jint;
        }
        if Instant::now() >= deadline { return -1; }
        thread::sleep(Duration::from_millis(1));
    }

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetStreamPumpStatus(
    _env: EnvUnowned<'_>, _class: JClass, handle: jlong,
) -> jint {
    stream_pump_workers().lock().unwrap_or_else(|error| error.into_inner())
        .get(&handle).map(|worker| worker.status.load(Ordering::Acquire)).unwrap_or(-1)
}

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetStreamPumpError(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, handle: jlong,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok({
    let error = stream_pump_workers().lock().unwrap_or_else(|poison| poison.into_inner())
        .get(&handle)
        .map(|worker| worker.error.lock().unwrap_or_else(|poison| poison.into_inner()).clone())
        .unwrap_or_else(|| "The Rust stream-pump worker is unavailable".to_string());
    write_text_to_java(env, &error)

        })
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

fn remove_decoder(handle: jlong) {
    if handle <= 0 { return; }
    #[cfg(target_os = "android")]
    stop_stream_pump_worker(handle);
    decoder_registry().lock().unwrap_or_else(|error| error.into_inner()).remove(&handle);
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeCloseStreamDecoder(
    _env: EnvUnowned<'_>, _class: JClass, handle: jlong
) {
    remove_decoder(handle);
}

#[cfg(test)]
mod handle_tests {
    use super::*;

    #[test]
    fn decoder_registry_rejects_non_positive_and_unknown_handles() {
        assert!(decoder_ref(0).is_none());
        assert!(decoder_ref(-1).is_none());
        assert!(decoder_ref(i64::MAX).is_none());
    }

    #[test]
    fn decoder_lock_wait_is_cancelled_when_producer_stops() {
        use std::sync::{atomic::AtomicBool, Arc, Barrier, Mutex};
        use std::time::Duration;

        let decoder = Arc::new(Mutex::new(()));
        let held_guard = decoder.lock().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let attempting = Arc::new(Barrier::new(2));
        let worker_decoder = Arc::clone(&decoder);
        let worker_stop = Arc::clone(&stop);
        let worker_attempting = Arc::clone(&attempting);
        let worker = std::thread::spawn(move || {
            worker_attempting.wait();
            lock_decoder_while_running(&worker_decoder, &worker_stop).is_none()
        });

        attempting.wait();
        std::thread::sleep(Duration::from_millis(5));
        stop.store(true, std::sync::atomic::Ordering::Release);
        assert!(worker.join().unwrap());
        drop(held_guard);
    }
}

#[cfg(test)]
mod tests {
    use super::apply_stream_replay_gain;
    use crate::pcm_format::UsbPcmSamples;
    use crate::replay_gain::{ReplayGainMetadata, ReplayGainMode, ReplayGainSettings};

    fn put_stream_test_dff_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 { out.push(0); }
    }

    fn build_stream_test_dff(raw: &[u8]) -> Vec<u8> {
        let mut prop = b"SND ".to_vec();
        put_stream_test_dff_chunk(&mut prop, b"FS  ", &2_822_400u32.to_be_bytes());
        let mut channels = 2u16.to_be_bytes().to_vec();
        channels.extend_from_slice(b"SLFTSRGT");
        put_stream_test_dff_chunk(&mut prop, b"CHNL", &channels);
        let mut compression = b"DSD ".to_vec();
        let name = b"not compressed";
        compression.push(name.len() as u8);
        compression.extend_from_slice(name);
        put_stream_test_dff_chunk(&mut prop, b"CMPR", &compression);

        let mut body = b"DSD ".to_vec();
        put_stream_test_dff_chunk(&mut body, b"FVER", &0x0105_0000u32.to_be_bytes());
        put_stream_test_dff_chunk(&mut body, b"PROP", &prop);
        put_stream_test_dff_chunk(&mut body, b"DSD ", raw);
        let mut file = b"FRM8".to_vec();
        file.extend_from_slice(&(body.len() as u64).to_be_bytes());
        file.extend_from_slice(&body);
        file
    }

    #[test]
    fn dsd_stream_decoder_preserves_state_across_pause_seek_eof_and_route_change() {
        use std::os::fd::AsRawFd;

        let raw: Vec<u8> = (0usize..2 * 65_536)
            .map(|index| (index.wrapping_mul(43).wrapping_add(17) & 0xff) as u8)
            .collect();
        let path = std::env::temp_dir().join(format!("flowery-dsd-stream-{}.dff", std::process::id()));
        std::fs::write(&path, build_stream_test_dff(&raw)).unwrap();
        let file = File::open(&path).unwrap();
        let mut decoder = super::StreamDecoder::new(file.as_raw_fd(), -1, "dff").unwrap();

        assert!(decoder.is_dsd());
        assert_eq!(decoder.channels, 2);
        assert_eq!(decoder.source_bits, 24);
        assert_eq!(decoder.source_data_format, 1);
        assert_eq!(decoder.duration_ms, 185);

        let usb_format = crate::pcm_format::PcmFormat {
            sample_rate: 88_200,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };
        decoder.configure_dsd_pcm_output(usb_format, 0x1234).unwrap();

        let first = decoder.read_dsd_pcm_bytes(128).unwrap().unwrap();
        assert_eq!(first.len(), 128 * 2 * 3);
        let paused_position = decoder.dsd_position_frames;
        // No producer read is issued during pause; converter and reader state stay resident.
        assert_eq!(decoder.dsd_position_frames, paused_position);
        let resumed = decoder.read_dsd_pcm_bytes(128).unwrap().unwrap();
        assert_eq!(resumed.len(), 128 * 2 * 3);
        assert_eq!(decoder.dsd_position_frames, paused_position + 128);

        let seeked = decoder.seek_to(10).unwrap();
        assert_eq!(seeked, 10);
        assert_eq!(decoder.dsd_position_ms, 10);
        let after_seek = decoder.read_dsd_pcm_bytes(64).unwrap().unwrap();
        assert_eq!(after_seek.len(), 64 * 2 * 3);

        // A route change rebuilds the converter from the source and resumes at
        // the same presentation time, rather than interpreting old-rate frames
        // as new-rate frames.
        let position_before_route_change = decoder.dsd_position_ms;
        let source_samples_before_route_change = decoder.dsd_position_source_samples;
        let new_route = crate::pcm_format::PcmFormat {
            sample_rate: 44_100,
            channels: 2,
            valid_bits: 16,
            subslot_bytes: 2,
            little_endian: true,
        };
        decoder.configure_dsd_pcm_output(new_route, 0x5678).unwrap();
        assert_eq!(decoder.dsd_position_ms, position_before_route_change);
        assert_eq!(decoder.dsd_position_source_samples, source_samples_before_route_change);
        let changed_route = decoder.read_dsd_pcm_bytes(64).unwrap().unwrap();
        assert_eq!(changed_route.len(), 64 * 2 * 2);

        while let Some(bytes) = decoder.read_dsd_pcm_bytes(16_384).unwrap() {
            assert!(!bytes.is_empty());
            assert_eq!(bytes.len() % 4, 0);
        }
        assert!(decoder.dsd_eof);
        assert_eq!(decoder.read_dsd_pcm_bytes(16).unwrap(), None);

        drop(decoder);
        drop(file);
        std::fs::remove_file(path).unwrap();
    }


    #[test]
    fn direct_dsd_usb_mode_supports_pause_seek_route_change_and_eof() {
        use std::os::fd::AsRawFd;

        let raw: Vec<u8> = (0usize..2 * 65_536)
            .map(|index| (index.wrapping_mul(29).wrapping_add(11) & 0xff) as u8)
            .collect();
        let path = std::env::temp_dir().join(format!("flowery-dsd-usb-stream-{}.dff", std::process::id()));
        std::fs::write(&path, build_stream_test_dff(&raw)).unwrap();
        let file = File::open(&path).unwrap();
        let mut decoder = super::StreamDecoder::new(file.as_raw_fd(), -1, "dff").unwrap();

        decoder.configure_dsd_usb_output(4, 44_100, 2, 64, 8).unwrap();
        let first = decoder.read_dsd_usb_bytes(64).unwrap().unwrap();
        assert_eq!(first.len(), 64 * 2 * 8);
        let paused_source_position = decoder.dsd_position_source_samples;
        // Pause is represented by not requesting another producer chunk.
        assert_eq!(decoder.dsd_position_source_samples, paused_source_position);
        let resumed = decoder.read_dsd_usb_bytes(64).unwrap().unwrap();
        assert_eq!(resumed.len(), 64 * 2 * 8);
        assert_eq!(decoder.dsd_position_source_samples, paused_source_position + 64 * 64);

        assert_eq!(decoder.seek_to(10).unwrap(), 10);
        assert_eq!(decoder.dsd_position_ms, 10);
        let after_seek = decoder.read_dsd_usb_bytes(32).unwrap().unwrap();
        assert_eq!(after_seek.len(), 32 * 2 * 8);

        // Switch Native DSD to DoP at the same source bit position. The
        // producer is rebuilt from the file and the DoP marker phase is
        // advanced while seeking to that position.
        let position_before_route_change = decoder.dsd_position_source_samples;
        decoder.configure_dsd_usb_output(5, 176_400, 2, 24, 3).unwrap();
        assert_eq!(decoder.dsd_position_source_samples, position_before_route_change);
        let dop = decoder.read_dsd_usb_bytes(64).unwrap().unwrap();
        assert_eq!(dop.len(), 64 * 2 * 3);
        assert_eq!(dop[2], 0x05);
        assert_eq!(dop[8], 0xfa);
        assert!(dop.as_chunks::<3>().0.iter().all(|word| matches!(word[2], 0x05 | 0xfa)));

        let pcm_format = crate::pcm_format::PcmFormat {
            sample_rate: 88_200,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };
        decoder.configure_dsd_pcm_output(pcm_format, 0x5678).unwrap();
        assert_eq!(decoder.dsd_output_format, Some(pcm_format));
        let pcm_after_route_change = decoder.read_dsd_pcm_bytes(32).unwrap().unwrap();
        assert_eq!(pcm_after_route_change.len(), 32 * 2 * 3);
        while let Some(bytes) = decoder.read_dsd_pcm_bytes(16_384).unwrap() {
            assert!(!bytes.is_empty());
            assert_eq!(bytes.len() % 6, 0);
        }
        assert!(decoder.dsd_eof);
        assert_eq!(decoder.read_dsd_pcm_bytes(16).unwrap(), None);

        drop(decoder);
        drop(file);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn direct_uac2_dsd_usb_mode_preserves_clock_geometry_across_seek_and_eof() {
        use std::os::fd::AsRawFd;
        use crate::dsd_uac2_profiles::{
            Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdProfile,
        };

        let raw: Vec<u8> = (0usize..2 * 65_536)
            .map(|index| (index.wrapping_mul(31).wrapping_add(7) & 0xff) as u8)
            .collect();
        let path = std::env::temp_dir().join(format!(
            "flowery-dsd-uac2-stream-{}.dff",
            std::process::id()
        ));
        std::fs::write(&path, build_stream_test_dff(&raw)).unwrap();
        let file = File::open(&path).unwrap();
        let mut decoder = super::StreamDecoder::new(file.as_raw_fd(), -1, "dff").unwrap();

        let profile = Uac2NativeDsdProfile {
            vendor_id: 0x1234,
            product_id: 0x5678,
            interface_number: 2,
            alternate_setting: 3,
            channels: 2,
            subslot_bytes: 4,
            bit_resolution: 32,
            packing: Uac2DsdPacking::Word32Le,
            bit_order: Uac2DsdBitOrder::MostSignificantBitFirst,
            clock_divisor: 32,
        };
        assert!(decoder.configure_dsd_usb_output_with_uac2_profile(
            96_000, 2, 32, 4, 0x01, profile,
        ).is_err());
        assert!(decoder.configure_dsd_usb_output_with_uac2_profile(
            88_200, 2, 32, 4, 0x81, profile,
        ).is_err());
        decoder.configure_dsd_usb_output_with_uac2_profile(
            88_200, 2, 32, 4, 0x01, profile,
        ).unwrap();

        let first = decoder.read_dsd_usb_bytes(64).unwrap().unwrap();
        assert_eq!(first.len(), 64 * 2 * 4);
        assert_eq!(decoder.dsd_position_source_samples, 64 * 32);

        // Pause is represented by withholding reads; resume must continue from
        // the exact next transport frame without resetting the profile serializer.
        let paused_position = decoder.dsd_position_source_samples;
        assert_eq!(decoder.dsd_position_source_samples, paused_position);
        let resumed = decoder.read_dsd_usb_bytes(64).unwrap().unwrap();
        assert_eq!(resumed.len(), 64 * 2 * 4);
        assert_eq!(decoder.dsd_position_source_samples, paused_position + 64 * 32);

        decoder.seek_to(10).unwrap();
        assert_eq!(decoder.dsd_position_ms, 10);
        let seek_source_position = decoder.dsd_position_source_samples;
        assert!(seek_source_position >= 28_224);
        assert!(seek_source_position < 28_224 + 32);
        let after_seek = decoder.read_dsd_usb_bytes(32).unwrap().unwrap();
        assert_eq!(after_seek.len(), 32 * 2 * 4);
        assert_eq!(decoder.dsd_position_source_samples, seek_source_position + 32 * 32);

        while let Some(bytes) = decoder.read_dsd_usb_bytes(16_384).unwrap() {
            assert!(!bytes.is_empty());
            assert_eq!(bytes.len() % (2 * 4), 0);
        }
        assert!(decoder.dsd_eof);
        assert_eq!(decoder.read_dsd_usb_bytes(16).unwrap(), None);

        drop(decoder);
        drop(file);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn album_decoder_path_applies_album_gain_instead_of_track_gain() {
        let metadata = ReplayGainMetadata::from_values(
            Some("-8.00 dB"), None, Some("-5.00 dB"), None,
        );
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Album,
            prevent_clipping: false,
            ..ReplayGainSettings::default()
        };
        let mut samples = UsbPcmSamples::S16(vec![10_000, -10_000]);
        apply_stream_replay_gain(&mut samples, metadata, settings).unwrap();

        let expected_gain = 10.0_f32.powf(-5.0 / 20.0);
        let expected = (10_000.0_f32 * expected_gain).round() as i16;
        assert_eq!(samples, UsbPcmSamples::S16(vec![expected, -expected]));
    }

    #[test]
    fn album_decoder_path_applies_track_gain_when_album_gain_is_missing() {
        let metadata = ReplayGainMetadata::from_values(
            Some("-9.93 dB"), Some("0.5"), None, None,
        );
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Album,
            prevent_clipping: false,
            ..ReplayGainSettings::default()
        };
        let mut samples = UsbPcmSamples::S16(vec![10_000, -10_000]);
        apply_stream_replay_gain(&mut samples, metadata, settings).unwrap();

        let expected_gain = 10.0_f32.powf(-9.93 / 20.0);
        let expected = (10_000.0_f32 * expected_gain).round() as i16;
        assert_eq!(samples, UsbPcmSamples::S16(vec![expected, -expected]));
    }

    #[test]
    fn album_decoder_path_falls_back_to_track_peak_for_clipping_protection() {
        let metadata = ReplayGainMetadata::from_values(
            Some("6.00 dB"), Some("1.2"), None, None,
        );
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Album,
            prevent_clipping: true,
            ..ReplayGainSettings::default()
        };
        let mut samples = UsbPcmSamples::S16(vec![10_000, -10_000]);
        apply_stream_replay_gain(&mut samples, metadata, settings).unwrap();

        let limited_gain = 1.0 / 1.2_f32;
        let expected = (10_000.0_f32 * limited_gain).round() as i16;
        assert_eq!(samples, UsbPcmSamples::S16(vec![expected, -expected]));
    }

    #[test]
    fn prebuffer_wait_accepts_minimum_queue_or_short_track_eof() {
        assert!(!stream_prebuffer_ready(0, 4_800, 0));
        assert!(!stream_prebuffer_ready(4_799, 4_800, 0));
        assert!(stream_prebuffer_ready(4_800, 4_800, 0));
        assert!(stream_prebuffer_ready(12_000, 4_800, 0));
        assert!(stream_prebuffer_ready(320, 4_800, 1));
        assert!(!stream_prebuffer_ready(0, 4_800, 1));
        assert!(!stream_prebuffer_ready(4_799, 4_800, 2));
    }

    use super::*;
    use crate::pcm_format::quantize_signed_pcm;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn aaudio_seek_requests_enforce_latest_epoch_and_cancellation() {
        use crate::playback_session::AAudioSeekRequest;
        let older = AAudioSeekRequest { epoch: 7, max_frames: 128, position_ms: 100,
            segment_start_ms: 0, segment_end_ms: -1 };
        let latest = AAudioSeekRequest { epoch: 8, max_frames: 128, position_ms: 900,
            segment_start_ms: 0, segment_end_ms: -1 };
        assert!(aaudio_seek_request_is_current(&older, 7, false));
        assert!(!aaudio_seek_request_is_current(&older, 8, false));
        assert!(aaudio_seek_request_is_current(&latest, 8, false));
        assert!(!aaudio_seek_request_is_current(&latest, 8, true));
    }

    #[test]
    fn aaudio_seek_race_discards_old_request_after_new_epoch_is_published() {
        use crate::playback_session::AAudioSeekRequest;
        let epoch = AtomicU64::new(11);
        let in_flight = AAudioSeekRequest { epoch: 11, max_frames: 64, position_ms: 250,
            segment_start_ms: 0, segment_end_ms: -1 };
        epoch.store(12, Ordering::Release);
        let newest = AAudioSeekRequest { epoch: 12, max_frames: 64, position_ms: 1_250,
            segment_start_ms: 0, segment_end_ms: -1 };
        assert!(!aaudio_seek_request_is_current(&in_flight, epoch.load(Ordering::Acquire), false));
        assert!(aaudio_seek_request_is_current(&newest, epoch.load(Ordering::Acquire), false));
    }
    #[test]
    fn presentation_frame_count_excludes_encoder_delay_and_padding() {
        assert_eq!(
            presentation_frame_count(Some(100_000), Some(576), Some(1_024)),
            Some(98_400)
        );
    }

    #[test]
    fn presentation_frame_count_preserves_untrimmed_and_unknown_lengths() {
        assert_eq!(presentation_frame_count(Some(48_000), None, None), Some(48_000));
        assert_eq!(presentation_frame_count(None, Some(312), Some(1_200)), None);
    }

    #[test]
    fn presentation_frame_count_saturates_when_trim_metadata_exceeds_stream_length() {
        assert_eq!(
            presentation_frame_count(Some(1_000), Some(700), Some(500)),
            Some(0)
        );
    }

    #[test]
    fn presentation_duration_uses_trimmed_frames_and_rejects_invalid_rate() {
        assert_eq!(
            presentation_duration_ms(Some(100_000), Some(576), Some(1_024), 44_100),
            2_231
        );
        assert_eq!(presentation_duration_ms(Some(48_000), None, None, 48_000), 1_000);
        assert_eq!(presentation_duration_ms(Some(48_000), None, None, 0), 0);
        assert_eq!(presentation_duration_ms(None, None, None, 48_000), 0);
    }

    #[test]
    fn alac_bit_depth_reads_mandatory_magic_cookie_configuration() {
        for bit_depth in [16_u8, 20, 24, 32] {
            let mut cookie = vec![0_u8; 24];
            cookie[5] = bit_depth;
            assert_eq!(alac_bit_depth(Some(&cookie)), Some(bit_depth));
        }

        let mut extended_cookie = vec![0_u8; 48];
        extended_cookie[5] = 24;
        assert_eq!(alac_bit_depth(Some(&extended_cookie)), Some(24));
    }

    #[test]
    fn alac_bit_depth_rejects_missing_or_invalid_magic_cookie_data() {
        assert_eq!(alac_bit_depth(None), None);
        assert_eq!(alac_bit_depth(Some(&[0_u8; 23])), None);
        assert_eq!(alac_bit_depth(Some(&[0_u8; 47])), None);

        let mut cookie = vec![0_u8; 24];
        for invalid_depth in [0_u8, 8, 12, 18, 40] {
            cookie[5] = invalid_depth;
            assert_eq!(alac_bit_depth(Some(&cookie)), None);
        }
    }

    #[test]
    fn alac_channel_count_reads_mandatory_magic_cookie_configuration() {
        let mut cookie = vec![0_u8; 24];
        cookie[9] = 2;
        assert_eq!(alac_channel_count(Some(&cookie)), Some(2));

        let mut extended_cookie = vec![0_u8; 48];
        extended_cookie[9] = 6;
        assert_eq!(alac_channel_count(Some(&extended_cookie)), Some(6));
    }

    #[test]
    fn alac_channel_count_rejects_invalid_magic_cookie_data() {
        assert_eq!(alac_channel_count(None), None);
        assert_eq!(alac_channel_count(Some(&[0_u8; 23])), None);
        assert_eq!(alac_channel_count(Some(&[0_u8; 47])), None);

        let mut invalid_channels = vec![0_u8; 24];
        invalid_channels[9] = 0;
        assert_eq!(alac_channel_count(Some(&invalid_channels)), None);
        invalid_channels[9] = 9;
        assert_eq!(alac_channel_count(Some(&invalid_channels)), None);
    }

    #[test]
    fn generic_pcm_quantization_handles_supported_valid_bit_widths() {
        for bits in [8, 16, 20, 24, 32] {
            let negative_limit = -(1_i64 << (bits - 1));
            let positive_limit = (1_i64 << (bits - 1)) - 1;
            assert_eq!(quantize_signed_pcm(-1.0, 1.0, bits), negative_limit);
            assert_eq!(quantize_signed_pcm(1.0, 1.0, bits), positive_limit);
            assert_eq!(quantize_signed_pcm(0.0, 0.5, bits), 0);
            assert_eq!(quantize_signed_pcm(f32::NAN, 1.0, bits), 0);
        }
    }

    #[test]
    fn normalized_f32_round_trip_preserves_supported_integer_pcm_samples() {
        for bits in [8_u8, 16, 24] {
            let scale = (1_i64 << (bits - 1)) as f32;
            let values = [
                -(1_i64 << (bits - 1)),
                -((1_i64 << (bits - 1)) / 2),
                -1,
                0,
                1,
                (1_i64 << (bits - 1)) / 2,
                (1_i64 << (bits - 1)) - 1,
            ];
            for value in values {
                let normalized = value as f32 / scale;
                assert_eq!(
                    quantize_signed_pcm(normalized, 1.0, bits),
                    value,
                    "{bits}-bit integer sample {value} changed during normalized-f32 packing"
                );
            }
        }
    }

    
    
    
    
    
    #[test]
    fn aaudio_seek_target_is_clamped_to_the_active_segment() {
        let bounded = crate::playback_session::AAudioSeekRequest {
            epoch: 0,
            max_frames: 8192,
            position_ms: 900,
            segment_start_ms: 1_000,
            segment_end_ms: 4_000,
        };
        assert_eq!(clamp_aaudio_seek_target(&bounded), 1_000);

        let beyond_end = crate::playback_session::AAudioSeekRequest {
            position_ms: 9_000,
            ..bounded
        };
        assert_eq!(clamp_aaudio_seek_target(&beyond_end), 4_000);

        let unbounded = crate::playback_session::AAudioSeekRequest {
            segment_end_ms: -1,
            ..bounded
        };
        assert_eq!(clamp_aaudio_seek_target(&unbounded), 1_000);
    }

    #[test]
    fn seek_frame_conversion_saturates_instead_of_wrapping() {
        assert_eq!(milliseconds_to_frames(u64::MAX, 192_000), u64::MAX);
        assert_eq!(milliseconds_to_frames(1_000, 48_000), 48_000);
    }

    #[test]
    fn container_timestamp_conversion_uses_exact_rational_time_base_arithmetic() {
        use symphonia::core::units::TimeBase;

        assert_eq!(timestamp_to_milliseconds(48_000, Some(TimeBase::try_new(1, 48_000).unwrap()), 0), 1_000);
        assert_eq!(timestamp_to_milliseconds(90_000, Some(TimeBase::try_new(1, 90_000).unwrap()), 0), 1_000);
        assert_eq!(timestamp_to_milliseconds(1_001, Some(TimeBase::try_new(1, 3).unwrap()), 0), 333_666);
        assert_eq!(timestamp_to_milliseconds(u64::MAX, Some(TimeBase::try_new(1, 1).unwrap()), 0), u64::MAX);
        assert_eq!(timestamp_to_milliseconds(10, None, 123), 123);
        assert_eq!(timestamp_to_milliseconds(10, Some(TimeBase::default()), 123), 10_000);
    }

    #[test]
    fn aaudio_segment_seek_window_stays_relative_and_stops_at_segment_end() {
        assert_eq!(
            aaudio_seek_frame_window(2_500, 2_000, Some(5_000), 48_000),
            (24_000, Some(120_000)),
        );
        assert_eq!(
            aaudio_seek_frame_window(5_000, 2_000, Some(5_000), 48_000),
            (144_000, Some(0)),
        );
        assert_eq!(
            aaudio_seek_frame_window(1_000, 2_000, Some(5_000), 48_000),
            (0, Some(144_000)),
        );
        assert_eq!(
            aaudio_seek_frame_window(2_500, 2_000, None, 44_100),
            (22_050, None),
        );
    }

}

/// Diagnostic full-stream decoder benchmark used by Android instrumentation tests.
/// It decodes to EOF without opening an audio output device and reuses the typed
/// destination buffer, matching the decoder's worker-side chunk ownership model.
/// Result: [frames, packets, sample_rate, channels, valid_bits, data_format,
/// duration_ms, peak_combined_typed_buffer_capacity_samples].
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeDecodeStreamForBenchmark(
    mut unowned_env: EnvUnowned<'_>, _class: JClass, fd: jint, extension: JString,
) -> jni::sys::jlongArray {
    unowned_env.with_env(|env| -> jni::errors::Result<jni::sys::jlongArray> {
        Ok((|| -> jni::sys::jlongArray {
    let extension = match extension.try_to_string(env) {
        Ok(value) => value.to_string(),
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string());
            return std::ptr::null_mut();
        }
    };
    let mut decoder = match StreamDecoder::new(fd, -1, &extension) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
            return std::ptr::null_mut();
        }
    };
    if decoder.is_dsd() {
        let _ = crate::jni_helpers::throw_new(env, 
            "java/lang/IllegalArgumentException",
            "The PCM decoder benchmark accepts PCM codecs, not DSD streams",
        );
        return std::ptr::null_mut();
    }

    let sample_rate = decoder.source_rate;
    let channels = decoder.channels;
    let mut valid_bits = decoder.source_bits;
    let mut data_format = decoder.source_data_format;
    let mut decoded_frames = 0_u64;
    let mut decoded_packets = 0_u64;
    let mut reusable_output = crate::pcm_format::UsbPcmSamples::Empty;
    let mut peak_buffer_capacity = 0_usize;

    loop {
        match decoder.decode_packet() {
            Ok(true) => {
                decoded_packets = decoded_packets.saturating_add(1);
                let Some(pending) = decoder.usb_pending.as_mut() else {
                    let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", "Decoder produced no pending PCM buffer");
                    return std::ptr::null_mut();
                };
                let take = pending.len();
                if take == 0 {
                    continue;
                }
                if let Err(error) = pending.drain_into(take, &mut reusable_output) {
                    let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                    return std::ptr::null_mut();
                }
                if decoded_packets == 1 {
                    // WAV and other lossless container probes may omit sample_format.
                    // Publish the representation actually emitted by Symphonia.
                    match crate::pcm_format::decoded_output_format(&reusable_output, valid_bits) {
                        Ok((actual_bits, actual_format)) => {
                            valid_bits = actual_bits;
                            data_format = actual_format;
                        }
                        Err(error) => {
                            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                            return std::ptr::null_mut();
                        }
                    }
                }
                decoded_frames = decoded_frames.saturating_add((reusable_output.len() / channels) as u64);
                peak_buffer_capacity = peak_buffer_capacity.max(
                    pending.capacity().saturating_add(reusable_output.capacity()),
                );
            }
            Ok(false) => break,
            Err(error) => {
                let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error);
                return std::ptr::null_mut();
            }
        }
    }

    let duration_ms = decoder.duration_ms;
    let values: [jni::sys::jlong; 8] = [
        decoded_frames.min(i64::MAX as u64) as jni::sys::jlong,
        decoded_packets.min(i64::MAX as u64) as jni::sys::jlong,
        sample_rate.min(i64::MAX as usize) as jni::sys::jlong,
        channels.min(i64::MAX as usize) as jni::sys::jlong,
        i64::from(valid_bits) as jni::sys::jlong,
        i64::from(data_format) as jni::sys::jlong,
        duration_ms.min(i64::MAX as u64) as jni::sys::jlong,
        peak_buffer_capacity.min(i64::MAX as usize) as jni::sys::jlong,
    ];
    let output = match env.new_long_array(values.len()) {
        Ok(value) => value,
        Err(error) => {
            let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
            return std::ptr::null_mut();
        }
    };
    if let Err(error) = output.set_region(env, 0, &values) {
        let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string());
        return std::ptr::null_mut();
    }
    output.into_raw()

        })())
    }).resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}
