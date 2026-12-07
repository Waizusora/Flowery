//! Bounded streaming reader for DSF and DSDIFF (DFF) containers.
//!
//! dsd-file normalizes both containers to channel-interleaved, MSB-first DSD.
//! DST frames remain explicitly compressed and must pass through a DST decoder
//! before they can reach the DoP packer or PCM decimator.

use std::io::Read;

use dsd_file::{Container, DsdReader, Sound};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DsdContainerKind {
    Dsf,
    Dff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DsdChunk<'a> {
    /// Uncompressed DSD, interleaved one byte per channel, MSB-first.
    Raw(&'a [u8]),
    /// A compressed DST frame and the optional CRC from its immediately following DSTC chunk.
    DstFrame { frame: &'a [u8], crc: Option<[u8; 4]> },
}

enum ReaderBackend<R: Read> {
    Standard(DsdReader<R>),
    Dst(crate::dst_dff_reader::DstDffReader<R>),
}

pub(super) struct DsdFileReader<R: Read> {
    backend: ReaderBackend<R>,
    kind: DsdContainerKind,
    channels: usize,
    sample_rate: u32,
    sample_count: u64,
    is_dst: bool,
}

impl<R: Read> DsdFileReader<R> {
    pub(super) fn new(reader: R) -> Result<Self, String> {
        let inner = DsdReader::new(reader).map_err(|error| error.to_string())?;
        let kind = match inner.container() {
            Container::Dsf(_) => DsdContainerKind::Dsf,
            Container::Dff(_) => DsdContainerKind::Dff,
        };
        let channels = inner.channels();
        let sample_rate = inner.sample_rate();
        let sample_count = inner.sample_count();
        let is_dst = inner.is_dst();

        let backend = if is_dst {
            let header = match inner.container() {
                Container::Dff(header) => *header,
                Container::Dsf(_) => return Err("DST compression is only valid in DFF".to_string()),
            };
            let frame_count = header.dst_frames
                .ok_or_else(|| "DST DFF header is missing its frame count".to_string())?;
            let raw_reader = inner.into_inner();
            ReaderBackend::Dst(crate::dst_dff_reader::DstDffReader::new(
                raw_reader,
                header.data_size,
                frame_count,
                sample_rate,
                channels,
            )?)
        } else {
            ReaderBackend::Standard(inner)
        };

        Ok(Self {
            backend,
            kind,
            channels,
            sample_rate,
            sample_count,
            is_dst,
        })
    }

    pub(super) fn container_kind(&self) -> DsdContainerKind {
        self.kind
    }

    pub(super) fn channels(&self) -> usize {
        self.channels
    }

    /// The 1-bit DSD sampling rate, not the PCM output rate.
    pub(super) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(super) fn sample_count(&self) -> u64 {
        self.sample_count
    }

    pub(super) fn is_dst(&self) -> bool {
        self.is_dst
    }

    /// Returns one borrowed chunk. The borrow is valid until the next call.
    /// DSTC, when present, is returned with the DSTF frame it checks.
    pub(super) fn next_chunk(&mut self) -> Result<Option<DsdChunk<'_>>, String> {
        match &mut self.backend {
            ReaderBackend::Standard(inner) => match inner.next_sound().map_err(|error| error.to_string())? {
                Some(Sound::Dsd(bytes)) => Ok(Some(DsdChunk::Raw(bytes))),
                Some(Sound::Dst(_)) => Err("DST frame escaped the CRC-aware DFF reader".to_string()),
                None => Ok(None),
            },
            ReaderBackend::Dst(inner) => {
                if !inner.next_frame()? {
                    return Ok(None);
                }
                Ok(Some(DsdChunk::DstFrame {
                    frame: inner.frame(),
                    crc: inner.crc(),
                }))
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{DsdChunk, DsdContainerKind, DsdFileReader};

    fn put_dff_chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn build_dff(sound_id: &[u8; 4], sound_data: &[u8], channels: u16) -> Vec<u8> {
        let mut prop = b"SND ".to_vec();
        put_dff_chunk(&mut prop, b"FS  ", &2_822_400u32.to_be_bytes());

        let mut channel_layout = channels.to_be_bytes().to_vec();
        for index in 0..channels {
            channel_layout.extend_from_slice(match index {
                0 => b"SLFT",
                1 => b"SRGT",
                _ => b"C000",
            });
        }
        put_dff_chunk(&mut prop, b"CHNL", &channel_layout);

        let mut compression = sound_id.to_vec();
        let name: &[u8] = if sound_id == b"DSD " {
            b"not compressed"
        } else {
            b"DST Encoded"
        };
        compression.push(name.len() as u8);
        compression.extend_from_slice(name);
        put_dff_chunk(&mut prop, b"CMPR", &compression);

        let mut body = b"DSD ".to_vec();
        put_dff_chunk(&mut body, b"FVER", &0x0105_0000u32.to_be_bytes());
        put_dff_chunk(&mut body, b"PROP", &prop);
        put_dff_chunk(&mut body, sound_id, sound_data);

        let mut file = b"FRM8".to_vec();
        file.extend_from_slice(&(body.len() as u64).to_be_bytes());
        file.extend_from_slice(&body);
        file
    }

    fn build_dst_data(frame: &[u8], crc: Option<[u8; 4]>) -> Vec<u8> {
        let mut data = Vec::new();
        let mut frte = 1u32.to_be_bytes().to_vec();
        frte.extend_from_slice(&75u16.to_be_bytes());
        put_dff_chunk(&mut data, b"FRTE", &frte);
        put_dff_chunk(&mut data, b"DSTF", frame);
        if let Some(crc) = crc { put_dff_chunk(&mut data, b"DSTC", &crc); }
        data
    }

    fn build_dsf(left_lsb_first: &[u8], right_lsb_first: &[u8]) -> Vec<u8> {
        assert_eq!(left_lsb_first.len(), right_lsb_first.len());
        let block_size = 4096usize;
        let data_size = block_size * 2;
        let file_size = 92 + data_size;

        let mut file = b"DSD ".to_vec();
        file.extend_from_slice(&28u64.to_le_bytes());
        file.extend_from_slice(&(file_size as u64).to_le_bytes());
        file.extend_from_slice(&0u64.to_le_bytes());

        file.extend_from_slice(b"fmt ");
        file.extend_from_slice(&52u64.to_le_bytes());
        file.extend_from_slice(&1u32.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        file.extend_from_slice(&2u32.to_le_bytes());
        file.extend_from_slice(&2u32.to_le_bytes());
        file.extend_from_slice(&2_822_400u32.to_le_bytes());
        file.extend_from_slice(&1u32.to_le_bytes());
        file.extend_from_slice(&((left_lsb_first.len() * 8) as u64).to_le_bytes());
        file.extend_from_slice(&(block_size as u32).to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());

        file.extend_from_slice(b"data");
        file.extend_from_slice(&((data_size + 12) as u64).to_le_bytes());
        for channel in [left_lsb_first, right_lsb_first] {
            file.extend_from_slice(channel);
            file.resize(file.len() + block_size - channel.len(), 0x69);
        }
        file
    }

    #[test]
    fn dsf_is_normalized_from_lsb_first_planar_blocks_to_msb_first_interleaved() {
        let file = build_dsf(&[0x96, 0x69], &[0x3c, 0xc3]);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();

        assert_eq!(reader.container_kind(), DsdContainerKind::Dsf);
        assert_eq!(reader.channels(), 2);
        assert_eq!(reader.sample_rate(), 2_822_400);
        assert_eq!(reader.sample_count(), 16);
        assert!(!reader.is_dst());

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::Raw(bytes) => assert_eq!(bytes, &[0x69, 0x3c, 0x96, 0xc3]),
            DsdChunk::DstFrame { .. } => panic!("plain DSF must not produce DST frames"),
        }
        assert!(reader.next_chunk().unwrap().is_none());
    }

    #[test]
    fn dff_preserves_msb_first_interleaved_dsd_bytes() {
        let file = build_dff(b"DSD ", &[0x69, 0x3c, 0x96, 0xc3], 2);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();

        assert_eq!(reader.container_kind(), DsdContainerKind::Dff);
        assert_eq!(reader.channels(), 2);
        assert_eq!(reader.sample_rate(), 2_822_400);
        assert_eq!(reader.sample_count(), 16);
        assert!(!reader.is_dst());

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::Raw(bytes) => assert_eq!(bytes, &[0x69, 0x3c, 0x96, 0xc3]),
            DsdChunk::DstFrame { .. } => panic!("plain DFF must not produce DST frames"),
        }
        assert!(reader.next_chunk().unwrap().is_none());
    }

    #[test]
    fn dst_compressed_dff_is_identified_and_frames_are_not_mislabeled_as_raw_dsd() {
        let dst_data = build_dst_data(&[0x00, 0x11, 0x22, 0x33], Some([0; 4]));
        let file = build_dff(b"DST ", &dst_data, 2);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();

        assert_eq!(reader.container_kind(), DsdContainerKind::Dff);
        assert!(reader.is_dst());
        assert_eq!(reader.sample_rate(), 2_822_400);
        assert_eq!(reader.sample_count(), 37_632);

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::DstFrame { frame, crc } => { assert_eq!(frame, &[0x00, 0x11, 0x22, 0x33]); assert_eq!(crc, Some([0; 4])); },
            DsdChunk::Raw(_) => panic!("DST frame must not be exposed as raw DSD"),
        }
        assert!(reader.next_chunk().unwrap().is_none());
    }

    #[test]
    fn verifies_valid_dstc_against_the_decoded_interleaved_dsd_frame() {
        let raw = vec![0x69; 9_408];
        let crc = crate::dst_crc::calculate(&raw).to_be_bytes();
        let mut encoded = Vec::with_capacity(raw.len() + 1);
        encoded.push(0x00);
        encoded.extend_from_slice(&raw);

        let file = build_dff(b"DST ", &build_dst_data(&encoded, Some(crc)), 2);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();
        let mut decoder = crate::dst_decoder::DstFrameDecoder::new(2_822_400, 2).unwrap();

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::DstFrame { frame, crc: Some(crc) } => {
                let mut decoded = Vec::new();
                decoder.decode_frame(frame, &mut decoded).unwrap();
                assert_eq!(decoded, raw);
                assert_eq!(crate::dst_crc::verify(&decoded, &crc), Ok(()));
            }
            other => panic!("expected DSTF paired with DSTC, got {other:?}"),
        }
        assert!(reader.next_chunk().unwrap().is_none());
    }

    #[test]
    fn rejects_corrupted_dstc_after_decoding_the_matching_frame() {
        let raw = vec![0x69; 9_408];
        let mut crc = crate::dst_crc::calculate(&raw).to_be_bytes();
        crc[2] ^= 0x40;
        let mut encoded = Vec::with_capacity(raw.len() + 1);
        encoded.push(0x00);
        encoded.extend_from_slice(&raw);

        let file = build_dff(b"DST ", &build_dst_data(&encoded, Some(crc)), 2);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();
        let mut decoder = crate::dst_decoder::DstFrameDecoder::new(2_822_400, 2).unwrap();

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::DstFrame { frame, crc: Some(crc) } => {
                let mut decoded = Vec::new();
                decoder.decode_frame(frame, &mut decoded).unwrap();
                assert!(crate::dst_crc::verify(&decoded, &crc).is_err());
            }
            other => panic!("expected DSTF paired with corrupted DSTC, got {other:?}"),
        }
    }

    #[test]
    fn accepts_dff_where_optional_dstc_is_absent_for_every_frame() {
        let raw = vec![0x69; 9_408];
        let mut encoded = Vec::with_capacity(raw.len() + 1);
        encoded.push(0x00);
        encoded.extend_from_slice(&raw);

        let file = build_dff(b"DST ", &build_dst_data(&encoded, None), 2);
        let mut reader = DsdFileReader::new(file.as_slice()).unwrap();

        match reader.next_chunk().unwrap().unwrap() {
            DsdChunk::DstFrame { frame, crc } => {
                assert_eq!(frame, encoded);
                assert_eq!(crc, None);
            }
            other => panic!("expected DSTF without optional DSTC, got {other:?}"),
        }
        assert!(reader.next_chunk().unwrap().is_none());
    }

    #[test]
    fn unknown_container_and_truncated_header_are_rejected() {
        assert!(DsdFileReader::new(b"not a DSD file".as_slice()).is_err());
        assert!(DsdFileReader::new(b"DSD ".as_slice()).is_err());
        assert!(DsdFileReader::new(b"FRM8".as_slice()).is_err());
    }
}
