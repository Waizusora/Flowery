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
        target_output_rate: u32,
        output_bits: u32,
        dither_seed: u64,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum DsdOutputChunk {
    NativeDsd {
        dsd_rate: u32,
        transport_rate: u32,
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
        Self::from_dsd_reader(reader, mode)
    }

    pub(super) fn from_dsd_reader(
        reader: DsdFileReader<R>,
        mode: DsdOutputMode,
    ) -> Result<Self, String> {
        let sample_rate = reader.sample_rate();
        let channels = reader.channels();
        if matches!(mode, DsdOutputMode::NativeDsd) && !sample_rate.is_multiple_of(64) {
            return Err("Native DSD output requires a DSD rate divisible into 64-bit transport slots".into());
        }
        let dst_decoder = if reader.is_dst() {
            Some(crate::dst_decoder::DstFrameDecoder::new(sample_rate, channels)?)
        } else {
            None
        };

        let (dop_encoder, pcm_converter) = match mode {
            DsdOutputMode::NativeDsd => (None, None),
            DsdOutputMode::Dop => {
                if !sample_rate.is_multiple_of(16) {
                    return Err("DSD sample rate cannot form an integral DoP carrier rate".into());
                }
                (Some(DopEncoder::new(channels)?), None)
            }
            DsdOutputMode::Pcm { max_output_rate, target_output_rate, output_bits, dither_seed } => {
                (None, Some(DsdPcmConverter::new_with_output_rate(
                    sample_rate, channels, max_output_rate, target_output_rate, output_bits, dither_seed,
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
        if !bytes.len().is_multiple_of(self.channels) {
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
                    dsd_rate: self.sample_rate,
                    transport_rate: self.sample_rate / 64,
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
                converter.finish(&mut self.pending_pcm_samples)?;
                self.take_output()
            }
        }
    }

}


/// Byte-producing DSD-to-PCM adapter shared by the USB PCM producer and
/// the AAudio SPSC output producer. It preserves decoder/FIR state between
/// calls and only returns bytes in the exact negotiated PCM subslot layout.
pub(super) struct DsdPcmByteProducer<R: Read> {
    pipeline: DsdPlaybackPipeline<R>,
    format: crate::pcm_format::PcmFormat,
    pending: Vec<u8>,
}

impl<R: Read> DsdPcmByteProducer<R> {
    pub(super) fn new(
        reader: R,
        format: crate::pcm_format::PcmFormat,
        dither_seed: u64,
    ) -> Result<Self, String> {
        let reader = DsdFileReader::new(reader)?;
        Self::from_dsd_reader(reader, format, dither_seed)
    }

    pub(super) fn from_dsd_reader(
        reader: DsdFileReader<R>,
        format: crate::pcm_format::PcmFormat,
        dither_seed: u64,
    ) -> Result<Self, String> {
        let format = format.validate().map_err(str::to_string)?;
        let pipeline = DsdPlaybackPipeline::from_dsd_reader(reader, DsdOutputMode::Pcm {
            max_output_rate: format.sample_rate,
            target_output_rate: format.sample_rate,
            output_bits: u32::from(format.valid_bits),
            dither_seed,
        })?;
        let converter = pipeline.pcm_converter.as_ref()
            .ok_or("DSD PCM converter was not initialized")?;
        let decimator_rate = converter.decimator_rate();
        if decimator_rate == 0 || decimator_rate > format.sample_rate {
            return Err(format!(
                "DSD decimator selected invalid intermediate rate {decimator_rate} Hz for USB target {} Hz",
                format.sample_rate
            ));
        }
        if pipeline.channels() != usize::from(format.channels) {
            return Err("DSD source channel count does not match negotiated output route".into());
        }
        Ok(Self { pipeline, format, pending: Vec::new() })
    }

    /// Returns one packed PCM chunk. The caller writes it to its existing
    /// bounded USB/AAudio producer queue and pauses by simply not requesting
    /// another chunk; the FIR and source-reader state remain intact.
    pub(super) fn next_bytes(&mut self) -> Result<Option<Vec<u8>>, String> {
        loop {
            match self.pipeline.next_chunk()? {
                Some(DsdOutputChunk::Pcm { sample_rate, channels, bits, samples }) => {
                    if sample_rate != self.format.sample_rate
                        || channels != usize::from(self.format.channels)
                        || bits != u32::from(self.format.valid_bits)
                    {
                        return Err("DSD-to-PCM output changed its negotiated format mid-stream".into());
                    }
                    crate::pcm_format::encode_dsd_pcm_codes(
                        &samples,
                        bits as u8,
                        self.format,
                        1,
                        &mut self.pending,
                    ).map_err(str::to_string)?;
                    if !self.pending.is_empty() {
                        return Ok(Some(std::mem::take(&mut self.pending)));
                    }
                }
                Some(_) => return Err("DSD-to-PCM byte producer received a non-PCM output chunk".into()),
                None => return Ok(None),
            }
        }
    }
}

/// Direct-USB byte adapter for DoP and standardized UAC3 Native DSD.
/// Capability/clock negotiation must be completed before constructing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DsdUsbOutputPlan {
    NativeUac3(crate::dsd_usb_transport::NativeDsdUac3Plan),
    NativeUac2(crate::dsd_uac2_profiles::Uac2NativeDsdPlan),
    Dop(crate::dsd_usb_transport::DopUsbPlan),
}

pub(super) struct DsdUsbByteProducer<R: Read> {
    pipeline: DsdPlaybackPipeline<R>,
    native_serializer: Option<crate::dsd_usb_transport::NativeDsdUac3Serializer>,
    native_uac2_serializer: Option<crate::dsd_usb_transport::NativeDsdUac2Serializer>,
    dop_serializer: Option<crate::dsd_usb_transport::DopUsbSerializer>,
    output_rate: u32,
    channels: usize,
    subslot_bytes: usize,
}

impl<R: Read> DsdUsbByteProducer<R> {
    pub(super) fn new(reader: R, plan: DsdUsbOutputPlan) -> Result<Self, String> {
        let reader = DsdFileReader::new(reader)?;
        Self::from_dsd_reader(reader, plan)
    }

    pub(super) fn from_dsd_reader(
        reader: DsdFileReader<R>,
        plan: DsdUsbOutputPlan,
    ) -> Result<Self, String> {
        let (mode, output_rate, channels, subslot_bytes, native, native_uac2, dop) = match plan {
            DsdUsbOutputPlan::NativeUac3(plan) => (
                DsdOutputMode::NativeDsd,
                plan.transport_rate,
                plan.channels,
                8,
                Some(crate::dsd_usb_transport::NativeDsdUac3Serializer::new(plan.channels)?),
                None,
                None,
            ),
            DsdUsbOutputPlan::NativeUac2(plan) => (
                DsdOutputMode::NativeDsd,
                plan.transport_rate,
                usize::from(plan.profile.channels),
                usize::from(plan.profile.subslot_bytes),
                None,
                Some(crate::dsd_usb_transport::NativeDsdUac2Serializer::new(plan.profile)?),
                None,
            ),
            DsdUsbOutputPlan::Dop(plan) => (
                DsdOutputMode::Dop,
                plan.carrier_rate,
                plan.channels,
                plan.subslot_bytes,
                None,
                None,
                Some(crate::dsd_usb_transport::DopUsbSerializer::new(
                    plan.channels, plan.subslot_bytes,
                )?),
            ),
        };
        let pipeline = DsdPlaybackPipeline::from_dsd_reader(reader, mode)?;
        if pipeline.channels() != channels {
            return Err("DSD source channel count does not match the negotiated USB DSD alternate".into());
        }
        let expected_dsd_rate = match plan {
            DsdUsbOutputPlan::NativeUac3(plan) => plan.dsd_rate,
            DsdUsbOutputPlan::NativeUac2(plan) => plan.dsd_rate,
            DsdUsbOutputPlan::Dop(plan) => plan.dsd_rate,
        };
        if pipeline.sample_rate() != expected_dsd_rate {
            return Err("DSD source rate does not match the negotiated USB transport plan".into());
        }
        Ok(Self {
            pipeline,
            native_serializer: native,
            native_uac2_serializer: native_uac2,
            dop_serializer: dop,
            output_rate,
            channels,
            subslot_bytes,
        })
    }

    pub(super) fn output_rate(&self) -> u32 { self.output_rate }
    pub(super) fn channels(&self) -> usize { self.channels }
    pub(super) fn subslot_bytes(&self) -> usize { self.subslot_bytes }

    pub(super) fn next_bytes(&mut self) -> Result<Option<Vec<u8>>, String> {
        loop {
            let mut output = Vec::new();
            match self.pipeline.next_chunk()? {
                Some(DsdOutputChunk::NativeDsd { bytes, .. }) => {
                    if let Some(serializer) = self.native_serializer.as_mut() {
                        serializer.serialize(&bytes, &mut output)?;
                    } else if let Some(serializer) = self.native_uac2_serializer.as_mut() {
                        serializer.serialize(&bytes, &mut output)?;
                    } else {
                        return Err("Native DSD bytes reached a non-Native USB serializer".into());
                    }
                }
                Some(DsdOutputChunk::Dop { words, .. }) => {
                    let serializer = self.dop_serializer.as_mut()
                        .ok_or("DoP words reached a non-DoP USB serializer")?;
                    serializer.serialize(&words, &mut output)?;
                }
                Some(DsdOutputChunk::Pcm { .. }) => {
                    return Err("Direct USB DSD producer received an unexpected PCM chunk".into());
                }
                None => {
                    if let Some(serializer) = self.native_serializer.as_ref() {
                        serializer.finish()?;
                    }
                    if let Some(serializer) = self.native_uac2_serializer.as_ref() {
                        serializer.finish()?;
                    }
                    return Ok(None);
                }
            }
            if !output.is_empty() {
                return Ok(Some(output));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DsdOutputChunk, DsdOutputMode, DsdPlaybackPipeline};

    fn put_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 { out.push(0); }
    }

    fn build_dff(sound_id: &[u8; 4], sound_data: &[u8], channels: u16) -> Vec<u8> {
        build_dff_with_rate(sound_id, sound_data, channels, 2_822_400)
    }

    fn build_dff_with_rate(
        sound_id: &[u8; 4],
        sound_data: &[u8],
        channels: u16,
        sample_rate: u32,
    ) -> Vec<u8> {
        let mut prop = b"SND ".to_vec();
        put_chunk(&mut prop, b"FS  ", &sample_rate.to_be_bytes());
        let mut layout = channels.to_be_bytes().to_vec();
        for index in 0..channels {
            layout.extend_from_slice(if index == 0 { b"SLFT" } else if index == 1 { b"SRGT" } else { b"C000" });
        }
        put_chunk(&mut prop, b"CHNL", &layout);
        let mut compression = sound_id.to_vec();
        let name: &[u8] = if sound_id == b"DSD " { b"not compressed" } else { b"DST Encoded" };
        compression.push(name.len() as u8);
        compression.extend_from_slice(name);
        put_chunk(&mut prop, b"CMPR", &compression);

        let mut body = b"DSD ".to_vec();
        put_chunk(&mut body, b"FVER", &0x0105_0000u32.to_be_bytes());
        put_chunk(&mut body, b"PROP", &prop);
        put_chunk(&mut body, sound_id, sound_data);
        let mut file = b"FRM8".to_vec();
        file.extend_from_slice(&(body.len() as u64).to_be_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn dst_sound_data(frame: &[u8], crc: Option<[u8; 4]>) -> Vec<u8> {
        let mut sound = Vec::new();
        let mut frte = 1u32.to_be_bytes().to_vec();
        frte.extend_from_slice(&75u16.to_be_bytes());
        put_chunk(&mut sound, b"FRTE", &frte);
        put_chunk(&mut sound, b"DSTF", frame);
        if let Some(crc) = crc { put_chunk(&mut sound, b"DSTC", &crc); }
        sound
    }

    #[test]
    fn direct_usb_native_uac2_producer_uses_profile_serializer() {
        let raw: Vec<u8> = (0usize..9_408)
            .map(|index| (index.wrapping_mul(17).wrapping_add(3) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let profile = crate::dsd_uac2_profiles::Uac2NativeDsdProfile {
            vendor_id: 0x1234, product_id: 0x5678,
            interface_number: 2, alternate_setting: 3,
            channels: 2, subslot_bytes: 4, bit_resolution: 32,
            packing: crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Le,
            bit_order: crate::dsd_uac2_profiles::Uac2DsdBitOrder::MostSignificantBitFirst,
            clock_divisor: 32,
        };
        let plan = crate::dsd_uac2_profiles::Uac2NativeDsdPlan {
            profile, dsd_rate: 2_822_400, transport_rate: 88_200, endpoint_address: 0x01,
        };
        let mut producer = super::DsdUsbByteProducer::new(
            file.as_slice(), super::DsdUsbOutputPlan::NativeUac2(plan),
        ).unwrap();
        assert_eq!(producer.output_rate(), 88_200);
        assert_eq!(producer.channels(), 2);
        assert_eq!(producer.subslot_bytes(), 4);
        let mut bytes = Vec::new();
        while let Some(chunk) = producer.next_bytes().unwrap() {
            assert!(!chunk.is_empty());
            bytes.extend_from_slice(&chunk);
        }
        assert_eq!(bytes.len(), raw.len());
    }

    #[test]
    fn direct_usb_native_uac3_producer_serializes_decoded_dsd_into_64_bit_slots() {
        let raw: Vec<u8> = (0usize..9_408)
            .map(|index| (index.wrapping_mul(31).wrapping_add(7) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let plan = crate::dsd_usb_transport::NativeDsdUac3Plan {
            interface_number: 2,
            alternate_setting: 3,
            endpoint_address: 0x01,
            channels: 2,
            dsd_rate: 2_822_400,
            transport_rate: 44_100,
        };
        let mut producer = super::DsdUsbByteProducer::new(
            file.as_slice(), super::DsdUsbOutputPlan::NativeUac3(plan),
        ).unwrap();
        assert_eq!(producer.output_rate(), 44_100);
        assert_eq!(producer.subslot_bytes(), 8);
        let mut bytes = Vec::new();
        while let Some(chunk) = producer.next_bytes().unwrap() {
            assert!(!chunk.is_empty());
            bytes.extend_from_slice(&chunk);
        }
        assert_eq!(bytes.len(), raw.len());
        assert_eq!(&bytes[..8], &[raw[14], raw[12], raw[10], raw[8], raw[6], raw[4], raw[2], raw[0]]);
    }

    #[test]
    fn direct_usb_dop_producer_serializes_marked_pcm_subslots() {
        let raw: Vec<u8> = (0usize..9_408)
            .map(|index| (index.wrapping_mul(17).wrapping_add(3) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let plan = crate::dsd_usb_transport::DopUsbPlan {
            interface_number: 2,
            alternate_setting: 3,
            endpoint_address: 0x01,
            channels: 2,
            dsd_rate: 2_822_400,
            carrier_rate: 176_400,
            subslot_bytes: 3,
        };
        let mut producer = super::DsdUsbByteProducer::new(
            file.as_slice(), super::DsdUsbOutputPlan::Dop(plan),
        ).unwrap();
        let mut bytes = Vec::new();
        while let Some(chunk) = producer.next_bytes().unwrap() {
            assert!(!chunk.is_empty());
            bytes.extend_from_slice(&chunk);
        }
        assert_eq!(producer.output_rate(), 176_400);
        assert_eq!(bytes.len(), 9_408 / 2 * 3);
        assert_eq!(bytes[2], 0x05);
        assert_eq!(bytes[8], 0xfa);
    }

    #[test]
    fn direct_usb_dop_producer_rejects_corrupt_dstc_before_returning_frame_bytes() {
        let raw = vec![0x69; 9_408];
        let mut crc = crate::dst_crc::calculate(&raw).to_be_bytes();
        crc[3] ^= 0x01;
        let mut frame = vec![0x00];
        frame.extend_from_slice(&raw);
        let file = build_dff(b"DST ", &dst_sound_data(&frame, Some(crc)), 2);
        let plan = crate::dsd_usb_transport::DopUsbPlan {
            interface_number: 2,
            alternate_setting: 3,
            endpoint_address: 0x01,
            channels: 2,
            dsd_rate: 2_822_400,
            carrier_rate: 176_400,
            subslot_bytes: 3,
        };
        let mut producer = super::DsdUsbByteProducer::new(
            file.as_slice(), super::DsdUsbOutputPlan::Dop(plan),
        ).unwrap();
        assert!(producer.next_bytes().unwrap_err().contains("DSTC integrity verification failed"));
    }

    #[test]
    fn routes_raw_dff_to_native_dsd_without_reordering_bytes() {
        let raw = vec![0x96, 0x3c, 0x69, 0xc3, 0x55, 0xaa, 0x12, 0x34];
        let file = build_dff(b"DSD ", &raw, 2);
        let mut pipeline = DsdPlaybackPipeline::new(file.as_slice(), DsdOutputMode::NativeDsd).unwrap();
        assert_eq!(pipeline.sample_rate(), 2_822_400);
        assert_eq!(pipeline.channels(), 2);
        assert!(!pipeline.is_dst());
        assert_eq!(pipeline.next_chunk().unwrap(), Some(DsdOutputChunk::NativeDsd {
            dsd_rate: 2_822_400, transport_rate: 44_100, channels: 2, bytes: raw,
        }));
        assert_eq!(pipeline.next_chunk().unwrap(), None);
    }

    #[test]
    fn routes_raw_dff_to_dop_with_the_correct_carrier_rate_and_markers() {
        let raw = [0x11, 0x21, 0x12, 0x22, 0x13, 0x23, 0x14, 0x24];
        let file = build_dff(b"DSD ", &raw, 2);
        let mut pipeline = DsdPlaybackPipeline::new(file.as_slice(), DsdOutputMode::Dop).unwrap();
        match pipeline.next_chunk().unwrap().unwrap() {
            DsdOutputChunk::Dop { carrier_rate, channels, words } => {
                assert_eq!(carrier_rate, 176_400);
                assert_eq!(channels, 2);
                assert_eq!(words.len(), 4);
                assert_eq!(words[0] >> 16, 0x05);
                assert_eq!(words[2] >> 16, 0xfa);
            }
            other => panic!("expected DoP output, got {other:?}"),
        }
        assert_eq!(pipeline.next_chunk().unwrap(), None);
    }

    #[test]
    fn routes_raw_dff_through_dsd_to_pcm_and_flushes_the_fir_tail() {
        let raw: Vec<u8> = (0usize..2 * 8192)
            .map(|index| (index.wrapping_mul(37).wrapping_add(13) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let mut pipeline = DsdPlaybackPipeline::new(file.as_slice(), DsdOutputMode::Pcm {
            max_output_rate: 96_000, target_output_rate: 88_200, output_bits: 24, dither_seed: 0x1234,
        }).unwrap();
        let mut sample_count = 0usize;
        let mut observed_rate = None;
        while let Some(chunk) = pipeline.next_chunk().unwrap() {
            match chunk {
                DsdOutputChunk::Pcm { sample_rate, channels, bits, samples } => {
                    observed_rate = Some(sample_rate);
                    assert_eq!(channels, 2);
                    assert_eq!(bits, 24);
                    assert!(samples.len() % 2 == 0);
                    sample_count += samples.len();
                }
                other => panic!("expected PCM output, got {other:?}"),
            }
        }
        assert_eq!(observed_rate, Some(88_200));
        assert_eq!(sample_count, 4_096);
    }

    #[test]
    fn dsd_pcm_byte_producer_packs_exact_usb_subslots_and_flushes_eof() {
        let raw: Vec<u8> = (0usize..2 * 32_768)
            .map(|index| (index.wrapping_mul(37).wrapping_add(13) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let format = crate::pcm_format::PcmFormat {
            sample_rate: 88_200,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };
        let mut producer = super::DsdPcmByteProducer::new(file.as_slice(), format, 0x55aa).unwrap();
        let mut total_bytes = 0usize;
        while let Some(bytes) = producer.next_bytes().unwrap() {
            assert!(!bytes.is_empty());
            assert!(bytes.len() % 6 == 0);
            total_bytes += bytes.len();
        }
        assert!(total_bytes > 0);
        assert_eq!(total_bytes % 6, 0);
        assert_eq!(producer.next_bytes().unwrap(), None);
    }

    #[test]
    fn dsd_pcm_byte_producer_resamples_44100_intermediate_to_48000_usb_rate() {
        let raw: Vec<u8> = (0usize..2 * 32_768)
            .map(|index| (index.wrapping_mul(23).wrapping_add(11) & 0xff) as u8)
            .collect();
        let file = build_dff(b"DSD ", &raw, 2);
        let format = crate::pcm_format::PcmFormat {
            sample_rate: 48_000,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };
        let mut producer = super::DsdPcmByteProducer::new(file.as_slice(), format, 0x7788).unwrap();
        let mut total_bytes = 0usize;
        while let Some(bytes) = producer.next_bytes().unwrap() {
            assert!(!bytes.is_empty());
            assert_eq!(bytes.len() % 6, 0);
            total_bytes += bytes.len();
        }
        assert!(total_bytes > 0);
        assert_eq!(total_bytes % 6, 0);
        assert_eq!(producer.next_bytes().unwrap(), None);
    }

    #[test]
    fn dsd64_128_and_256_byte_producers_resample_to_48khz_and_flush_eof() {
        let raw: Vec<u8> = (0usize..2 * 32_768)
            .map(|index| (index.wrapping_mul(23).wrapping_add(11) & 0xff) as u8)
            .collect();
        let format = crate::pcm_format::PcmFormat {
            sample_rate: 48_000,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };

        for dsd_rate in [2_822_400_u32, 5_644_800, 11_289_600] {
            let file = build_dff_with_rate(b"DSD ", &raw, 2, dsd_rate);
            let mut producer = super::DsdPcmByteProducer::new(
                file.as_slice(), format, 0x7788,
            ).unwrap();

            let converter = producer.pipeline.pcm_converter.as_ref()
                .expect("DSD PCM converter must be initialized");
            assert_eq!(converter.decimator_rate(), 44_100, "DSD rate {dsd_rate}");
            assert_eq!(converter.output_rate(), 48_000, "DSD rate {dsd_rate}");

            let mut total_bytes = 0usize;
            while let Some(bytes) = producer.next_bytes().unwrap() {
                assert!(!bytes.is_empty(), "DSD rate {dsd_rate}");
                assert_eq!(bytes.len() % 6, 0, "DSD rate {dsd_rate}");
                total_bytes += bytes.len();
            }
            assert_eq!(producer.next_bytes().unwrap(), None);

            let actual_frames = total_bytes / 6;
            let expected_frames = (
                raw.len() as f64 * 8.0 / 2.0 / f64::from(dsd_rate) * 48_000.0
            ).round() as usize;
            assert!(
                actual_frames.abs_diff(expected_frames) <= 64,
                "DSD rate {dsd_rate}: expected about {expected_frames} frames, got {actual_frames}"
            );
        }
    }

    #[test]
    fn decodes_dst_verifies_crc_then_emits_native_dsd() {
        let raw = vec![0x69; 9_408];
        let crc = crate::dst_crc::calculate(&raw).to_be_bytes();
        let mut frame = vec![0x00];
        frame.extend_from_slice(&raw);
        let file = build_dff(b"DST ", &dst_sound_data(&frame, Some(crc)), 2);
        let mut pipeline = DsdPlaybackPipeline::new(file.as_slice(), DsdOutputMode::NativeDsd).unwrap();
        assert!(pipeline.is_dst());
        assert_eq!(pipeline.next_chunk().unwrap(), Some(DsdOutputChunk::NativeDsd {
            dsd_rate: 2_822_400, transport_rate: 44_100, channels: 2, bytes: raw,
        }));
        assert_eq!(pipeline.next_chunk().unwrap(), None);
    }

    #[test]
    fn corrupted_dstc_stops_the_pipeline_before_any_output_is_returned() {
        let raw = vec![0x69; 9_408];
        let mut crc = crate::dst_crc::calculate(&raw).to_be_bytes();
        crc[0] ^= 0x80;
        let mut frame = vec![0x00];
        frame.extend_from_slice(&raw);
        let file = build_dff(b"DST ", &dst_sound_data(&frame, Some(crc)), 2);
        let mut pipeline = DsdPlaybackPipeline::new(file.as_slice(), DsdOutputMode::Dop).unwrap();
        let error = pipeline.next_chunk().unwrap_err();
        assert!(error.contains("DSTC integrity verification failed"));
    }
}
