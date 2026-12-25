//! DSD transport capability checks and wire serializers for USB Audio.
//!
//! DoP is carried inside a PCM alternate and is not advertised as a distinct
//! USB Audio descriptor format. The caller supplies authorization only after
//! the user selects DoP explicitly or Auto reaches its validated DoP fallback
//! stage; the descriptor and clock tuple must still pass strict validation.
//! UAC2 RAW_DATA alone is only a candidate marker; legacy packing remains
//! device-specific. UAC3 RAW_DATA with 8-byte/64-bit subslots is the standard
//! Native DSD transport tuple.

use crate::usb_audio::UsbAudioFormat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NativeDsdUac3Plan {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub channels: usize,
    pub dsd_rate: u32,
    pub transport_rate: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DopUsbPlan {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub channels: usize,
    pub dsd_rate: u32,
    pub carrier_rate: u32,
    pub subslot_bytes: usize,
}

fn negotiated_endpoint(format: &UsbAudioFormat) -> Result<(u8, usize), String> {
    let endpoint = format.endpoint_address
        .ok_or_else(|| "USB alternate has no validated playback data endpoint".to_string())?;
    let channels = usize::from(format.channels
        .ok_or_else(|| "USB alternate has no validated channel count".to_string())?);
    if channels == 0 || channels > 8 {
        return Err("USB DSD channel count is outside the supported 1..=8 range".into());
    }
    if format.max_packet_size.unwrap_or(0) == 0 || format.interval.unwrap_or(0) == 0 {
        return Err("USB alternate has no validated packet size or service interval".into());
    }
    Ok((endpoint, channels))
}

/// Validate the standard UAC3 Native DSD tuple after Clock Source GET_RANGE
/// and SET_CUR/GET_CUR have confirmed the negotiated clock rate.
#[cfg(test)]
pub(super) fn resolve_uac3_native_dsd(
    format: &UsbAudioFormat,
    dsd_rate: u32,
    negotiated_clock_rate: u32,
) -> Result<NativeDsdUac3Plan, String> {
    if format.protocol != 0x30 || !format.dsd_format || format.raw_data {
        return Err("Native DSD requires the distinct UAC3 Type I DSD format bit, not generic RAW_DATA".into());
    }
    if format.synchronization_type == Some(1) && format.feedback_endpoint_address.is_none() {
        return Err("Native DSD alternate requires unsupported implicit feedback".into());
    }
    if format.format_type != Some(1)
        || format.subslot_bytes != Some(8)
        || format.bit_resolution != Some(64)
    {
        return Err("UAC3 Native DSD requires Type I DSD with 8-byte/64-bit subslots".into());
    }
    if dsd_rate == 0 || !dsd_rate.is_multiple_of(64) {
        return Err("DSD bit rate cannot be represented as 64-bit UAC3 transport slots".into());
    }
    let transport_rate = dsd_rate / 64;
    if negotiated_clock_rate != transport_rate {
        return Err(format!(
            "Negotiated UAC3 clock {negotiated_clock_rate} Hz does not match Native DSD transport rate {transport_rate} Hz"
        ));
    }
    let (endpoint_address, channels) = negotiated_endpoint(format)?;
    Ok(NativeDsdUac3Plan {
        interface_number: format.interface_number,
        alternate_setting: format.alternate_setting,
        endpoint_address,
        channels,
        dsd_rate,
        transport_rate,
    })
}

/// Resolve DoP only after the caller's transport policy selects it and the
/// PCM alternate has the exact descriptor-backed negotiated carrier tuple.
pub(super) fn resolve_dop_usb(
    format: &UsbAudioFormat,
    dsd_rate: u32,
    negotiated_clock_rate: u32,
    dop_authorized: bool,
) -> Result<DopUsbPlan, String> {
    if !dop_authorized {
        return Err("DoP was not selected by the caller transport policy".into());
    }
    if format.synchronization_type == Some(1) && format.feedback_endpoint_address.is_none() {
        return Err("DoP alternate requires unsupported implicit feedback".into());
    }
    if !matches!(format.protocol, 0x00 | 0x20 | 0x30)
        || format.format_type != Some(1)
        || format.raw_data
        || format.dsd_format
    {
        return Err("DoP requires a PCM Type I playback alternate, not DSD or RAW_DATA".into());
    }
    let pcm_advertised = format.data_format == Some(crate::usb_audio::UsbAudioDataFormat::Pcm)
        || format.supported_data_formats.contains(&crate::usb_audio::UsbAudioDataFormat::Pcm);
    if !pcm_advertised {
        return Err("Selected alternate does not advertise Type I PCM".into());
    }
    if format.bit_resolution != Some(24)
        || !matches!(format.subslot_bytes, Some(3 | 4))
    {
        return Err("DoP requires 24 valid bits in a 3-byte or 4-byte PCM subslot".into());
    }
    if dsd_rate == 0 || !dsd_rate.is_multiple_of(16) {
        return Err("DSD bit rate cannot form an integral DoP carrier rate".into());
    }
    let carrier_rate = dsd_rate / 16;
    if negotiated_clock_rate != carrier_rate {
        return Err(format!(
            "Negotiated PCM clock {negotiated_clock_rate} Hz does not match DoP carrier rate {carrier_rate} Hz"
        ));
    }
    let (endpoint_address, channels) = negotiated_endpoint(format)?;
    Ok(DopUsbPlan {
        interface_number: format.interface_number,
        alternate_setting: format.alternate_setting,
        endpoint_address,
        channels,
        dsd_rate,
        carrier_rate,
        subslot_bytes: usize::from(format.subslot_bytes.unwrap()),
    })
}

/// Stateful DoP 1.1 serializer. It validates marker alternation across calls
/// and writes exactly the negotiated 24-bit or 32-bit PCM subslot layout.
pub(super) struct DopUsbSerializer {
    channels: usize,
    subslot_bytes: usize,
    next_marker: u8,
}

impl DopUsbSerializer {
    pub(super) fn new(channels: usize, subslot_bytes: usize) -> Result<Self, String> {
        if channels == 0 || channels > 8 || !matches!(subslot_bytes, 3 | 4) {
            return Err("Invalid DoP USB channel count or PCM subslot size".into());
        }
        Ok(Self { channels, subslot_bytes, next_marker: 0x05 })
    }

    pub(super) fn serialize(&mut self, words: &[u32], output: &mut Vec<u8>) -> Result<(), String> {
        if !words.len().is_multiple_of(self.channels) {
            return Err("DoP word count is not aligned to complete channel frames".into());
        }
        output.clear();
        output.reserve(words.len().saturating_mul(self.subslot_bytes));
        for channel_frame in words.chunks_exact(self.channels) {
            for &word in channel_frame {
                let marker = (word >> 16) as u8;
                if marker != self.next_marker || word & 0xff00_0000 != 0 {
                    output.clear();
                    return Err("DoP marker sequence or 24-bit payload word is invalid".into());
                }
            }
            for &word in channel_frame {
                let payload = word & 0x00ff_ffff;
                if self.subslot_bytes == 3 {
                    output.extend_from_slice(&payload.to_le_bytes()[..3]);
                } else {
                    // USB PCM 24-in-32 uses left-aligned valid bits.
                    output.extend_from_slice(&(payload << 8).to_le_bytes());
                }
            }
            self.next_marker = if self.next_marker == 0x05 { 0xfa } else { 0x05 };
        }
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        self.next_marker = 0x05;
    }
}

/// Stateful UAC3 Native DSD slot packer. Reader bytes are channel-interleaved
/// and MSB-first in time. UAC3 DSD words are 64-bit little-endian slots with
/// the newest bit at D0, so each channel's chronological 8-byte group is
/// reversed at the byte boundary without reversing bits inside each byte.
pub(super) struct NativeDsdUac3Serializer {
    channels: usize,
    pending: Vec<u8>,
}

impl NativeDsdUac3Serializer {
    pub(super) fn new(channels: usize) -> Result<Self, String> {
        if channels == 0 || channels > 8 {
            return Err("Invalid UAC3 Native DSD channel count".into());
        }
        Ok(Self { channels, pending: Vec::new() })
    }

    pub(super) fn serialize(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), String> {
        if !input.len().is_multiple_of(self.channels) {
            return Err("Native DSD input is not aligned to complete channel byte frames".into());
        }
        self.pending.extend_from_slice(input);
        let bytes_per_slot_group = self.channels.checked_mul(8)
            .ok_or_else(|| "Native DSD slot size overflow".to_string())?;
        let complete_len = self.pending.len() / bytes_per_slot_group * bytes_per_slot_group;
        output.clear();
        output.reserve(complete_len);
        for group in self.pending[..complete_len].chunks_exact(bytes_per_slot_group) {
            for channel in 0..self.channels {
                for byte_index in (0..8).rev() {
                    output.push(group[byte_index * self.channels + channel]);
                }
            }
        }
        self.pending.drain(..complete_len);
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<(), String> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err("Native DSD stream ended with an incomplete 64-bit channel slot".into())
        }
    }

    pub(super) fn reset(&mut self) {
        self.pending.clear();
    }
}


