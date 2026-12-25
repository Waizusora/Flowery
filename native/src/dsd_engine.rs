//! Pure-Rust DSD conversion and DoP framing primitives.
//!
//! The input layout is DSDIFF-style: channels interleaved one byte at a time,
//! with the earliest DSD bit in the most-significant bit. The file reader layer
//! is responsible for normalizing DSF's LSB-first layout before calling here.

use dsd_pcm::dop::DopPacker;
use dsd_pcm::{BitOrder, Decimator, Quantizer};
use crate::high_quality_resampler::SincResampler;

/// Stateful DSD-to-PCM conversion for one playback stream.
///
/// The converter keeps FIR and dither state across calls. Call finish exactly
/// once at natural EOF; construct/reset the stream after a seek.
pub(super) struct DsdPcmConverter {
    #[cfg(test)]
    dsd_rate: u32,
    channels: usize,
    #[cfg(test)]
    max_output_rate: u32,
    target_output_rate: u32,
    decimator_output_rate: u32,
    resampler: Option<SincResampler>,
    #[cfg(test)]
    output_bits: u32,
    #[cfg(test)]
    dither_seed: u64,
    decimator: Decimator,
    quantizer: Quantizer,
    float_scratch: Vec<f64>,
}

impl DsdPcmConverter {
    pub(super) fn new(
        dsd_rate: u32,
        channels: usize,
        max_output_rate: u32,
        output_bits: u32,
        dither_seed: u64,
    ) -> Result<Self, String> {
        let target_output_rate = Decimator::with_max_output_rate(
            dsd_rate, channels, max_output_rate,
        )
        .map_err(|error| format!("Unable to inspect DSD decimator output rate: {error:?}"))?
        .output_rate();
        Self::new_with_output_rate(
            dsd_rate, channels, max_output_rate, target_output_rate, output_bits, dither_seed,
        )
    }

    pub(super) fn new_with_output_rate(
        dsd_rate: u32,
        channels: usize,
        max_decimator_rate: u32,
        target_output_rate: u32,
        output_bits: u32,
        dither_seed: u64,
    ) -> Result<Self, String> {
        if target_output_rate == 0 {
            return Err("DSD PCM target output rate must be non-zero".into());
        }
        let decimator = Decimator::with_max_output_rate(
            dsd_rate, channels, max_decimator_rate,
        )
        .map_err(|error| format!("Unable to initialize DSD decimator: {error:?}"))?
        .with_bit_order(BitOrder::MsbFirst);
        let decimator_output_rate = decimator.output_rate();
        let resampler = if decimator_output_rate == target_output_rate {
            None
        } else {
            Some(SincResampler::new(decimator_output_rate, target_output_rate, channels)
                .map_err(|error| format!("Unable to initialize DSD PCM sample-rate converter: {error}"))?)
        };
        let quantizer = Quantizer::new(output_bits)
            .map_err(|error| format!("Unsupported DSD PCM output depth: {error:?}"))?
            .with_seed(dither_seed);

        Ok(Self {
            #[cfg(test)] dsd_rate,
            channels,
            #[cfg(test)] max_output_rate: max_decimator_rate,
            target_output_rate, decimator_output_rate, resampler,
            #[cfg(test)] output_bits,
            #[cfg(test)] dither_seed,
            decimator, quantizer,
            float_scratch: Vec::new(),
        })
    }

    #[cfg(test)]
    pub(super) fn channels(&self) -> usize {
        self.channels
    }

    pub(super) fn output_rate(&self) -> u32 {
        self.target_output_rate
    }

    pub(super) fn decimator_rate(&self) -> u32 {
        self.decimator_output_rate
    }

    #[cfg(test)]
    pub(super) fn output_bits(&self) -> u32 {
        self.output_bits
    }

    /// Converts one interleaved DSD chunk and appends right-aligned signed PCM
    /// codes to output. Chunk length must contain complete channel frames.
    pub(super) fn process_interleaved(
        &mut self,
        input: &[u8],
        output: &mut Vec<i32>,
    ) -> Result<(), String> {
        if self.channels == 0 || !input.len().is_multiple_of(self.channels) {
            return Err("DSD input does not contain complete interleaved channel frames".into());
        }
        self.float_scratch.clear();
        self.decimator
            .process_interleaved(input, &mut self.float_scratch)
            .map_err(|error| format!("DSD-to-PCM conversion failed: {error:?}"))?;
        if let Some(resampler) = self.resampler.as_mut() {
            let converted = resampler.process(&self.float_scratch)
                .map_err(|error| format!("DSD PCM sample-rate conversion failed: {error}"))?;
            self.quantizer.quantize(&converted, output);
        } else {
            self.quantizer.quantize(&self.float_scratch, output);
        }
        Ok(())
    }

