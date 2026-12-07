//! Bounded DST frame decoder for DSDIFF streams.
//!
//! The decoder emits the same channel-interleaved, MSB-first raw DSD layout as
//! the DSF/DFF reader. Compressed input must never be routed onward directly.

use dsd_dst::Decoder;

/// Stateful decoder configuration for one DST stream.
pub(super) struct DstFrameDecoder {
    inner: Decoder,
    channels: usize,
    sample_rate: u32,
    frame_bytes: usize,
}

impl DstFrameDecoder {
    pub(super) fn new(sample_rate: u32, channels: usize) -> Result<Self, String> {
        let inner = Decoder::new(sample_rate, channels)
            .map_err(|error| format!("Unsupported DST stream configuration: {error}"))?;
        let frame_bytes = inner.frame_bytes();

        Ok(Self { inner, channels, sample_rate, frame_bytes })
    }

    pub(super) fn channels(&self) -> usize { self.channels }
    pub(super) fn sample_rate(&self) -> u32 { self.sample_rate }

    /// Number of interleaved raw DSD bytes produced by each 1/75-second frame.
    pub(super) fn frame_bytes(&self) -> usize { self.frame_bytes }

    /// Decode one DSTF payload into interleaved, MSB-first DSD bytes.
    ///
    /// On failure, output is cleared because the upstream decoder documents
    /// its output buffer as unspecified after an error.
    pub(super) fn decode_frame(
        &mut self,
        frame: &[u8],
        output: &mut Vec<u8>,
    ) -> Result<(), String> {
        output.resize(self.frame_bytes, dsd_dst::DSD_SILENCE);
        if let Err(error) = self.inner.decode(frame, output.as_mut_slice()) {
            output.clear();
            return Err(format!("DST frame decode failed: {error}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::DstFrameDecoder;

    const DSD64_RATE: u32 = 2_822_400;
    const STEREO_FRAME_BYTES: usize = 9_408;

    fn plain_frame(payload: &[u8]) -> Vec<u8> {
        let mut frame = Vec::with_capacity(payload.len() + 1);
        frame.push(0x00); // Plain frame flag and seven reserved zero bits.
        frame.extend_from_slice(payload);
        frame
    }

    #[test]
    fn decodes_plain_stereo_dsd64_into_interleaved_msb_first_bytes() {
        let mut decoder = DstFrameDecoder::new(DSD64_RATE, 2).unwrap();
        assert_eq!(decoder.channels(), 2);
        assert_eq!(decoder.sample_rate(), DSD64_RATE);
        assert_eq!(decoder.frame_bytes(), STEREO_FRAME_BYTES);

        let payload: Vec<u8> = (0usize..STEREO_FRAME_BYTES)
            .map(|index| (index.wrapping_mul(29) & 0xff) as u8)
            .collect();
        let frame = plain_frame(&payload);
        let mut output = Vec::new();

        decoder.decode_frame(&frame, &mut output).unwrap();
        assert_eq!(output, payload);
    }

    #[test]
    fn short_plain_frame_is_padded_with_dsd_silence() {
        let mut decoder = DstFrameDecoder::new(DSD64_RATE, 2).unwrap();
        let mut output = Vec::new();

        decoder.decode_frame(&plain_frame(&[0x96, 0x69]), &mut output).unwrap();

        assert_eq!(&output[..2], &[0x96, 0x69]);
        assert!(output[2..].iter().all(|&byte| byte == dsd_dst::DSD_SILENCE));
        assert_eq!(output.len(), STEREO_FRAME_BYTES);
    }

    #[test]
    fn rejects_invalid_truncated_and_segmented_frames_without_exposing_partial_output() {
        let mut decoder = DstFrameDecoder::new(DSD64_RATE, 2).unwrap();
        let mut output = vec![0xaa; STEREO_FRAME_BYTES];

        assert!(decoder.decode_frame(&[], &mut output).is_err());
        assert!(output.is_empty());

        assert!(decoder.decode_frame(&[0x01, 0x00], &mut output).is_err());
        assert!(output.is_empty());

        // dsd-dst explicitly rejects unsupported multi-segment probability tables.
        assert!(decoder.decode_frame(&[0b1000_0000, 0x00], &mut output).is_err());
        assert!(output.is_empty());
    }

    #[test]
    fn decoder_rejects_unsupported_rate_and_channel_count() {
        assert!(DstFrameDecoder::new(44_100, 2).is_err());
        assert!(DstFrameDecoder::new(DSD64_RATE, 0).is_err());
        assert!(DstFrameDecoder::new(DSD64_RATE, 7).is_err());
    }

    #[test]
    fn each_frame_decodes_independently_and_deterministically() {
        let mut decoder = DstFrameDecoder::new(DSD64_RATE, 2).unwrap();
        let frame = plain_frame(&[0x69; STEREO_FRAME_BYTES]);
        let mut first = Vec::new();
        let mut second = Vec::new();

        decoder.decode_frame(&frame, &mut first).unwrap();
        decoder.decode_frame(&frame, &mut second).unwrap();

        assert_eq!(first, second);
        assert!(first.iter().all(|&byte| byte == 0x69));
    }
}