/// Stateful profile-driven UAC2 RAW_DATA serializer. Input is normalized
/// channel-interleaved MSB-first DSD bytes. The validated profile determines
/// per-channel word byte order and per-byte bit order; no device defaults are
/// inferred here.
pub(super) struct NativeDsdUac2Serializer {
    channels: usize,
    subslot_bytes: usize,
    packing: crate::dsd_uac2_profiles::Uac2DsdPacking,
    bit_order: crate::dsd_uac2_profiles::Uac2DsdBitOrder,
    pending: Vec<u8>,
}

impl NativeDsdUac2Serializer {
    pub(super) fn new(profile: crate::dsd_uac2_profiles::Uac2NativeDsdProfile) -> Result<Self, String> {
        let channels = usize::from(profile.channels);
        let subslot_bytes = usize::from(profile.subslot_bytes);
        let word_bytes = match profile.packing {
            crate::dsd_uac2_profiles::Uac2DsdPacking::ByteInterleaved => 1,
            crate::dsd_uac2_profiles::Uac2DsdPacking::Word16Le => 2,
            crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Le
            | crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Be => 4,
        };
        if channels == 0 || channels > 8 || subslot_bytes == 0
            || subslot_bytes % word_bytes != 0
        {
            return Err("Invalid UAC2 Native DSD profile serializer geometry".into());
        }
        Ok(Self {
            channels, subslot_bytes, packing: profile.packing,
            bit_order: profile.bit_order, pending: Vec::new(),
        })
    }

