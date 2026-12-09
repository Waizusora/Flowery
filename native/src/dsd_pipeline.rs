//! Streaming DSD source-to-output routing for DSF and DSDIFF/DFF files.
//!
//! This layer owns the stateful DST decoder, optional DSTC verification, and
//! output encoder for one playback stream. It emits bounded owned chunks;
//! transport workers remain responsible for USB/AAudio scheduling and writes.

use std::io::Read;

use crate::dsd_engine::{DopEncoder, DsdPcmConverter};
use crate::dsd_file_reader::{DsdChunk, DsdFileReader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DsdOutputMode {
    /// Raw interleaved MSB-first DSD bytes for a Native DSD-capable transport.
    NativeDsd,
    /// DoP 1.1 words. Each word contains a 16-bit DSD payload and marker byte.
    Dop,
    /// Convert DSD to signed integer PCM at or below the requested rate.
    Pcm {
        max_output_rate: u32,
        output_bits: u32,
        dither_seed: u64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DsdOutputChunk {
    NativeDsd {
        sample_rate: u32,
        channels: usize,
        bytes: Vec<u8>,
    },
    Dop {
        carrier_rate: u32,
        channels: usize,
        words: Vec<u32>,
    },
    Pcm {
        sample_rate: u32,
        channels: usize,
        bits: u32,
        samples: Vec<i32>,
    },
}

/// One independent, stateful DSD playback pipeline.
///
/// Select Native DSD or DoP only after the USB capability/clock resolver has
/// confirmed that the DAC supports the required transport. PCM mode is the
/// software fallback; its output is ordinary signed PCM, never DoP.
pub(super) struct DsdPlaybackPipeline<R: Read> {
    reader: DsdFileReader<R>,
    mode: DsdOutputMode,
    sample_rate: u32,
    channels: usize,
    dst_decoder: Option<crate::dst_decoder::DstFrameDecoder>,
    dop_encoder: Option<DopEncoder>,
    pcm_converter: Option<DsdPcmConverter>,
    decoded: Vec<u8>,
    pending_native_bytes: Vec<u8>,
    pending_dop_words: Vec<u32>,
    pending_pcm_samples: Vec<i32>,
    eof_flushed: bool,
}

impl<R: Read> DsdPlaybackPipeline<R> {
    pub(super) fn new(reader: R, mode: DsdOutputMode) -> Result<Self, String> {
        let reader = DsdFileReader::new(reader)?;
        let sample_rate = reader.sample_rate();
        let channels = reader.channels();
        let dst_decoder = if reader.is_dst() {
            Some(crate::dst_decoder::DstFrameDecoder::new(sample_rate, channels)?)
        } else {
            None
        };

        let (dop_encoder, pcm_converter) = match mode {
            DsdOutputMode::NativeDsd => (None, None),
            DsdOutputMode::Dop => {
                if sample_rate % 16 != 0 {
                    return Err("DSD sample rate cannot form an integral DoP carrier rate".into());
                }
                (Some(DopEncoder::new(channels)?), None)
            }
            DsdOutputMode::Pcm { max_output_rate, output_bits, dither_seed } => {
                (None, Some(DsdPcmConverter::new(
                    sample_rate, channels, max_output_rate, output_bits, dither_seed,
                )?))
            }
        };

        Ok(Self {
            reader,
            mode,
            sample_rate,
            channels,
            dst_decoder,
            dop_encoder,
            pcm_converter,
            decoded: Vec::new(),
            pending_native_bytes: Vec::new(),
            pending_dop_words: Vec::new(),
            pending_pcm_samples: Vec::new(),
            eof_flushed: false,
        })
    }

    pub(super) fn sample_rate(&self) -> u32 { self.sample_rate }
    pub(super) fn channels(&self) -> usize { self.channels }
    pub(super) fn is_dst(&self) -> bool { self.dst_decoder.is_some() }

    /// Returns the next non-empty output chunk. EOF flushes the PCM FIR tail
    /// exactly once; an incomplete final DoP frame is a hard stream error.
    pub(super) fn next_chunk(&mut self) -> Result<Option<DsdOutputChunk>, String> {
        if self.eof_flushed {
            return Ok(None);
        }

        loop {
            enum SourceChunk {
                Raw(Vec<u8>),
                Dst(Vec<u8>, Option<[u8; 4]>),
            }

            let source = match self.reader.next_chunk()? {
                Some(DsdChunk::Raw(bytes)) => SourceChunk::Raw(bytes.to_vec()),
                Some(DsdChunk::DstFrame { frame, crc }) => {
                    SourceChunk::Dst(frame.to_vec(), crc)
                }
                None => {
                    self.eof_flushed = true;
                    return self.flush_output();
                }
            };

            match source {
                SourceChunk::Raw(bytes) => self.route_decoded(&bytes)?,
                SourceChunk::Dst(frame, crc) => {
                    let decoder = self.dst_decoder.as_mut()
                        .ok_or("DST frame received without a configured DST decoder")?;
                    decoder.decode_frame(&frame, &mut self.decoded)?;
                    if let Some(expected_crc) = crc {
                        crate::dst_crc::verify(&self.decoded, &expected_crc)
                            .map_err(|error| format!("DSTC integrity verification failed: {error:?}"))?;
                    }
                    // A frame is not visible to any output encoder until decoding
                    // and its optional integrity check have both succeeded.
                    let decoded = std::mem::take(&mut self.decoded);
                    let result = self.route_decoded(&decoded);
                    self.decoded = decoded;
                    result?;
                }
            }

            if let Some(output) = self.take_output()? {
                return Ok(Some(output));
            }
        }
    }

    fn route_decoded(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() % self.channels != 0 {
            return Err("Decoded DSD chunk is not aligned to complete channel frames".into());
        }
        match self.mode {
            DsdOutputMode::NativeDsd => {
                self.pending_native_bytes.extend_from_slice(bytes);
            }
            DsdOutputMode::Dop => {
                // The DoP encoder retains incomplete two-byte/channel frames.
                self.dop_encoder.as_mut().ok_or("DoP encoder is not initialized")?
                    .process_interleaved(bytes, &mut self.pending_dop_words)?;
            }
            DsdOutputMode::Pcm { .. } => {
                self.pcm_converter.as_mut().ok_or("PCM converter is not initialized")?
                    .process_interleaved(bytes, &mut self.pending_pcm_samples)?;
            }
        }
        Ok(())
    }

    fn take_output(&mut self) -> Result<Option<DsdOutputChunk>, String> {
        match self.mode {
            DsdOutputMode::NativeDsd => {
                if self.pending_native_bytes.is_empty() { return Ok(None); }
                Ok(Some(DsdOutputChunk::NativeDsd {
                    sample_rate: self.sample_rate,
                    channels: self.channels,
                    bytes: std::mem::take(&mut self.pending_native_bytes),
                }))
            }
            DsdOutputMode::Dop => {
                if self.pending_dop_words.is_empty() { return Ok(None); }
                Ok(Some(DsdOutputChunk::Dop {
                    carrier_rate: self.sample_rate / 16,
                    channels: self.channels,
                    words: std::mem::take(&mut self.pending_dop_words),
                }))
            }
            DsdOutputMode::Pcm { output_bits, .. } => {
                if self.pending_pcm_samples.is_empty() { return Ok(None); }
                let converter = self.pcm_converter.as_ref().ok_or("PCM converter is not initialized")?;
                Ok(Some(DsdOutputChunk::Pcm {
                    sample_rate: converter.output_rate(),
                    channels: self.channels,
                    bits: output_bits,
                    samples: std::mem::take(&mut self.pending_pcm_samples),
                }))
            }
        }
    }

    fn flush_output(&mut self) -> Result<Option<DsdOutputChunk>, String> {
        match self.mode {
            DsdOutputMode::NativeDsd => Ok(None),
            DsdOutputMode::Dop => {
                self.dop_encoder.as_ref().ok_or("DoP encoder is not initialized")?.finish()?;
                self.take_output()
            }
            DsdOutputMode::Pcm { .. } => {
                let converter = self.pcm_converter.as_mut().ok_or("PCM converter is not initialized")?;
                converter.finish(&mut self.pending_pcm_samples);
                self.take_output()
            }
        }
    }

}