    /// Flushes the FIR tail at natural EOF. Do not call this on a seek boundary.
    pub(super) fn finish(&mut self, output: &mut Vec<i32>) -> Result<(), String> {
        self.float_scratch.clear();
        self.decimator.finish(&mut self.float_scratch);
        if let Some(resampler) = self.resampler.as_mut() {
            let converted = resampler.process(&self.float_scratch)
                .map_err(|error| format!("DSD PCM sample-rate conversion failed while flushing decimator: {error}"))?;
            self.quantizer.quantize(&converted, output);
            let tail = resampler.finish()
                .map_err(|error| format!("DSD PCM sample-rate conversion EOF flush failed: {error}"))?;
            self.quantizer.quantize(&tail, output);
        } else {
            self.quantizer.quantize(&self.float_scratch, output);
        }
        Ok(())
    }

    /// Starts a fresh DSD segment and deterministic dither sequence.
    #[cfg(test)]
    pub(super) fn reset(&mut self) -> Result<(), String> {
        self.decimator = Decimator::with_max_output_rate(
            self.dsd_rate, self.channels, self.max_output_rate,
        )
        .map_err(|error| format!("Unable to reset DSD decimator: {error:?}"))?
        .with_bit_order(BitOrder::MsbFirst);
        self.decimator_output_rate = self.decimator.output_rate();
        self.resampler = if self.decimator_output_rate == self.target_output_rate {
            None
        } else {
            Some(SincResampler::new(self.decimator_output_rate, self.target_output_rate, self.channels)
                .map_err(|error| format!("Unable to reset DSD PCM sample-rate converter: {error}"))?)
        };
        self.quantizer = Quantizer::new(self.output_bits)
            .map_err(|error| format!("Unable to reset DSD quantizer: {error:?}"))?
            .with_seed(self.dither_seed);
        self.float_scratch.clear();
        Ok(())
    }
}

/// Stateful DoP 1.1 packer.
///
/// Partial per-channel byte pairs are retained across calls. This allows the
/// producer's chunk boundaries to differ from the DoP frame boundaries without
/// resetting the marker sequence or losing DSD bytes.
pub(super) struct DopEncoder {
    channels: usize,
    packer: DopPacker,
    pending: Vec<u8>,
}

impl DopEncoder {
    pub(super) fn new(channels: usize) -> Result<Self, String> {
        let packer = DopPacker::new(channels)
            .map_err(|error| format!("Unable to initialize DoP packer: {error:?}"))?
            .with_bit_order(BitOrder::MsbFirst);
        Ok(Self {
            channels,
            packer,
            pending: Vec::new(),
        })
    }

    /// Packs complete DoP frames, retaining an incomplete tail for the next call.
    pub(super) fn process_interleaved(
        &mut self,
        input: &[u8],
        output: &mut Vec<u32>,
    ) -> Result<(), String> {
        if self.channels == 0 || !input.len().is_multiple_of(self.channels) {
            return Err("DoP input does not contain complete interleaved channel frames".into());
        }
        self.pending.extend_from_slice(input);
        let bytes_per_dop_frame = self.channels
            .checked_mul(2)
            .ok_or_else(|| "DoP frame size overflow".to_string())?;
        let complete_len = self.pending.len() / bytes_per_dop_frame * bytes_per_dop_frame;
        if complete_len == 0 {
            return Ok(());
        }
        self.packer
            .pack_interleaved(&self.pending[..complete_len], output)
            .map_err(|error| format!("DoP 1.1 packing failed: {error:?}"))?;
        self.pending.drain(..complete_len);
        Ok(())
    }

    /// Rejects a truncated final DoP frame instead of silently dropping DSD bits.
    pub(super) fn finish(&self) -> Result<(), String> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err("DSD stream ended with an incomplete DoP frame".into())
        }
    }

    #[cfg(test)]
    pub(super) fn reset(&mut self) {
        self.packer.reset();
        self.pending.clear();
    }
}

/// Converts the 24-bit DoP word to the left-aligned representation expected by
/// a 32-bit PCM subslot. A 24-bit subslot must instead serialize the low 3 bytes.
#[cfg(test)]
pub(super) fn dop_word_to_pcm32(word: u32) -> u32 {
    (word & 0x00ff_ffff) << 8
}

#[cfg(test)]
mod tests {
    use super::{dop_word_to_pcm32, DopEncoder, DsdPcmConverter};
    use dsd_pcm::dop::DopUnpacker;

    #[test]
    fn dsd64_stereo_decimates_to_88200_hz() {
        let converter = DsdPcmConverter::new(2_822_400, 2, 96_000, 24, 7).unwrap();
        assert_eq!(converter.channels(), 2);
        assert_eq!(converter.output_rate(), 88_200);
        assert_eq!(converter.output_bits(), 24);
    }

    #[test]
    fn dsd64_128_and_256_decimate_to_44100_then_resample_to_48000() {
        for dsd_rate in [2_822_400, 5_644_800, 11_289_600] {
            let mut converter = DsdPcmConverter::new_with_output_rate(
                dsd_rate, 2, 48_000, 48_000, 24, 0x1234,
            ).unwrap();
            assert_eq!(converter.decimator_rate(), 44_100, "DSD rate {dsd_rate}");
            assert_eq!(converter.output_rate(), 48_000);
            let input = vec![0x69; 2 * 32_768];
            let mut output = Vec::new();
            for chunk in input.chunks(2 * 257) {
                converter.process_interleaved(chunk, &mut output).unwrap();
            }
            converter.finish(&mut output).unwrap();
            assert!(!output.is_empty(), "DSD rate {dsd_rate}");
            assert!(output.len() % 2 == 0, "DSD rate {dsd_rate}");
        }
    }