    pub(super) fn serialize(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<(), String> {
        if !input.len().is_multiple_of(self.channels) {
            return Err("UAC2 Native DSD input is not aligned to complete channel byte frames".into());
        }
        self.pending.extend_from_slice(input);
        let group_bytes = self.channels.checked_mul(self.subslot_bytes)
            .ok_or_else(|| "UAC2 Native DSD slot group size overflow".to_string())?;
        let complete_len = self.pending.len() / group_bytes * group_bytes;
        output.clear();
        output.reserve(complete_len);
        for group in self.pending[..complete_len].chunks_exact(group_bytes) {
            if self.packing == crate::dsd_uac2_profiles::Uac2DsdPacking::ByteInterleaved {
                for &byte in group {
                    output.push(if self.bit_order == crate::dsd_uac2_profiles::Uac2DsdBitOrder::LeastSignificantBitFirst {
                        byte.reverse_bits()
                    } else { byte });
                }
                continue;
            }
            for channel in 0..self.channels {
                let mut channel_bytes = (0..self.subslot_bytes)
                    .map(|byte| group[byte * self.channels + channel])
                    .collect::<Vec<_>>();
                match self.packing {
                    crate::dsd_uac2_profiles::Uac2DsdPacking::ByteInterleaved => unreachable!(),
                    crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Be => {}
                    crate::dsd_uac2_profiles::Uac2DsdPacking::Word16Le => {
                        for word in channel_bytes.as_chunks_mut::<2>().0 { word.reverse(); }
                    }
                    crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Le => {
                        for word in channel_bytes.as_chunks_mut::<4>().0 { word.reverse(); }
                    }
                }
                if self.bit_order == crate::dsd_uac2_profiles::Uac2DsdBitOrder::LeastSignificantBitFirst {
                    for byte in &mut channel_bytes { *byte = byte.reverse_bits(); }
                }
                output.extend_from_slice(&channel_bytes);
            }
        }
        self.pending.drain(..complete_len);
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<(), String> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err("UAC2 Native DSD stream ended with an incomplete profile subslot".into())
        }
    }

    pub(super) fn reset(&mut self) { self.pending.clear(); }
}

#[cfg(test)]
mod tests {
    use super::{
        resolve_dop_usb, resolve_uac3_native_dsd, DopUsbSerializer,
        NativeDsdUac3Serializer, NativeDsdUac2Serializer,
    };
    use crate::usb_audio::{UsbAudioDataFormat, UsbAudioFormat};
    use crate::dsd_uac2_profiles::{Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdProfile};

