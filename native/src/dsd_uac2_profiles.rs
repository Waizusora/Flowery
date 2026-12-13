//! Device-specific UAC2 Native DSD compatibility profiles.
//!
//! UAC2 RAW_DATA only identifies an uninterpreted-data alternate. It does not
//! define DSD bit order, channel packing, word alignment, or clock ratio.
//! Consequently the production profile registry is intentionally empty until
//! a DAC has been positively identified and its transport independently tested.

use crate::usb_audio::UsbAudioFormat;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Uac2DsdPacking {
    ByteInterleaved,
    Word16Le,
    Word32Le,
    Word32Be,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Uac2DsdBitOrder {
    MostSignificantBitFirst,
    LeastSignificantBitFirst,
}

impl Uac2DsdPacking {
    fn word_bytes(self) -> usize {
        match self {
            Self::ByteInterleaved => 1,
            Self::Word16Le => 2,
            Self::Word32Le | Self::Word32Be => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Uac2NativeDsdProfile {
    pub vendor_id: u16,
    pub product_id: u16,
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub channels: u8,
    pub subslot_bytes: u8,
    pub bit_resolution: u8,
    pub packing: Uac2DsdPacking,
    pub bit_order: Uac2DsdBitOrder,
    /// Number of DSD bits represented by one USB transport clock tick.
    pub clock_divisor: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Uac2NativeDsdPlan {
    pub profile: Uac2NativeDsdProfile,
    pub dsd_rate: u32,
    pub transport_rate: u32,
    pub endpoint_address: u8,
}

const VALIDATED_PROFILES: &[Uac2NativeDsdProfile] = &[];

/// Production lookup is deliberately deny-by-default. Add a profile only
/// after confirming the exact VID/PID, descriptor tuple, packing and clock.
pub(crate) fn find_profile(
    vendor_id: u16,
    product_id: u16,
    interface_number: u8,
    alternate_setting: u8,
) -> Option<&'static Uac2NativeDsdProfile> {
    VALIDATED_PROFILES.iter().find(|profile| {
        profile.vendor_id == vendor_id
            && profile.product_id == product_id
            && profile.interface_number == interface_number
            && profile.alternate_setting == alternate_setting
    })
}


/// Resolve a connected device against the production registry. The requested
/// transport rate is derived from the profile ratio; the USB session must still
/// verify the actual Clock Source rate with GET_CUR after SET_CUR at start.
pub(crate) fn resolve_device_profile(
    vendor_id: u16,
    product_id: u16,
    formats: &[UsbAudioFormat],
    dsd_rate: u32,
    channels: u8,
) -> Result<Uac2NativeDsdPlan, String> {
    let mut matched_identity = false;
    let mut last_error = None;
    for format in formats.iter().filter(|format| {
        format.protocol == 0x20 && format.raw_data && !format.dsd_format
            && format.channels == Some(channels)
    }) {
        let Some(profile) = find_profile(
            vendor_id, product_id, format.interface_number, format.alternate_setting,
        ) else {
            continue;
        };
        matched_identity = true;
        let divisor = u32::from(profile.clock_divisor);
        if divisor == 0 || dsd_rate == 0 || !dsd_rate.is_multiple_of(divisor) {
            last_error = Some("DSD rate is incompatible with the matched UAC2 profile clock ratio".to_string());
            continue;
        }
        let requested_transport_rate = dsd_rate / divisor;
        match resolve(
            vendor_id, product_id, profile, format, dsd_rate, requested_transport_rate,
        ) {
            Ok(plan) => return Ok(plan),
            Err(error) => last_error = Some(error),
        }
    }
    if matched_identity {
        Err(last_error.unwrap_or_else(|| "Matched UAC2 profile did not resolve".into()))
    } else {
        Err("No validated UAC2 Native DSD profile matches this VID/PID and RAW_DATA alternate".into())
    }
}

/// Resolve a profile only when the complete descriptor and clock tuple match.
/// RAW_DATA without an exact validated profile is never promoted to Native DSD.
pub(crate) fn resolve(
    vendor_id: u16,
    product_id: u16,
    profile: &Uac2NativeDsdProfile,
    format: &UsbAudioFormat,
    dsd_rate: u32,
    negotiated_clock_rate: u32,
) -> Result<Uac2NativeDsdPlan, String> {
    if vendor_id != profile.vendor_id || product_id != profile.product_id {
        return Err("Connected USB VID/PID does not match the Native DSD profile".into());
    }
    if format.protocol != 0x20 || !format.raw_data || format.dsd_format {
        return Err("UAC2 Native DSD profile requires a UAC2 RAW_DATA alternate".into());
    }
    if format.interface_number != profile.interface_number
        || format.alternate_setting != profile.alternate_setting
        || format.channels != Some(profile.channels)
        || format.subslot_bytes != Some(profile.subslot_bytes)
        || format.bit_resolution != Some(profile.bit_resolution)
        || format.format_type != Some(1)
    {
        return Err("UAC2 descriptor tuple does not match the validated Native DSD profile".into());
    }
    if profile.vendor_id == 0 || profile.product_id == 0
        || profile.channels == 0 || profile.channels > 8
        || profile.clock_divisor == 0
        || usize::from(profile.subslot_bytes) % profile.packing.word_bytes() != 0
        || profile.bit_resolution == 0
        || u16::from(profile.bit_resolution) > u16::from(profile.subslot_bytes) * 8
    {
        return Err("UAC2 Native DSD profile contains invalid packing or identity parameters".into());
    }
    let endpoint_address = format.endpoint_address
        .ok_or_else(|| "UAC2 profile alternate has no validated data endpoint".to_string())?;
    if endpoint_address & 0x80 != 0
        || format.max_packet_size.unwrap_or(0) == 0
        || format.interval.unwrap_or(0) == 0
    {
        return Err("UAC2 profile alternate has invalid endpoint direction or service parameters".into());
    }
    if format.synchronization_type == Some(1) && format.feedback_endpoint_address.is_none() {
        return Err("UAC2 profile alternate requires unsupported implicit feedback".into());
    }
    if dsd_rate == 0 || !dsd_rate.is_multiple_of(u32::from(profile.clock_divisor)) {
        return Err("DSD rate is not divisible by the profile transport clock ratio".into());
    }
    let transport_rate = dsd_rate / u32::from(profile.clock_divisor);
    // UAC2 sampling frequencies are advertised by the Clock Source GET_RANGE
    // control, not by the Type I RAW_DATA alternate. Preserve explicit parser
    // constraints when present; otherwise defer the authoritative rate check
    // to Android's live Clock Source GET_RANGE negotiation before transfer.
    let has_descriptor_rate_constraint =
        !format.sample_rates.is_empty() || format.continuous_rate_range.is_some();
    let rate_advertised = format.sample_rates.contains(&transport_rate)
        || format.continuous_rate_range.is_some_and(|(min, max)| {
            transport_rate >= min && transport_rate <= max
        });
    if has_descriptor_rate_constraint && !rate_advertised {
        return Err("Profile transport clock is outside the alternate's explicit rate constraints".into());
    }
    if negotiated_clock_rate != transport_rate {
        return Err(format!(
            "Negotiated UAC2 clock {negotiated_clock_rate} Hz does not match profile transport rate {transport_rate} Hz"
        ));
    }
    Ok(Uac2NativeDsdPlan { profile: *profile, dsd_rate, transport_rate, endpoint_address })
}

#[cfg(test)]
mod tests {
    use super::{find_profile, resolve, resolve_device_profile, Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdProfile};
    use crate::usb_audio::{UsbAudioDataFormat, UsbAudioFormat};

    fn test_profile() -> Uac2NativeDsdProfile {
        Uac2NativeDsdProfile {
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
        }
    }

    fn raw_format() -> UsbAudioFormat {
        UsbAudioFormat {
            interface_number: 2,
            alternate_setting: 3,
            protocol: 0x20,
            channels: Some(2),
            subslot_bytes: Some(4),
            bit_resolution: Some(32),
            format_type: Some(1),
            data_format: None,
            supported_data_formats: Vec::<UsbAudioDataFormat>::new(),
            raw_data: true,
            dsd_format: false,
            sample_rates: vec![88_200],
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

    #[test]
    fn exact_profile_descriptor_and_clock_tuple_is_accepted() {
        let plan = resolve(0x1234, 0x5678, &test_profile(), &raw_format(), 2_822_400, 88_200).unwrap();
        assert_eq!(plan.transport_rate, 88_200);
        assert_eq!(plan.endpoint_address, 0x01);
        assert_eq!(plan.profile.packing, Uac2DsdPacking::Word32Le);
        assert_eq!(plan.profile.bit_order, Uac2DsdBitOrder::MostSignificantBitFirst);
    }

    #[test]
    fn descriptor_mismatch_and_clock_mismatch_are_rejected() {
        let profile = test_profile();
        let mut format = raw_format();
        format.interface_number = 1;
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 88_200).is_err());

        let mut format = raw_format();
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 44_100).is_err());
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_401, 88_200).is_err());
        assert!(resolve(0xffff, 0x5678, &profile, &format, 2_822_400, 88_200).is_err());
        format.sample_rates = vec![44_100];
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 88_200).is_err());
        // UAC2 rate support is authoritative only after Clock Source GET_RANGE;
        // an absent Type I rate list must defer rather than reject the profile.
        format.sample_rates.clear();
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 88_200).is_ok());
    }

    #[test]
    fn generic_raw_data_and_pcm_fallback_do_not_enable_native_dsd() {
        let profile = test_profile();
        let mut format = raw_format();
        format.raw_data = false;
        format.data_format = Some(UsbAudioDataFormat::Pcm);
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 88_200).is_err());

        format.raw_data = true;
        format.protocol = 0x30;
        assert!(resolve(0x1234, 0x5678, &profile, &format, 2_822_400, 88_200).is_err());
    }

    #[test]
    fn production_registry_has_no_unverified_device_entries() {
        assert!(find_profile(0x1234, 0x5678, 2, 3).is_none());
        assert!(find_profile(0, 0, 0, 0).is_none());
        assert!(resolve_device_profile(0x1234, 0x5678, &[raw_format()], 2_822_400, 2)
            .unwrap_err().contains("No validated UAC2 Native DSD profile"));
    }
}