    #[test]
    fn dsd_pcm_resampling_is_independent_of_dsd_chunk_boundaries() {
        let input: Vec<u8> = (0usize..2 * 32_768)
            .map(|index| (index.wrapping_mul(29).wrapping_add(7) & 0xff) as u8)
            .collect();
        let mut whole = DsdPcmConverter::new_with_output_rate(
            2_822_400, 2, 48_000, 48_000, 24, 0x9876,
        ).unwrap();
        let mut expected = Vec::new();
        whole.process_interleaved(&input, &mut expected).unwrap();
        whole.finish(&mut expected).unwrap();

        let mut chunked = DsdPcmConverter::new_with_output_rate(
            2_822_400, 2, 48_000, 48_000, 24, 0x9876,
        ).unwrap();
        let mut actual = Vec::new();
        for chunk in input.chunks(2 * 193) {
            chunked.process_interleaved(chunk, &mut actual).unwrap();
        }
        chunked.finish(&mut actual).unwrap();
        assert_eq!(actual, expected);
    }

    #[test]
    fn dsd_conversion_is_independent_of_input_chunk_boundaries() {
        let input: Vec<u8> = (0usize..2 * 8192)
            .map(|index| (index.wrapping_mul(37).wrapping_add(13) & 0xff) as u8)
            .collect();

        let mut whole = DsdPcmConverter::new(2_822_400, 2, 96_000, 24, 0x1234).unwrap();
        let mut whole_output = Vec::new();
        whole.process_interleaved(&input, &mut whole_output).unwrap();
        whole.finish(&mut whole_output).unwrap();

        let mut chunked = DsdPcmConverter::new(2_822_400, 2, 96_000, 24, 0x1234).unwrap();
        let mut chunked_output = Vec::new();
        for chunk in input.chunks(2 * 137) {
            chunked.process_interleaved(chunk, &mut chunked_output).unwrap();
        }
        chunked.finish(&mut chunked_output).unwrap();

        assert_eq!(chunked_output, whole_output);
        assert_eq!(whole_output.len(), 4096);
    }

    #[test]
    fn converter_reset_restarts_filter_and_dither_state() {
        let input = vec![0x69; 2 * 4096];
        let mut converter = DsdPcmConverter::new(2_822_400, 2, 96_000, 24, 0x55aa).unwrap();

        let mut first = Vec::new();
        converter.process_interleaved(&input, &mut first).unwrap();
        converter.finish(&mut first).unwrap();

        converter.reset().unwrap();
        let mut second = Vec::new();
        converter.process_interleaved(&input, &mut second).unwrap();
        converter.finish(&mut second).unwrap();

        assert_eq!(second, first);
    }

    #[test]
    fn converter_rejects_incomplete_interleaved_channel_frame() {
        let mut converter = DsdPcmConverter::new(2_822_400, 2, 96_000, 24, 1).unwrap();
        assert!(converter.process_interleaved(&[0x69], &mut Vec::new()).is_err());
    }

    #[test]
    fn dop_markers_alternate_and_chunked_round_trip_is_lossless() {
        let input = [0x11, 0x21, 0x12, 0x22, 0x13, 0x23, 0x14, 0x24];
        let mut encoder = DopEncoder::new(2).unwrap();
        let mut words = Vec::new();

        for chunk in input.chunks(2) {
            encoder.process_interleaved(chunk, &mut words).unwrap();
        }
        encoder.finish().unwrap();

        assert_eq!(words.len(), 4);
        assert_eq!(words[0] >> 16, 0x05);
        assert_eq!(words[2] >> 16, 0xfa);

        let mut unpacker = DopUnpacker::new(2).unwrap();
        let mut decoded = Vec::new();
        unpacker.unpack(&words, &mut decoded).unwrap();
        assert_eq!(decoded, input);
    }

    #[test]
    fn dop_rejects_truncated_tail_and_reset_restarts_marker_sequence() {
        let mut encoder = DopEncoder::new(2).unwrap();
        let mut words = Vec::new();
        encoder.process_interleaved(&[0x11, 0x21], &mut words).unwrap();
        assert!(encoder.finish().is_err());

        encoder.reset();
        encoder.process_interleaved(&[0x31, 0x41, 0x32, 0x42], &mut words).unwrap();
        encoder.finish().unwrap();
        assert_eq!(words[0] >> 16, 0x05);
    }

    #[test]
    fn dop_word_alignment_for_pcm32_is_explicit() {
        assert_eq!(dop_word_to_pcm32(0x05_12_34_56), 0x12_34_56_00);
    }
}