    fn format(protocol: u8, channels: u8, subslot: u8, bits: u8, raw_data: bool) -> UsbAudioFormat {
        UsbAudioFormat {
            interface_number: 2,
            alternate_setting: 3,
            protocol,
            channels: Some(channels),
            subslot_bytes: Some(subslot),
            bit_resolution: Some(bits),
            format_type: Some(1),
            data_format: if raw_data || (protocol == 0x30 && subslot == 8 && bits == 64) { None } else { Some(UsbAudioDataFormat::Pcm) },
            supported_data_formats: if raw_data || (protocol == 0x30 && subslot == 8 && bits == 64) { Vec::new() } else { vec![UsbAudioDataFormat::Pcm] },
            raw_data,
            dsd_format: protocol == 0x30 && subslot == 8 && bits == 64 && !raw_data,
            sample_rates: Vec::new(),
            continuous_rate_range: None,
            uac1_sampling_frequency_control: None,
            endpoint_address: Some(0x01),
            max_packet_size: Some(512),
            interval: Some(1),
            synchronization_type: Some(2),
            feedback_endpoint_address: None,
            feedback_max_packet_size: None,
            feedback_interval: None,
            ss_max_burst: None,
            ss_mult: None,
        }
    }


    fn uac2_profile(packing: Uac2DsdPacking, bit_order: Uac2DsdBitOrder) -> Uac2NativeDsdProfile {
        Uac2NativeDsdProfile {
            vendor_id: 0x1234, product_id: 0x5678,
            interface_number: 2, alternate_setting: 3,
            channels: 2, subslot_bytes: 4, bit_resolution: 32,
            packing, bit_order, clock_divisor: 32,
        }
    }

    #[test]
    fn uac2_serializer_applies_profile_word_and_bit_order() {
        let input = [0x01, 0x11, 0x02, 0x12, 0x03, 0x13, 0x04, 0x14];
        let mut output = Vec::new();

        let mut byte = NativeDsdUac2Serializer::new(uac2_profile(
            Uac2DsdPacking::ByteInterleaved, Uac2DsdBitOrder::MostSignificantBitFirst,
        )).unwrap();
        byte.serialize(&input, &mut output).unwrap();
        assert_eq!(output, [1, 0x11, 2, 0x12, 3, 0x13, 4, 0x14]);

        let mut word16 = NativeDsdUac2Serializer::new(uac2_profile(
            Uac2DsdPacking::Word16Le, Uac2DsdBitOrder::MostSignificantBitFirst,
        )).unwrap();
        word16.serialize(&input, &mut output).unwrap();
        assert_eq!(output, [2, 1, 4, 3, 0x12, 0x11, 0x14, 0x13]);

        let mut word32 = NativeDsdUac2Serializer::new(uac2_profile(
            Uac2DsdPacking::Word32Le, Uac2DsdBitOrder::LeastSignificantBitFirst,
        )).unwrap();
        word32.serialize(&input, &mut output).unwrap();
        assert_eq!(output, [0x20, 0xc0, 0x40, 0x80, 0x28, 0xc8, 0x48, 0x88]);

        let mut big_endian = NativeDsdUac2Serializer::new(uac2_profile(
            Uac2DsdPacking::Word32Be, Uac2DsdBitOrder::MostSignificantBitFirst,
        )).unwrap();
        big_endian.serialize(&input, &mut output).unwrap();
        assert_eq!(output, [1, 2, 3, 4, 0x11, 0x12, 0x13, 0x14]);
    }

    #[test]
    fn uac2_serializer_buffers_partial_subslots_and_rejects_truncated_eof() {
        let mut serializer = NativeDsdUac2Serializer::new(uac2_profile(
            Uac2DsdPacking::Word32Le, Uac2DsdBitOrder::MostSignificantBitFirst,
        )).unwrap();
        let mut output = Vec::new();
        serializer.serialize(&[1, 0x11, 2, 0x12], &mut output).unwrap();
        assert!(output.is_empty());
        assert!(serializer.finish().is_err());
        serializer.serialize(&[3, 0x13, 4, 0x14], &mut output).unwrap();
        assert_eq!(output, [4, 3, 2, 1, 0x14, 0x13, 0x12, 0x11]);
        assert!(serializer.finish().is_ok());
        assert!(serializer.serialize(&[1], &mut output).is_err());
    }

