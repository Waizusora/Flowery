//! Strict streaming reader for DSTF/DSTC chunks inside a DSDIFF DST sound chunk.
//!
//! The upstream dsd-file reader intentionally skips DSTC. This reader takes over
//! only after dsd-file has validated the DFF header and FRTE chunk.

use std::io::Read;

#[derive(Clone, Copy)]
struct ChunkHeader {
    id: [u8; 4],
    size: u64,
}

pub(super) struct DstDffReader<R: Read> {
    reader: R,
    remaining: u64,
    frames_remaining: u32,
    max_frame: u64,
    crc_mode: Option<bool>,
    lookahead: Option<ChunkHeader>,
    frame: Vec<u8>,
    crc: Option<[u8; 4]>,
}

impl<R: Read> DstDffReader<R> {
    pub(super) fn new(
        reader: R,
        data_size: u64,
        frame_count: u32,
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, String> {
        if channels == 0 || sample_rate == 0 || !sample_rate.is_multiple_of(75 * 8) {
            return Err("Invalid DFF DST stream configuration".to_string());
        }
        let plain_frame = u64::from(sample_rate / 75 / 8)
            .checked_mul(channels as u64)
            .ok_or_else(|| "DST frame size overflow".to_string())?;

        Ok(Self {
            reader,
            remaining: data_size,
            frames_remaining: frame_count,
            max_frame: plain_frame
                .checked_mul(2)
                .and_then(|size| size.checked_add(64))
                .ok_or_else(|| "DST maximum frame size overflow".to_string())?,
            crc_mode: None,
            lookahead: None,
            frame: Vec::new(),
            crc: None,
        })
    }

    pub(super) fn frame(&self) -> &[u8] {
        &self.frame
    }

    pub(super) fn crc(&self) -> Option<[u8; 4]> {
        self.crc
    }

    /// Reads one DSTF and its immediately following optional DSTC.
    /// CRC presence must be consistent throughout a stream once established.
    pub(super) fn next_frame(&mut self) -> Result<bool, String> {
        self.crc = None;

        if self.frames_remaining == 0 {
            if self.remaining != 0 || self.lookahead.is_some() {
                return Err("Unexpected chunks remain after the declared DST frame count".to_string());
            }
            return Ok(false);
        }

        let header = match self.lookahead.take() {
            Some(header) => header,
            None => self.read_chunk_header()?,
        };
        if &header.id != b"DSTF" {
            return Err(format!(
                "Expected DSTF for frame {}, found {:?}",
                self.frames_remaining, header.id
            ));
        }
        if header.size > self.max_frame {
            return Err("DSTF frame exceeds the bounded size for its rate and channel count".to_string());
        }
        let frame_len = usize::try_from(header.size).map_err(|_| "DSTF frame does not fit address space".to_string())?;
        self.frame.resize(frame_len, 0);
        Self::read_chunk_body(&mut self.reader, header.size, &mut self.frame)?;

        // A CRC, when present, must be the very next chunk after its DSTF.
        if self.remaining > 0 {
            let next = self.read_chunk_header()?;
            if &next.id == b"DSTC" {
                if next.size != 4 {
                    return Err(format!("DSTC must contain exactly four bytes, got {}", next.size));
                }
                if self.crc_mode == Some(false) {
                    return Err("DSTC appeared after a prior frame without CRC".to_string());
                }
                let mut crc = [0u8; 4];
                Self::read_chunk_body(&mut self.reader, next.size, &mut crc)?;
                self.crc = Some(crc);
                self.crc_mode = Some(true);
            } else if &next.id == b"DSTF" {
                if self.crc_mode == Some(true) {
                    return Err("DSTC is missing after a frame in a CRC-enabled stream".to_string());
                }
                self.crc_mode = Some(false);
                self.lookahead = Some(next);
            } else {
                return Err(format!(
                    "Unexpected chunk {:?} between DST frames",
                    next.id
                ));
            }
        } else if self.crc_mode == Some(true) {
            return Err("DSTC is missing after the final frame in a CRC-enabled stream".to_string());
        } else {
            self.crc_mode.get_or_insert(false);
        }

        self.frames_remaining -= 1;
        if self.frames_remaining == 0
            && (self.remaining != 0 || self.lookahead.is_some())
        {
            return Err("DST chunk contains data beyond the declared frame count".to_string());
        }

        Ok(true)
    }

    fn read_chunk_header(&mut self) -> Result<ChunkHeader, String> {
        if self.remaining < 12 {
            return Err("Truncated DFF chunk header inside DST sound data".to_string());
        }

        let mut bytes = [0u8; 12];
        self.reader
            .read_exact(&mut bytes)
            .map_err(|error| format!("Unable to read DFF chunk header: {error}"))?;
        self.remaining -= 12;

        let id = [bytes[0], bytes[1], bytes[2], bytes[3]];
        let size = u64::from_be_bytes(bytes[4..12].try_into().expect("fixed-size slice"));
        let padded = size
            .checked_add(size % 2)
            .ok_or_else(|| "DFF chunk size overflow".to_string())?;
        if padded > self.remaining {
            return Err("DFF chunk extends beyond the declared DST sound-data boundary".to_string());
        }
        self.remaining -= padded;

        Ok(ChunkHeader { id, size })
    }

    fn read_chunk_body(
        reader: &mut R,
        size: u64,
        output: &mut [u8],
    ) -> Result<(), String> {
        if usize::try_from(size).ok() != Some(output.len()) {
            return Err("DFF chunk buffer length mismatch".to_string());
        }
        reader
            .read_exact(output)
            .map_err(|error| format!("Truncated DFF chunk body: {error}"))?;
        if size % 2 == 1 {
            let mut pad = [0u8; 1];
            reader
                .read_exact(&mut pad)
                .map_err(|error| format!("Missing DFF chunk padding byte: {error}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::DstDffReader;

    fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn reader(data: &[u8], frames: u32) -> DstDffReader<&[u8]> {
        DstDffReader::new(data, data.len() as u64, frames, 2_822_400, 2).unwrap()
    }

    #[test]
    fn pairs_each_dstc_with_the_immediately_preceding_dstf() {
        let mut data = Vec::new();
        chunk(&mut data, b"DSTF", &[0x00, 0x11]);
        chunk(&mut data, b"DSTC", &[1, 2, 3, 4]);
        chunk(&mut data, b"DSTF", &[0x00, 0x22]);
        chunk(&mut data, b"DSTC", &[5, 6, 7, 8]);

        let mut reader = reader(&data, 2);
        assert!(reader.next_frame().unwrap());
        assert_eq!(reader.frame(), &[0x00, 0x11]);
        assert_eq!(reader.crc(), Some([1, 2, 3, 4]));
        assert!(reader.next_frame().unwrap());
        assert_eq!(reader.frame(), &[0x00, 0x22]);
        assert_eq!(reader.crc(), Some([5, 6, 7, 8]));
        assert!(!reader.next_frame().unwrap());
    }

    #[test]
    fn accepts_a_stream_where_every_frame_omits_optional_crc() {
        let mut data = Vec::new();
        chunk(&mut data, b"DSTF", &[0x00, 0x11]);
        chunk(&mut data, b"DSTF", &[0x00, 0x22]);

        let mut reader = reader(&data, 2);
        assert!(reader.next_frame().unwrap());
        assert_eq!(reader.crc(), None);
        assert!(reader.next_frame().unwrap());
        assert_eq!(reader.crc(), None);
        assert!(!reader.next_frame().unwrap());
    }

    #[test]
    fn rejects_missing_crc_after_crc_mode_has_been_established() {
        let mut data = Vec::new();
        chunk(&mut data, b"DSTF", &[0x00, 0x11]);
        chunk(&mut data, b"DSTC", &[1, 2, 3, 4]);
        chunk(&mut data, b"DSTF", &[0x00, 0x22]);

        let mut reader = reader(&data, 2);
        assert!(reader.next_frame().unwrap());
        assert!(reader.next_frame().is_err());
    }

    #[test]
    fn rejects_crc_that_appears_only_after_a_frame_without_crc() {
        let mut data = Vec::new();
        chunk(&mut data, b"DSTF", &[0x00, 0x11]);
        chunk(&mut data, b"DSTF", &[0x00, 0x22]);
        chunk(&mut data, b"DSTC", &[1, 2, 3, 4]);

        let mut reader = reader(&data, 2);
        assert!(reader.next_frame().unwrap());
        assert!(reader.next_frame().is_err());
    }

    #[test]
    fn rejects_wrong_crc_size_duplicate_crc_and_wrong_chunk_order() {
        let mut wrong_size = Vec::new();
        chunk(&mut wrong_size, b"DSTF", &[0x00]);
        chunk(&mut wrong_size, b"DSTC", &[1, 2, 3]);
        assert!(reader(&wrong_size, 1).next_frame().is_err());

        let mut duplicate = Vec::new();
        chunk(&mut duplicate, b"DSTF", &[0x00]);
        chunk(&mut duplicate, b"DSTC", &[1, 2, 3, 4]);
        chunk(&mut duplicate, b"DSTC", &[5, 6, 7, 8]);
        assert!(reader(&duplicate, 1).next_frame().is_err());

        let mut out_of_order = Vec::new();
        chunk(&mut out_of_order, b"DSTC", &[1, 2, 3, 4]);
        assert!(reader(&out_of_order, 1).next_frame().is_err());
    }

    #[test]
    fn rejects_frame_count_mismatch_truncated_body_and_trailing_chunks() {
        let mut one_frame = Vec::new();
        chunk(&mut one_frame, b"DSTF", &[0x00]);
        assert!(reader(&one_frame, 2).next_frame().is_ok());
        let mut too_many = reader(&one_frame, 2);
        assert!(too_many.next_frame().unwrap());
        assert!(too_many.next_frame().is_err());

        let mut trailing = Vec::new();
        chunk(&mut trailing, b"DSTF", &[0x00]);
        chunk(&mut trailing, b"DSTI", &[0]);
        assert!(reader(&trailing, 1).next_frame().is_err());

        let truncated = b"DSTF\0\0\0\0\0\0\0\0\x03\x00";
        assert!(reader(truncated, 1).next_frame().is_err());
    }
}
