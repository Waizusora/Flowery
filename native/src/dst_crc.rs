//! DSDIFF 1.5 DSTC CRC-32 verification over decoded DSD frames.
//!
//! This implements the Philips DSDIFF recommended-usage Appendix A bit-serial
//! algorithm. Input bytes are the decoded, channel-interleaved DSD frame.

const CRC_POLYNOMIAL_SHIFTED: u32 = 0x4000_0008;
const CRC_BYTES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DstCrcError {
    InvalidCrcLength { actual: usize },
    Mismatch { expected: u32, actual: u32 },
}

/// Calculate the DSDIFF CRC over a complete decoded DSD frame.
pub(super) fn calculate(frame: &[u8]) -> u32 {
    let mut remainder = 0u32;

    for &byte in frame {
        let mut message_byte = byte;
        for _ in 0..8 {
            let input_bit = (message_byte & 0x80) != 0;
            let register_msb = (remainder & 0x8000_0000) != 0;
            if input_bit != register_msb {
                remainder ^= CRC_POLYNOMIAL_SHIFTED;
                remainder = remainder.wrapping_shl(1) | 1;
            } else {
                remainder = remainder.wrapping_shl(1);
            }
            message_byte = message_byte.wrapping_shl(1);
        }
    }

    remainder
}

/// Verify the four-byte big-endian DSTC value for a decoded DSD frame.
pub(super) fn verify(frame: &[u8], crc: &[u8]) -> Result<(), DstCrcError> {
    if crc.len() != CRC_BYTES {
        return Err(DstCrcError::InvalidCrcLength { actual: crc.len() });
    }

    let expected = u32::from_be_bytes([crc[0], crc[1], crc[2], crc[3]]);
    let actual = calculate(frame);
    if expected == actual {
        Ok(())
    } else {
        Err(DstCrcError::Mismatch { expected, actual })
    }
}

#[cfg(test)]
mod tests {
    use super::{calculate, verify, DstCrcError};

    #[test]
    fn crc_is_deterministic_and_sensitive_to_each_frame_byte() {
        let frame: Vec<u8> = (0usize..9_408)
            .map(|i| (i.wrapping_mul(73) ^ (i >> 3)) as u8)
            .collect();
        let crc = calculate(&frame);
        assert_eq!(calculate(&frame), crc);

        let mut changed = frame.clone();
        changed[4_703] ^= 0x01;
        assert_ne!(calculate(&changed), crc);
    }

    #[test]
    fn matches_dsdiff_15_reference_vectors_and_zero_remainder_check() {
        assert_eq!(calculate(&[0x69]), 0x0000_04ae);
        let silence = [0x69; 9_408];
        let crc = calculate(&silence);
        assert_eq!(crc, 0x2b3a_b9f8);

        let mut checked = silence.to_vec();
        checked.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(calculate(&checked), 0);
    }

    #[test]
    fn verifies_big_endian_crc_for_interleaved_dsd_frame() {
        let frame: Vec<u8> = (0usize..9_408)
            .map(|i| (i.wrapping_mul(19) + 0x35) as u8)
            .collect();
        let crc = calculate(&frame).to_be_bytes();
        assert_eq!(verify(&frame, &crc), Ok(()));
    }

    #[test]
    fn rejects_corrupted_audio_and_crc_bytes() {
        let frame = vec![0x69; 9_408];
        let crc = calculate(&frame).to_be_bytes();

        let mut changed_frame = frame.clone();
        changed_frame[0] ^= 0x80;
        assert!(matches!(
            verify(&changed_frame, &crc),
            Err(DstCrcError::Mismatch { .. })
        ));

        let mut changed_crc = crc;
        changed_crc[3] ^= 0x01;
        assert!(matches!(
            verify(&frame, &changed_crc),
            Err(DstCrcError::Mismatch { .. })
        ));
    }

    #[test]
    fn rejects_missing_or_malformed_crc_payload() {
        let frame = [0x69; 16];
        assert_eq!(
            verify(&frame, &[]),
            Err(DstCrcError::InvalidCrcLength { actual: 0 })
        );
        assert_eq!(
            verify(&frame, &[0, 1, 2]),
            Err(DstCrcError::InvalidCrcLength { actual: 3 })
        );
        assert_eq!(
            verify(&frame, &[0, 1, 2, 3, 4]),
            Err(DstCrcError::InvalidCrcLength { actual: 5 })
        );
    }

    #[test]
    fn handles_empty_input_deterministically() {
        assert_eq!(calculate(&[]), 0);
        assert_eq!(verify(&[], &[0, 0, 0, 0]), Ok(()));
    }
}