    #[test]
    fn accepts_only_negotiated_standard_uac3_native_dsd_tuple() {
        let descriptor = format(0x30, 2, 8, 64, false);
        let plan = resolve_uac3_native_dsd(&descriptor, 2_822_400, 44_100).unwrap();
        assert_eq!(plan.transport_rate, 44_100);
        assert_eq!(plan.channels, 2);
        assert_eq!(plan.endpoint_address, 0x01);
        assert!(resolve_uac3_native_dsd(&descriptor, 2_822_400, 48_000).is_err());
        assert!(resolve_uac3_native_dsd(&format(0x30, 2, 8, 64, true), 2_822_400, 44_100).is_err());
        assert!(resolve_uac3_native_dsd(&format(0x20, 2, 4, 32, true), 2_822_400, 44_100).is_err());
        let mut implicit_feedback = descriptor.clone();
        implicit_feedback.synchronization_type = Some(1);
        assert!(resolve_uac3_native_dsd(&implicit_feedback, 2_822_400, 44_100).is_err());
    }

    #[test]
    fn requires_selected_dop_policy_and_exact_pcm_carrier() {
        let descriptor = format(0x20, 2, 3, 24, false);
        assert!(resolve_dop_usb(&descriptor, 2_822_400, 176_400, false).is_err());
        let plan = resolve_dop_usb(&descriptor, 2_822_400, 176_400, true).unwrap();
        assert_eq!(plan.carrier_rate, 176_400);
        assert_eq!(plan.subslot_bytes, 3);
        assert!(resolve_dop_usb(&descriptor, 2_822_400, 192_000, true).is_err());
        assert!(resolve_dop_usb(
            &format(0x30, 2, 8, 64, false), 2_822_400, 176_400, true
        ).is_err());
        let dop128 = resolve_dop_usb(&descriptor, 5_644_800, 352_800, true).unwrap();
        assert_eq!(dop128.dsd_rate, 5_644_800);
        assert_eq!(dop128.carrier_rate, 352_800);
        assert_eq!(dop128.channels, 2);
        assert!(resolve_dop_usb(&descriptor, 5_644_800, 352_800, false).is_err());
        assert!(resolve_dop_usb(&descriptor, 5_644_800, 192_000, true).is_err());
        let mut implicit_feedback = descriptor.clone();
        implicit_feedback.synchronization_type = Some(1);
        assert!(resolve_dop_usb(&implicit_feedback, 2_822_400, 176_400, true).is_err());
    }

    #[test]
    fn serializes_dop_marker_and_payload_for_24_bit_and_32_bit_subslots() {
        let words = [0x05_2211, 0x05_4433, 0xfa_6655, 0xfa_8877];
        let mut serializer = DopUsbSerializer::new(2, 3).unwrap();
        let mut output = Vec::new();
        serializer.serialize(&words, &mut output).unwrap();
        assert_eq!(output, [0x11, 0x22, 0x05, 0x33, 0x44, 0x05, 0x55, 0x66, 0xfa, 0x77, 0x88, 0xfa]);

        let mut wide = DopUsbSerializer::new(2, 4).unwrap();
        wide.serialize(&words, &mut output).unwrap();
        assert_eq!(output, [
            0, 0x11, 0x22, 0x05, 0, 0x33, 0x44, 0x05,
            0, 0x55, 0x66, 0xfa, 0, 0x77, 0x88, 0xfa,
        ]);
    }

    #[test]
    fn dop_serializer_rejects_bad_marker_and_partial_channel_frames() {
        let mut serializer = DopUsbSerializer::new(2, 3).unwrap();
        let mut output = Vec::new();
        assert!(serializer.serialize(&[0x05_2211], &mut output).is_err());
        assert!(serializer.serialize(&[0x05_2211, 0x05_4433, 0xfa_6655], &mut output).is_err());
    }

    #[test]
    fn native_uac3_serializer_deinterleaves_channels_and_reverses_64_bit_slots() {
        let mut input = Vec::new();
        for index in 0..8u8 {
            input.push(0x10 + index);
            input.push(0x20 + index);
        }
        let mut serializer = NativeDsdUac3Serializer::new(2).unwrap();
        let mut output = Vec::new();
        serializer.serialize(&input, &mut output).unwrap();
        assert_eq!(output, [
            0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x10,
            0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21, 0x20,
        ]);
        assert!(serializer.finish().is_ok());
    }

    #[test]
    fn native_uac3_serializer_retains_partial_slot_groups_and_rejects_truncated_eof() {
        let mut serializer = NativeDsdUac3Serializer::new(2).unwrap();
        let mut output = Vec::new();
        serializer.serialize(&[1, 2, 3, 4], &mut output).unwrap();
        assert!(output.is_empty());
        assert!(serializer.finish().is_err());
        serializer.serialize(&[5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], &mut output).unwrap();
        assert_eq!(output.len(), 16);
        assert!(serializer.finish().is_ok());
    }
}
