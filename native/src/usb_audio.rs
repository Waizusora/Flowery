//! USB Audio Class descriptor parsing shared by all class-compliant DACs.
//!
//! This module intentionally does not contain VID/PID-specific device tables.
//! It parses configuration descriptors and reports candidate playback alternates.
//! Runtime clock selection and isochronous transfer scheduling belong to the USB
//! transport layer and must be validated against the selected interface/alternate.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbAudioDataFormat {
    Pcm,
    Pcm8,
    IeeeFloat,

}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsbAudioFormat {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub protocol: u8,
    pub channels: Option<u8>,
    pub subslot_bytes: Option<u8>,
    pub bit_resolution: Option<u8>,
    pub format_type: Option<u8>,
    pub data_format: Option<UsbAudioDataFormat>,
    /// Every Type I data format advertised by the UAC alternate.
    /// UAC1 has one format tag; UAC2 bmFormats is a bitmask and may advertise several.
    pub supported_data_formats: Vec<UsbAudioDataFormat>,
    /// UAC2/UAC3 RAW_DATA format bit. This marks a raw-data alternate, not by itself a complete DSD transport contract.
    pub raw_data: bool,
    /// UAC3 Type I DSD format bit (bmFormats D5); distinct from RAW_DATA D6.
    pub dsd_format: bool,
    pub sample_rates: Vec<u32>,
    pub continuous_rate_range: Option<(u32, u32)>,
    /// UAC1 class-specific endpoint bmAttributes bit 0. None means the
    /// class-specific endpoint descriptor was absent from the raw stream.
    pub uac1_sampling_frequency_control: Option<bool>,
    pub endpoint_address: Option<u8>,
    pub max_packet_size: Option<u16>,
    pub interval: Option<u8>,
    pub synchronization_type: Option<u8>,
    pub feedback_endpoint_address: Option<u8>,
    pub feedback_max_packet_size: Option<u16>,
    pub feedback_interval: Option<u8>,
    /// SuperSpeed isochronous Endpoint Companion bMaxBurst (0..=15).
    pub ss_max_burst: Option<u8>,
    /// SuperSpeed isochronous Endpoint Companion Mult (0..=2).
    pub ss_mult: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsbAudioParseResult {
    pub uac_version: Option<&'static str>,
    pub formats: Vec<UsbAudioFormat>,
    pub warnings: Vec<String>,
    /// UAC3 Cluster descriptor ID → bNrChannels, collected while scanning the
    /// configuration for high-capability cluster headers.
    #[serde(skip)]
    pub uac3_cluster_channels: std::collections::HashMap<u16, u8>,
}

#[derive(Default)]
struct Alternate {
    interface_number: u8,
    alternate_setting: u8,
    protocol: u8,
    subclass: u8,
    advertised_endpoint_count: u8,
    observed_endpoint_count: u8,
    invalid_endpoint_layout: bool,
    channels: Option<u8>,
    subslot_bytes: Option<u8>,
    bit_resolution: Option<u8>,
    format_type: Option<u8>,
    data_format: Option<UsbAudioDataFormat>,
    supported_data_formats: Vec<UsbAudioDataFormat>,
    raw_data: bool,
    dsd_format: bool,
    sample_rates: Vec<u32>,
    continuous_rate_range: Option<(u32, u32)>,
    uac1_sampling_frequency_control: Option<bool>,
    endpoint_address: Option<u8>,
    max_packet_size: Option<u16>,
    interval: Option<u8>,
    synchronization_type: Option<u8>,
    synchronization_address: Option<u8>,
    feedback_endpoints: Vec<(u8, u16, u8)>,
    uac3_cluster_descriptor_id: Option<u16>,
    /// SuperSpeed Endpoint Companion wBytesPerInterval for the data OUT endpoint.
    ss_bytes_per_interval: Option<u16>,
    ss_max_burst: Option<u8>,
    ss_mult: Option<u8>,
    /// True after a data OUT endpoint until its companion is consumed or skipped.
    awaiting_ss_companion: bool,
    invalid_format_descriptor: bool,
}

fn le24(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from(b.get(i).copied()?)
        | (u32::from(b.get(i + 1).copied()?) << 8)
        | (u32::from(b.get(i + 2).copied()?) << 16))
}

fn valid_endpoint_address(address: u8, input: bool) -> bool {
    address & 0x70 == 0
        && address & 0x0f != 0
        && (address & 0x80 != 0) == input
}


/// Validate the feedback relationship for the sole playback data endpoint.
///
/// This transport implements explicit feedback only. Asynchronous OUT
/// alternates without a protocol-valid feedback endpoint are rejected; an
/// absent endpoint is not treated as permission to schedule at nominal rate.
/// Adaptive and synchronous data endpoints must not advertise a feedback link.
fn valid_feedback_association(
    protocol: u8,
    data_endpoint_address: Option<u8>,
    synchronization_type: Option<u8>,
    synchronization_address: Option<u8>,
    feedback_endpoints: &[(u8, u16, u8)],
) -> bool {
    match (protocol, synchronization_type, data_endpoint_address) {
        // UAC1 uses the 9-byte data endpoint's bSynchAddress field for an
        // exact endpoint-address association with its 9-byte synch endpoint.
        (0x00, Some(1), Some(_)) => match synchronization_address {
            Some(address) => feedback_endpoints.len() == 1
                && feedback_endpoints.iter().filter(|(candidate, _, _)| *candidate == address).count() == 1,
            None => false,
        },
        (0x00, Some(0 | 2 | 3), Some(_)) => {
            synchronization_address.is_none() && feedback_endpoints.is_empty()
        }
        // UAC2/UAC3 have no bSynchAddress. Prefer the USB 2.0 §9.6.6 same
        // endpoint-number pair in the opposite direction. Many UAC2 DACs
        // (for example JadeAudio JA11) advertise a single feedback IN on a
        // different endpoint number in the same alternate; accept that sole
        // opposite-direction feedback endpoint so playback is not rejected.
        // Implicit feedback still requires a separate associated IN data path
        // and is not treated as explicit feedback here.
        (0x20 | 0x30, Some(1), Some(data_address)) => {
            synchronization_address.is_none()
                && matches!(
                    feedback_endpoints,
                    [(candidate, _, _)] if (candidate & 0x80) != (data_address & 0x80)
                )
        }
        (0x20 | 0x30, Some(0 | 2 | 3), Some(_)) => {
            synchronization_address.is_none() && feedback_endpoints.is_empty()
        }
        _ => false,
    }
}

/// Scan the configuration blob for UAC3 high-capability Cluster headers.
///
/// Cluster descriptors use a leading little-endian `wLength` rather than the
/// standard `bLength` framing, so they are collected with a sliding window
/// before the ordinary descriptor walk. Layout matches Linux
/// `uac3_cluster_header_descriptor`: wLength, bDescriptorType (0x24),
/// bDescriptorSubtype (0x47), wDescriptorID, bNrChannels.
fn scan_uac3_cluster_headers(bytes: &[u8], output: &mut UsbAudioParseResult) {
    const CS_INTERFACE: u8 = 0x24;
    const UAC3_CS_CLUSTER: u8 = 0x47;
    let mut i = 0usize;
    while i + 7 <= bytes.len() {
        let w_length = u16::from_le_bytes([bytes[i], bytes[i + 1]]) as usize;
        if w_length >= 7
            && bytes[i + 2] == CS_INTERFACE
            && bytes[i + 3] == UAC3_CS_CLUSTER
        {
            let id = u16::from_le_bytes([bytes[i + 4], bytes[i + 5]]);
            let channels = bytes[i + 6];
            if (1..=16).contains(&channels) {
                output.uac3_cluster_channels.insert(id, channels);
            }
            i += w_length.max(1);
            continue;
        }
        i += 1;
    }
}

/// Validate a SuperSpeed isochronous Endpoint Companion descriptor for a data endpoint.
/// USB 3.2 §9.6.7: Mult is 0..=2, reserved/SSP bits are rejected, and
/// wBytesPerInterval cannot exceed (bMaxBurst + 1) * (Mult + 1) * wMaxPacketSize.
fn parse_ss_isochronous_companion(
    endpoint_max_packet_size: u16,
    descriptor: &[u8],
) -> Result<(u8, u8, u16), &'static str> {
    if descriptor.len() != 6 || descriptor[0] != 6 || descriptor[1] != 0x30 {
        return Err("SuperSpeed isochronous Endpoint Companion must be exactly 6 bytes");
    }
    if endpoint_max_packet_size == 0 || endpoint_max_packet_size > 1_024 {
        return Err("SuperSpeed isochronous wMaxPacketSize must be between 1 and 1024 bytes");
    }
    let max_burst = descriptor[2];
    let attributes = descriptor[3];
    let mult = attributes & 0x03;
    let bytes_per_interval = u16::from_le_bytes([descriptor[4], descriptor[5]]);
    if max_burst > 15 {
        return Err("SuperSpeed isochronous bMaxBurst exceeds 15");
    }
    if attributes & 0xfc != 0 || mult > 2 {
        return Err("SuperSpeed isochronous bmAttributes contains reserved or unsupported SSP bits");
    }
    if max_burst == 0 && mult != 0 {
        return Err("SuperSpeed isochronous Mult must be zero when bMaxBurst is zero");
    }
    if bytes_per_interval == 0 {
        return Err("SuperSpeed isochronous wBytesPerInterval must be non-zero");
    }
    let maximum = u32::from(endpoint_max_packet_size)
        .checked_mul(u32::from(max_burst) + 1)
        .and_then(|value| value.checked_mul(u32::from(mult) + 1))
        .ok_or("SuperSpeed isochronous companion capacity overflow")?;
    if u32::from(bytes_per_interval) > maximum {
        return Err("SuperSpeed isochronous wBytesPerInterval exceeds companion capacity");
    }
    Ok((max_burst, mult, bytes_per_interval))
}

/// Parse a USB configuration descriptor blob returned by UsbDeviceConnection.getRawDescriptors().
/// Malformed/truncated descriptors stop parsing safely and are reported as warnings.
pub fn parse_configuration_descriptors(bytes: &[u8]) -> UsbAudioParseResult {
    let mut result = UsbAudioParseResult {
        uac_version: None,
        formats: Vec::new(),
        warnings: Vec::new(),
        uac3_cluster_channels: std::collections::HashMap::new(),
    };
    scan_uac3_cluster_headers(bytes, &mut result);
    let mut current: Option<Alternate> = None;
    let mut offset = 0usize;

    let finish = |alt: Option<Alternate>, output: &mut UsbAudioParseResult| {
        if let Some(mut a) = alt {
            if a.channels.is_none() {
                if let Some(cluster_id) = a.uac3_cluster_descriptor_id {
                    if let Some(channels) = output.uac3_cluster_channels.get(&cluster_id).copied() {
                        a.channels = Some(channels);
                    }
                }
            }
            let feedback_association_valid = valid_feedback_association(
                a.protocol,
                a.endpoint_address,
                a.synchronization_type,
                a.synchronization_address,
                &a.feedback_endpoints,
            );
            let associated_feedback = match (a.protocol, a.endpoint_address) {
                (0x00, _) => a.synchronization_address.and_then(|address|
                    a.feedback_endpoints.iter().find(|(candidate, _, _)| *candidate == address)
                ),
                (0x20 | 0x30, Some(data_address)) => {
                    // Prefer the same endpoint-number pair when present; otherwise
                    // use the sole opposite-direction feedback endpoint.
                    a.feedback_endpoints.iter().find(|(candidate, _, _)|
                        (*candidate & 0x80) != (data_address & 0x80)
                            && (*candidate & 0x0f) == (data_address & 0x0f)
                    ).or_else(|| {
                        if a.feedback_endpoints.len() == 1 {
                            a.feedback_endpoints.iter().find(|(candidate, _, _)|
                                (*candidate & 0x80) != (data_address & 0x80)
                            )
                        } else {
                            None
                        }
                    })
                }
                _ => None,
            };
            if a.subclass == 0x02 && a.endpoint_address.is_some() && !feedback_association_valid {
                output.warnings.push(format!(
                    "Invalid USB Audio feedback association in interface {} alternate {}",
                    a.interface_number, a.alternate_setting
                ));
            }
            if a.subclass == 0x02
                && !a.invalid_format_descriptor
                && !a.invalid_endpoint_layout
                && feedback_association_valid
                && a.observed_endpoint_count == a.advertised_endpoint_count
                && a.alternate_setting > 0
                && a.endpoint_address
                    .map(|address| valid_endpoint_address(address, false))
                    .unwrap_or(false)
            {
                output.formats.push(UsbAudioFormat {
                    interface_number: a.interface_number,
                    alternate_setting: a.alternate_setting,
                    protocol: a.protocol,
                    channels: a.channels,
                    subslot_bytes: a.subslot_bytes,
                    bit_resolution: a.bit_resolution,
                    format_type: a.format_type,
                    data_format: a.data_format,
                    supported_data_formats: a.supported_data_formats,
                    raw_data: a.raw_data,
                    dsd_format: a.dsd_format,
                    sample_rates: a.sample_rates,
                    continuous_rate_range: a.continuous_rate_range,
                    uac1_sampling_frequency_control: a.uac1_sampling_frequency_control,
                    endpoint_address: a.endpoint_address,
                    max_packet_size: a.ss_bytes_per_interval.or(a.max_packet_size),
                    interval: a.interval,
                    synchronization_type: a.synchronization_type,
                    // UAC1 uses bSynchAddress; UAC2 uses USB endpoint-number
                    // matching. Both associations are resolved within this alternate.
                    feedback_endpoint_address: associated_feedback.map(|(address, _, _)| *address),
                    feedback_max_packet_size: associated_feedback.map(|(_, packet, _)| *packet),
                    feedback_interval: associated_feedback.map(|(_, _, interval)| *interval),
                    ss_max_burst: a.ss_max_burst,
                    ss_mult: a.ss_mult,
                });
            }
        }
    };

    while offset < bytes.len() {
        if bytes.len() - offset < 2 {
            result.warnings.push(format!("Truncated descriptor header at byte {offset}"));
            break;
        }
        let length = bytes[offset] as usize;
        let kind = bytes[offset + 1];
        if length < 2 || offset + length > bytes.len() {
            result.warnings.push(format!("Invalid descriptor length {length} at byte {offset}"));
            break;
        }
        let d = &bytes[offset..offset + length];
        match kind {
            0x04 if length < 9 => {
                finish(current.take(), &mut result);
                current = None;
                result.warnings.push(format!(
                    "Truncated interface descriptor at byte {offset}: expected at least 9 bytes, got {length}"
                ));
            }
            0x04 => {
                finish(current.take(), &mut result);
                let class = d[5];
                let subclass = d[6];
                let protocol = d[7];
                if class == 0x01 && (subclass == 0x01 || subclass == 0x02) {
                    // Prefer AudioControl when present; AudioStreaming still labels
                    // the configuration when only streaming interfaces are visible.
                    let label = match protocol {
                        0x00 => "UAC1",
                        0x20 => "UAC2",
                        0x30 => "UAC3",
                        _ => "UAC-unknown",
                    };
                    if subclass == 0x01 || result.uac_version.is_none() {
                        result.uac_version = Some(label);
                    }
                }
                current = Some(Alternate {
                    interface_number: d[2],
                    alternate_setting: d[3],
                    protocol,
                    subclass,
                    advertised_endpoint_count: d[4],
                    ..Alternate::default()
                });
            }
            0x24 if length < 3 => {
                if let Some(a) = current.as_mut() {
                    if a.subclass == 0x02 {
                        a.invalid_format_descriptor = true;
                        result.warnings.push(format!("Truncated AudioStreaming class-specific descriptor at byte {offset}"));
                    }
                }
            }
            0x24 if length >= 3 => {
                if let Some(a) = current.as_mut() {
                    if a.subclass == 0x02 {
                        match d[2] {
                            // UAC1 AS_GENERAL has a fixed 7-byte layout.
                            0x01 if a.protocol == 0x00 && length != 7 => {
                                a.invalid_format_descriptor = true;
                                result.warnings.push(format!(
                                    "Invalid UAC1 AS_GENERAL descriptor length at byte {offset}: expected 7, got {length}"
                                ));
                            }
                            0x01 if a.protocol == 0x00 && length == 7 => {
                                let format_tag = u16::from_le_bytes([d[5], d[6]]);
                                a.data_format = match format_tag {
                                    0x0001 => Some(UsbAudioDataFormat::Pcm),
                                    0x0002 => Some(UsbAudioDataFormat::Pcm8),
                                    0x0003 => Some(UsbAudioDataFormat::IeeeFloat),
                                    _ => None,
                                };
                                a.supported_data_formats = a.data_format.into_iter().collect();
                            }
                            // FORMAT_TYPE_I: format, channels, subframe size, bit resolution, rate count.
                            0x02 if a.protocol == 0x00 && length < 8 => {
                                a.invalid_format_descriptor = true;
                                result.warnings.push(format!("Truncated UAC1 FORMAT_TYPE_I descriptor at byte {offset}"));
                            }
                            0x02 if a.protocol == 0x00 && length >= 8 => {
                                a.format_type = Some(d[3]);
                                a.channels = Some(d[4]);
                                a.subslot_bytes = Some(d[5]);
                                a.bit_resolution = Some(d[6]);
                                let count = d[7] as usize;
                                let expected_length = if count == 0 { 14 } else {
                                    8usize.saturating_add(count.saturating_mul(3))
                                };
                                if length != expected_length {
                                    a.invalid_format_descriptor = true;
                                    result.warnings.push(format!(
                                        "Invalid UAC1 FORMAT_TYPE_I length at byte {offset}: expected {expected_length}, got {length}"
                                    ));
                                } else if count == 0 {
                                    let min = le24(d, 8);
                                    let max = le24(d, 11);
                                    match (min, max) {
                                        (Some(min), Some(max)) if min > 0 && min <= max => {
                                            a.continuous_rate_range = Some((min, max));
                                        }
                                        _ => {
                                            a.invalid_format_descriptor = true;
                                            result.warnings.push(format!("Invalid UAC1 continuous sample-rate range at byte {offset}"));
                                        }
                                    }
                                } else {
                                    for index in 0..count {
                                        match le24(d, 8 + index * 3) {
                                            Some(rate) if rate > 0 => a.sample_rates.push(rate),
                                            _ => {
                                                a.invalid_format_descriptor = true;
                                                result.warnings.push(format!("Invalid UAC1 discrete sample rate at byte {offset}"));
                                                break;
                                            }
                                        }
                                    }
                                }
                            }
                            // UAC2 AS_GENERAL: bmFormats is a 32-bit bitmap at bytes 6..10.
                            // Exactly one supported Type I format bit must be selected.
                            0x01 if a.protocol == 0x20 && length != 16 => {
                                a.invalid_format_descriptor = true;
                                result.warnings.push(format!(
                                    "Invalid UAC2 AS_GENERAL descriptor length at byte {offset}: expected 16, got {length}"
                                ));
                            }
                            0x01 if a.protocol == 0x20 && length == 16 => {
                                a.channels = Some(d[10]);
                                let formats = u32::from_le_bytes([d[6], d[7], d[8], d[9]]);
                                // UAC2 bit 31 is RAW_DATA. It is only a raw-stream capability marker;
                                // legacy Native DSD still requires a device-specific transport quirk.
                                a.raw_data = formats & (1u32 << 31) != 0;
                                a.supported_data_formats = [
                                    (0x0000_0001, UsbAudioDataFormat::Pcm),
                                    (0x0000_0002, UsbAudioDataFormat::Pcm8),
                                    (0x0000_0004, UsbAudioDataFormat::IeeeFloat),
                                ].into_iter()
                                    .filter_map(|(bit, format)| (formats & bit != 0).then_some(format))
                                    .collect();
                                // Preserve the legacy single-format summary while allowing
                                // the planner to select any advertised UAC2 bmFormats bit.
                                a.data_format = if a.supported_data_formats.len() == 1 {
                                    a.supported_data_formats.first().copied()
                                } else {
                                    None
                                };
                            }
                            // UAC2 FORMAT_TYPE: Type I, subslot size and bit resolution.
                            0x02 if a.protocol == 0x20 && length != 6 => {
                                a.invalid_format_descriptor = true;
                                result.warnings.push(format!(
                                    "Invalid UAC2 FORMAT_TYPE descriptor length at byte {offset}: expected 6, got {length}"
                                ));
                            }
                            0x02 if a.protocol == 0x20 && length == 6 => {
                                a.format_type = Some(d[3]);
                                a.subslot_bytes = Some(d[4]);
                                a.bit_resolution = Some(d[5]);
                            }
                            // UAC3 AS_GENERAL (Linux uac3_as_header_descriptor, 23 bytes).
                            0x01 if a.protocol == 0x30 && length != 23 => {
                                a.invalid_format_descriptor = true;
                                result.warnings.push(format!(
                                    "Invalid UAC3 AS_GENERAL descriptor length at byte {offset}: expected 23, got {length}"
                                ));
                            }
                            0x01 if a.protocol == 0x30 && length == 23 => {
                                a.uac3_cluster_descriptor_id = Some(u16::from_le_bytes([d[8], d[9]]));
                                let formats = u64::from_le_bytes(d[10..18].try_into().unwrap());
                                // UAC3 Type I DSD and RAW_DATA are separate format bits:
                                // D5 is DSD, D6 is generic RAW_DATA (USB Audio Data Formats 3.0, Table A-2).
                                a.dsd_format = formats & (1u64 << 5) != 0;
                                a.raw_data = formats & (1u64 << 6) != 0;
                                a.subslot_bytes = Some(d[18]);
                                a.bit_resolution = Some(d[19]);
                                a.supported_data_formats = [
                                    (0x0000_0001u64, UsbAudioDataFormat::Pcm),
                                    (0x0000_0002u64, UsbAudioDataFormat::Pcm8),
                                    (0x0000_0004u64, UsbAudioDataFormat::IeeeFloat),
                                ].into_iter()
                                    .filter_map(|(bit, format)| (formats & bit != 0).then_some(format))
                                    .collect();
                                a.format_type = if formats & 0x7f != 0 { Some(1) } else { None };
                                a.data_format = if a.supported_data_formats.len() == 1 {
                                    a.supported_data_formats.first().copied()
                                } else {
                                    None
                                };
                            }
                            _ => {}
                        }
                    }
                }
            }
            // UAC1 class-specific endpoint descriptor (EP_GENERAL). The
            // bmAttributes sampling-frequency-control bit determines whether
            // the host is allowed to issue SET_CUR for the endpoint clock.
            0x25 if length < 7 => {
                if let Some(a) = current.as_mut() {
                    if a.subclass == 0x02 && a.protocol == 0x00 && d.get(2) == Some(&0x01) {
                        a.invalid_endpoint_layout = true;
                        result.warnings.push(format!(
                            "Truncated UAC1 class-specific endpoint descriptor at byte {offset}: expected 7 bytes, got {length}"
                        ));
                    }
                }
            }
            0x25 if length > 7 => {
                if let Some(a) = current.as_mut() {
                    if a.subclass == 0x02 && a.protocol == 0x00
                        && a.endpoint_address.is_some() && d[2] == 0x01
                    {
                        a.invalid_endpoint_layout = true;
                        result.warnings.push(format!(
                            "Invalid UAC1 class-specific endpoint descriptor length at byte {offset}: expected 7, got {length}"
                        ));
                    }
                }
            }
            0x25 => {
                if let Some(a) = current.as_mut() {
                    if a.subclass == 0x02 && a.protocol == 0x00
                        && a.endpoint_address.is_some() && d[2] == 0x01
                    {
                        a.uac1_sampling_frequency_control = Some(d[3] & 0x01 != 0);
                    }
                }
            }
            0x05 if length < 7 => {
                if let Some(a) = current.as_mut() {
                    a.observed_endpoint_count = a.observed_endpoint_count.saturating_add(1);
                    if a.subclass == 0x02 {
                        a.invalid_endpoint_layout = true;
                    }
                }
                result.warnings.push(format!(
                    "Truncated endpoint descriptor at byte {offset}: expected at least 7 bytes, got {length}"
                ));
            }
            0x05 => {
                if let Some(a) = current.as_mut() {
                    a.awaiting_ss_companion = false;
                    a.observed_endpoint_count = a.observed_endpoint_count.saturating_add(1);
                    let expected_length = match a.protocol {
                        0x00 => 9,  // UAC1: bRefresh and bSynchAddress are present.
                        0x20 | 0x30 => 7,  // UAC2/UAC3: standard USB endpoint descriptor only.
                        _ => 0,
                    };
                    if a.subclass == 0x02 && (expected_length == 0 || length != expected_length) {
                        a.invalid_endpoint_layout = true;
                        result.warnings.push(format!(
                            "Invalid UAC{} AudioStreaming endpoint descriptor length at byte {offset}: expected {}, got {length}",
                            if a.protocol == 0x00 { "1" } else if a.protocol == 0x20 { "2" } else if a.protocol == 0x30 { "3" } else { "-unknown" },
                            expected_length
                        ));
                    } else if a.subclass == 0x02 && (d[3] & 0x03) == 0x01 {
                        let is_input = d[2] & 0x80 != 0;
                        let usage = (d[3] >> 4) & 0x03;
                        let synchronization_type = (d[3] >> 2) & 0x03;
                        let endpoint_attributes_reserved = d[3] & 0xc0 != 0;
                        let address_valid = valid_endpoint_address(d[2], is_input);
                        let packet_size = u16::from_le_bytes([d[4], d[5]]);
                        // Bits 15..13 are reserved in wMaxPacketSize for
                        // isochronous endpoints at both Full- and High-Speed.
                        let packet_size_valid = packet_size & 0xe000 == 0;
                        // A feedback endpoint is an IN isochronous endpoint with
                        // no synchronization type and feedback usage. Reserved
                        // attribute bits and sync encodings are never accepted.
                        let feedback_attributes_valid = synchronization_type == 0
                            && !endpoint_attributes_reserved
                            && match a.protocol {
                                // UAC1 synch endpoints have no usage-type bits;
                                // bInterval is 1, bRefresh is 1..9, bSynchAddress is 0.
                                0x00 => usage == 0 && length == 9 && d[6] == 1
                                    && (1..=9).contains(&d[7]) && d[8] == 0,
                                // UAC2/UAC3 explicit feedback endpoints use Usage Type 01.
                                0x20 | 0x30 => usage == 1 && length == 7,
                                _ => false,
                            };
                        // AudioStreaming data endpoints use synchronization types
                        // asynchronous (1), adaptive (2), or synchronous (3).
                        // UAC1 reserves bRefresh=0 on data endpoints; bSynchAddress
                        // is interpreted separately for asynchronous OUT feedback.
                        let data_endpoint_attributes_valid = !endpoint_attributes_reserved
                            && (1..=3).contains(&synchronization_type)
                            // UAC1 §4.6.1.1 requires a 1 ms interval and bRefresh=0
                            // on AudioStreaming data endpoints.
                            && (a.protocol != 0x00 || (d[6] == 1 && d[7] == 0));
                        let is_feedback_candidate = is_input
                            && address_valid && packet_size_valid
                            && feedback_attributes_valid;
                        if is_feedback_candidate {
                            if a.feedback_endpoints.iter().any(|(address, _, _)| *address == d[2]) {
                                a.invalid_endpoint_layout = true;
                                result.warnings.push(format!(
                                    "Duplicate feedback endpoint address {:#04x} at byte {offset}",
                                    d[2]
                                ));
                            } else {
                                a.feedback_endpoints.push((d[2], packet_size, if a.protocol == 0x00 { d[7] } else { d[6] }));
                            }
                        } else if !is_input && usage == 0 && address_valid && packet_size_valid
                            && data_endpoint_attributes_valid {
                            if a.endpoint_address.is_some() {
                                a.invalid_endpoint_layout = true;
                                result.warnings.push(format!(
                                    "Multiple playback isochronous OUT endpoints in one alternate at byte {offset}"
                                ));
                            } else {
                            a.endpoint_address = Some(d[2]);
                            a.synchronization_type = Some((d[3] >> 2) & 0x03);
                            a.synchronization_address = d.get(8).copied().filter(|address| *address != 0);
                            a.max_packet_size = Some(packet_size);
                            a.interval = Some(d[6]);
                            // SuperSpeed companion descriptors, when present,
                            // immediately follow the endpoint they describe.
                            a.awaiting_ss_companion = true;
                            a.ss_bytes_per_interval = None;
                            a.ss_max_burst = None;
                            a.ss_mult = None;
                            }
                        } else if is_input && usage == 0 && address_valid && packet_size_valid
                            && data_endpoint_attributes_valid {
                            // A valid IN AudioStreaming data endpoint is a capture
                            // stream, not an explicit feedback endpoint. The parser
                            // is playback-oriented, so ignore it without invalidating
                            // the alternate or its AudioStreaming interface.
                        } else {
                            if is_input || (!is_input && usage == 0) {
                                a.invalid_endpoint_layout = true;
                            }
                            result.warnings.push(format!(
                                "Ignored invalid isochronous endpoint descriptor at byte {offset}"
                            ));
                        }
                    }
                }
            }
            // USB_DT_SS_ENDPOINT_COMPANION (0x30): SuperSpeed burst budget.
            0x30 => {
                if let Some(a) = current.as_mut() {
                    if a.awaiting_ss_companion && a.subclass == 0x02 {
                        match parse_ss_isochronous_companion(a.max_packet_size.unwrap_or(0), d) {
                            Ok((max_burst, mult, bytes_per_interval)) => {
                                a.ss_max_burst = Some(max_burst);
                                a.ss_mult = Some(mult);
                                a.ss_bytes_per_interval = Some(bytes_per_interval);
                                result.warnings.push(format!(
                                    "SuperSpeed endpoint companion interface {} alternate {} maxBurst={} mult={} bytesPerInterval={}",
                                    a.interface_number, a.alternate_setting, max_burst, mult, bytes_per_interval
                                ));
                            }
                            Err(reason) => {
                                a.invalid_endpoint_layout = true;
                                result.warnings.push(format!(
                                    "Invalid SuperSpeed endpoint companion at byte {offset}: {reason}"
                                ));
                            }
                        }
                    }
                    a.awaiting_ss_companion = false;
                }
            }
            _ => {
                if let Some(a) = current.as_mut() {
                    // Companion descriptors must follow their endpoint immediately.
                    a.awaiting_ss_companion = false;
                }
            }
        }
        offset += length;
    }
    finish(current, &mut result);
    if result.formats.is_empty() {
        result.warnings.push("No playback AudioStreaming alternate with an isochronous OUT endpoint was parsed".to_string());
    }
    result
}


/// Selects a descriptor-advertised PCM playback alternate. This is a planning
/// result only: it does not claim the USB interface or submit isochronous URBs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsbAudioStreamPlan {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub max_packet_size: u16,
    pub interval: u8,
    pub synchronization_type: Option<u8>,
    /// USB Audio interface protocol code: 0x00 (UAC1), 0x20 (UAC2), or 0x30 (UAC3).
    pub protocol: u8,
    pub sample_rate: u32,
    pub channels: u8,
    pub subslot_bytes: u8,
    pub bit_resolution: u8,
    pub data_format: UsbAudioDataFormat,
    pub requires_uac2_clock_negotiation: bool,
    pub requires_uac1_sample_rate_control: bool,
    pub feedback_endpoint_address: Option<u8>,
    pub feedback_max_packet_size: Option<u16>,
    pub feedback_interval: Option<u8>,
    /// Asynchronous OUT without an explicit feedback endpoint. Packet timing
    /// uses the negotiated nominal sample rate; no device feedback clock is read.
    pub uses_implicit_feedback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UsbNativeDsdStreamPlan {
    pub interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub max_packet_size: u16,
    pub interval: u8,
    pub synchronization_type: Option<u8>,
    /// USB Audio interface protocol code; Native DSD currently requires UAC3.
    pub protocol: u8,
    pub sample_rate: u32,
    pub dsd_rate: u32,
    pub channels: u8,
    pub subslot_bytes: u8,
    pub bit_resolution: u8,
    pub output_data_format: &'static str,
    pub requires_uac2_clock_negotiation: bool,
    pub requires_uac1_sample_rate_control: bool,
    pub feedback_endpoint_address: Option<u8>,
    pub feedback_max_packet_size: Option<u16>,
    pub feedback_interval: Option<u8>,
    pub uses_implicit_feedback: bool,
    pub rate_authority: &'static str,
    pub parsed_format_count: usize,
    pub warnings: Vec<String>,
}

/// Select the standard UAC3 Type I DSD alternate. UAC3 DSD (bmFormats D5) is
/// distinct from generic RAW_DATA (D6); clock support must still be verified
/// by the UAC3 Clock Source GET_RANGE/SET_CUR/GET_CUR transaction.
pub fn plan_uac3_native_dsd(
    descriptors: &[u8],
    dsd_rate: u32,
    channels: u8,
) -> Result<UsbNativeDsdStreamPlan, String> {
    if dsd_rate == 0 || !dsd_rate.is_multiple_of(64) || channels == 0 || channels > 8 {
        return Err("Invalid Native DSD source rate or channel count".into());
    }
    let parsed = parse_configuration_descriptors(descriptors);
    let parsed_format_count = parsed.formats.len();
    let transport_rate = dsd_rate / 64;
    let mut candidates = parsed.formats.into_iter().filter(|format| {
        format.protocol == 0x30
            && format.dsd_format
            && !format.raw_data
            && format.format_type == Some(1)
            && format.channels == Some(channels)
            && format.subslot_bytes == Some(8)
            && format.bit_resolution == Some(64)
            && format.endpoint_address.is_some()
            && format.max_packet_size.is_some_and(|size| size > 0)
            && format.interval.is_some_and(|interval| interval > 0)
            && (format.sample_rates.is_empty() || format.sample_rates.contains(&transport_rate))
    });
    let format = candidates.next().ok_or_else(|| {
        "No UAC3 Type I DSD alternate with matching channels and 8-byte/64-bit slots was found".to_string()
    })?;
    if format.synchronization_type == Some(1) && format.feedback_endpoint_address.is_none() {
        return Err("Native DSD alternate requires implicit feedback, which is not supported by this USB transport".into());
    }
    Ok(UsbNativeDsdStreamPlan {
        interface_number: format.interface_number,
        alternate_setting: format.alternate_setting,
        endpoint_address: format.endpoint_address.unwrap(),
        max_packet_size: format.max_packet_size.unwrap(),
        interval: format.interval.unwrap(),
        synchronization_type: format.synchronization_type,
        protocol: format.protocol,
        sample_rate: transport_rate,
        dsd_rate,
        channels,
        subslot_bytes: 8,
        bit_resolution: 64,
        output_data_format: "native_dsd",
        requires_uac2_clock_negotiation: true,
        requires_uac1_sample_rate_control: false,
        feedback_endpoint_address: format.feedback_endpoint_address,
        feedback_max_packet_size: format.feedback_max_packet_size,
        feedback_interval: format.feedback_interval,
        uses_implicit_feedback: format.synchronization_type == Some(1)
            && format.feedback_endpoint_address.is_none(),
        rate_authority: "uac3_clock_source",
        parsed_format_count,
        warnings: parsed.warnings,
    })
}

#[cfg(test)]
pub fn plan_pcm_playback(
    descriptors: &[u8],
    sample_rate: u32,
    channels: u8,
    bit_resolution: u8,
) -> Result<UsbAudioStreamPlan, String> {
    plan_pcm_playback_with_format(descriptors, sample_rate, channels, bit_resolution, UsbAudioDataFormat::Pcm)
}

pub fn plan_pcm_playback_with_format(
    descriptors: &[u8],
    sample_rate: u32,
    channels: u8,
    bit_resolution: u8,
    requested_format: UsbAudioDataFormat,
) -> Result<UsbAudioStreamPlan, String> {
    if sample_rate == 0 || channels == 0 || bit_resolution == 0 {
        return Err("Requested PCM parameters must be non-zero".to_string());
    }
    let parsed = parse_configuration_descriptors(descriptors);
    let mut missing_async_feedback = false;
    let mut missing_uac1_rate_control = false;
    for format in parsed.formats {
        let (Some(format_channels), Some(subslot_bytes), Some(bits), Some(endpoint), Some(packet), Some(interval)) = (
            format.channels, format.subslot_bytes, format.bit_resolution,
            format.endpoint_address, format.max_packet_size, format.interval
        ) else { continue };

        let valid_data_layout = match requested_format {
            UsbAudioDataFormat::Pcm => (8..=32).contains(&bits),
            UsbAudioDataFormat::Pcm8 => bits == 8 && subslot_bytes == 1,
            UsbAudioDataFormat::IeeeFloat => bits == 32 && subslot_bytes == 4,
        };
        if format.format_type != Some(1)
            || !format.supported_data_formats.contains(&requested_format)
            || format_channels != channels
            || bits != bit_resolution
            || !valid_data_layout
            || subslot_bytes.saturating_mul(8) < bits
        {
            continue;
        }
        // UAC2 frequency support is determined by the Clock Source GET_RANGE
        // control, not by the UAC1 discrete-rate fields in the AS descriptor.
        // UAC1 can select among multiple/continuous rates only when the
        // endpoint explicitly advertises sampling-frequency control. A
        // single discrete rate is fixed by the descriptor and needs no SET_CUR.
        let uac1_needs_rate_control = format.protocol == 0x00
            && (format.sample_rates.len() > 1 || format.continuous_rate_range.is_some());
        if uac1_needs_rate_control && format.uac1_sampling_frequency_control != Some(true) {
            missing_uac1_rate_control = true;
            continue;
        }
        let rate_supported = format.sample_rates.contains(&sample_rate)
            || format.continuous_rate_range
                .map(|(min, max)| sample_rate >= min && sample_rate <= max)
                .unwrap_or(false)
            || (matches!(format.protocol, 0x20 | 0x30) && format.sample_rates.is_empty()
                && format.continuous_rate_range.is_none());
        if !rate_supported { continue; }
        if !(1..=16).contains(&interval) {
            continue;
        }
        if format.synchronization_type == Some(1) {
            let explicit_feedback = format.feedback_endpoint_address.is_some()
                || format.feedback_max_packet_size.is_some()
                || format.feedback_interval.is_some();
            if explicit_feedback {
                let feedback_is_valid = matches!(
                    (
                        format.feedback_endpoint_address,
                        format.feedback_max_packet_size,
                        format.feedback_interval,
                    ),
                    (Some(address), Some(packet_bytes), Some(feedback_interval))
                        if valid_endpoint_address(address, true)
                            && packet_bytes > 0
                            && packet_bytes & 0xe000 == 0
                            && (if format.protocol == 0x00 { (1..=9).contains(&feedback_interval) } else { (1..=16).contains(&feedback_interval) }) // UAC2/UAC3
                );
                if !feedback_is_valid {
                    missing_async_feedback = true;
                    continue;
                }
            }
            // Explicit feedback is mandatory for asynchronous OUT in this
            // transport; descriptor parsing has already rejected missing or
            // unassociated feedback endpoints.
        }

        return Ok(UsbAudioStreamPlan {
            interface_number: format.interface_number,
            alternate_setting: format.alternate_setting,
            endpoint_address: endpoint,
            max_packet_size: packet,
            interval,
            synchronization_type: format.synchronization_type,
            protocol: format.protocol,
            sample_rate,
            channels,
            subslot_bytes,
            bit_resolution: bits,
            data_format: requested_format,
            // UAC3 uses the same CUR/RANGE request codes as UAC2; topology is
            // resolved by the shared clock parser for protocol 0x30.
            requires_uac2_clock_negotiation: matches!(format.protocol, 0x20 | 0x30),
            requires_uac1_sample_rate_control: format.protocol == 0x00
                && format.uac1_sampling_frequency_control == Some(true),
            feedback_endpoint_address: if format.synchronization_type == Some(1) {
                format.feedback_endpoint_address
            } else {
                None
            },
            feedback_max_packet_size: if format.synchronization_type == Some(1) {
                format.feedback_max_packet_size
            } else {
                None
            },
            feedback_interval: if format.synchronization_type == Some(1) {
                format.feedback_interval
            } else {
                None
            },
            uses_implicit_feedback: format.synchronization_type == Some(1)
                && format.feedback_endpoint_address.is_none(),
        });
    }
    if missing_async_feedback {
        return Err("The matching asynchronous USB Audio OUT endpoint advertises an incomplete or invalid explicit feedback association".into());
    }
    if missing_uac1_rate_control {
        return Err("The UAC1 alternate advertises multiple or continuous sample rates but its class-specific endpoint descriptor does not advertise sampling-frequency control".into());
    }
    Err(format!(
        "No advertised {:?} Type I playback alternate matches {sample_rate} Hz, {channels} channel(s), {bit_resolution}-bit", requested_format
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uac1_stereo_pcm_playback_and_discrete_rates() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0, // AudioControl interface
            9, 4, 2, 1, 1, 1, 2, 0, 0, // AudioStreaming alt 1
            7, 0x24, 1, 1, 1, 1, 0, // AS_GENERAL, stereo
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00, // stereo, 16-bit, 44.1/48 kHz
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0, // Iso OUT
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC1"));
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].channels, Some(2));
        assert_eq!(parsed.formats[0].subslot_bytes, Some(2));
        assert_eq!(parsed.formats[0].bit_resolution, Some(16));
        assert_eq!(parsed.formats[0].sample_rates, vec![44_100, 48_000]);
    }

    #[test]
    fn detects_uac1_endpoint_sampling_frequency_control() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats[0].uac1_sampling_frequency_control, Some(true));
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert!(plan.requires_uac1_sample_rate_control);
    }

    #[test]
    fn rejects_multiple_uac1_rates_without_endpoint_sampling_frequency_control() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            7, 0x25, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        let error = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap_err();
        assert!(error.contains("does not advertise sampling-frequency control"));
    }

    #[test]
    fn allows_fixed_uac1_rate_without_endpoint_clock_control() {
        let descriptors = [
            9, 4, 1, 0, 0, 0, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            11, 0x24, 2, 1, 2, 2, 16, 1, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert!(!plan.requires_uac1_sample_rate_control);
    }

    #[test]
    fn ignores_input_endpoint_and_non_streaming_interfaces() {
        let descriptors = [
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            9, 5, 0x81, 0x01, 0x00, 0x04, 1, 0, 0,
        ];
        assert!(parse_configuration_descriptors(&descriptors).formats.is_empty());
    }

    #[test]
    fn rejects_truncated_descriptors_without_panicking() {
        let parsed = parse_configuration_descriptors(&[9, 4, 1]);
        assert!(parsed.formats.is_empty());
        assert!(!parsed.warnings.is_empty());
    }
    
    #[test]
    fn rejects_async_feedback_with_invalid_service_interval() {
        let mut descriptors = vec![
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            9, 5, 0x81, 0x01, 0x03, 0x00, 1, 1, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let plan = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan.feedback_interval, Some(1));

        // bInterval is reserved when zero for an isochronous endpoint.
        let feedback_descriptor_offset = descriptors
            .windows(9)
            .position(|d| d[0] == 9 && d[1] == 5 && d[2] == 0x81)
            .expect("UAC1 synch endpoint descriptor");
        // bRefresh is the feedback update exponent and must be 1..9.
        descriptors[feedback_descriptor_offset + 7] = 10;
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());

        // bInterval remains the mandatory 1 ms endpoint polling interval.
        descriptors[feedback_descriptor_offset + 7] = 1;
        descriptors[feedback_descriptor_offset + 6] = 0;
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_playback_endpoint_with_invalid_service_interval() {
        let mut descriptors = vec![
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let plan = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan.interval, 1);

        let playback_interval_offset = descriptors
            .windows(9)
            .position(|d| d[0] == 9 && d[1] == 5 && d[2] == 0x01)
            .expect("playback endpoint descriptor")
            + 6;
        descriptors[playback_interval_offset] = 0;
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_uac1_data_endpoint_interval_other_than_one_millisecond() {
        let mut descriptors = vec![
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        let endpoint_interval_offset = descriptors
            .windows(9)
            .position(|d| d[0] == 9 && d[1] == 5 && d[2] == 0x01)
            .expect("UAC1 playback endpoint descriptor")
            + 6;
        descriptors[endpoint_interval_offset] = 2;

        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Ignored invalid isochronous endpoint")));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_overlong_fixed_length_uac1_and_uac2_format_descriptors() {
        let uac1 = vec![
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x09, 0x00, 0x04, 1, 0, 0,
        ];
        let mut overlong_uac1_as_general = uac1.clone();
        overlong_uac1_as_general.splice(25..25, [0]);
        overlong_uac1_as_general[18] = 8;

        let mut overlong_uac2_as_general = uac2_async_feedback_descriptors(0x81);
        overlong_uac2_as_general.splice(34..34, [0]);
        overlong_uac2_as_general[18] = 17;

        let mut overlong_uac2_format_type = uac2_async_feedback_descriptors(0x81);
        overlong_uac2_format_type.splice(40..40, [0]);
        overlong_uac2_format_type[34] = 7;

        for (name, descriptors, expected_warning) in [
            ("UAC1 AS_GENERAL", overlong_uac1_as_general, "UAC1 AS_GENERAL descriptor length"),
            ("UAC2 AS_GENERAL", overlong_uac2_as_general, "UAC2 AS_GENERAL descriptor length"),
            ("UAC2 FORMAT_TYPE", overlong_uac2_format_type, "UAC2 FORMAT_TYPE descriptor length"),
        ] {
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty(), "{name}");
            assert!(
                parsed.warnings.iter().any(|warning| warning.contains(expected_warning)),
                "{name}: {:?}",
                parsed.warnings
            );
            assert!(plan_pcm_playback(&descriptors, 48_000, 2, 16).is_err(), "{name}");
        }
    }

    #[test]
    fn plans_matching_uac1_pcm_alternate() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let plan = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan.interface_number, 2);
        assert_eq!(plan.alternate_setting, 1);
        assert_eq!(plan.endpoint_address, 0x01);
        assert_eq!(plan.sample_rate, 44_100);
        assert!(!plan.requires_uac2_clock_negotiation);
        assert!(plan_pcm_playback(&descriptors, 96_000, 2, 24).is_err());
    }

    #[test]
    fn associates_explicit_feedback_endpoint_with_playback_alternate() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            9, 5, 0x81, 0x01, 0x03, 0x00, 1, 4, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let plan = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan.endpoint_address, 0x01);
        assert_eq!(plan.feedback_endpoint_address, Some(0x81));
        assert_eq!(plan.feedback_max_packet_size, Some(3));
        assert_eq!(plan.feedback_interval, Some(4)); // UAC1 bRefresh, distinct from bInterval=1.
        assert_eq!(plan.synchronization_type, Some(1));
    }

    #[test]
    fn rejects_noncanonical_audio_endpoint_descriptor_lengths() {
        for length in [7usize, 8usize, 10usize] {
            let mut descriptors = vec![
                9, 4, 1, 0, 0, 1, 2, 0, 0,
                9, 4, 2, 1, 1, 1, 2, 0, 0,
                7, 0x24, 1, 1, 1, 1, 0,
                14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            ];
            let mut endpoint = vec![length as u8, 5, 0x01, 0x09, 0x00, 0x04, 1, 0, 0x00];
            endpoint.resize(length, 0);
            descriptors.extend_from_slice(&endpoint);
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty(), "length={length}");
            assert!(parsed.warnings.iter().any(|warning| warning.contains("endpoint descriptor length")));
        }
    }

    #[test]
    fn accepts_uac2_async_feedback_on_different_endpoint_number() {
        // JadeAudio JA11-style alternate: OUT ep 4 + explicit feedback IN ep 5.
        // USB 2.0 prefers the same endpoint number, but many UAC2 DACs use a
        // distinct feedback address in the same alternate setting.
        let descriptors = vec![
            9, 0x04, 2, 1, 2, 0x01, 0x02, 0x20, 0, // AS iface 2 alt 1, 2 endpoints
            16, 0x24, 1, 1, 1, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // AS_GENERAL stereo PCM
            6, 0x24, 2, 1, 0x02, 0x10, // FORMAT_TYPE 2-byte/16-bit
            7, 0x05, 0x04, 0x05, 0xc4, 0x00, 0x01, // OUT ep4 async data
            7, 0x05, 0x85, 0x11, 0x04, 0x00, 0x04, // IN ep5 feedback usage
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(
            parsed.formats.iter().any(|format| {
                format.interface_number == 2
                    && format.alternate_setting == 1
                    && format.endpoint_address == Some(0x04)
                    && format.feedback_endpoint_address == Some(0x85)
                    && format.synchronization_type == Some(1)
            }),
            "expected JA11-style async OUT with feedback on a different endpoint number, got {:?}",
            parsed.formats
        );
        assert!(
            !parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")),
            "unexpected feedback association rejection: {:?}",
            parsed.warnings
        );
    }

    #[test]
    fn rejects_feedback_endpoint_with_nonzero_synchronization_type() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            9, 5, 0x81, 0x05, 0x03, 0x00, 1, 1, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Ignored invalid isochronous endpoint")));
        // The feedback endpoint itself is malformed (nonzero synchronization type),
        // so the parser reports it as ignored in addition to rejecting the association.
    }

    #[test]
    fn ignores_valid_uac1_capture_endpoint_without_rejecting_playback_parser() {
        // A configuration may expose both playback OUT and capture IN
        // AudioStreaming interfaces. The IN data endpoint is not feedback and
        // must not invalidate the playback alternate merely because this
        // parser currently selects playback OUT endpoints.
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 1, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 0, 1, 0,
            14, 0x24, 2, 1, 2, 3, 24, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x02, 0x0d, 0x40, 0x02, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
            9, 4, 2, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 0, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x83, 0x0d, 0xc0, 0x00, 1, 0, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1, "{:?}", parsed.warnings);
        assert_eq!(parsed.formats[0].interface_number, 1);
        assert_eq!(parsed.formats[0].endpoint_address, Some(0x02));
        assert!(
            !parsed.warnings.iter().any(|warning| warning.contains("Ignored invalid isochronous endpoint")),
            "valid UAC1 capture endpoint must not be reported malformed: {:?}",
            parsed.warnings
        );
    }

    #[test]
    fn accepts_synchronous_playback_endpoint() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].synchronization_type, Some(3));
        assert_eq!(parsed.formats[0].feedback_endpoint_address, None);
    }

    #[test]
    fn rejects_feedback_endpoint_not_named_by_bsynchaddress() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x82,
            9, 5, 0x81, 0x01, 0x03, 0x00, 1, 1, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_feedback_endpoint_on_synchronous_or_adaptive_data_endpoint() {
        for attributes in [0x09u8, 0x0d] {
            let descriptors = [
                9, 4, 1, 0, 0, 1, 2, 0, 0,
                9, 4, 2, 1, 2, 1, 2, 0, 0,
                7, 0x24, 1, 1, 1, 1, 0,
                14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
                9, 5, 0x01, attributes, 0x00, 0x04, 1, 0, 0x81,
                9, 5, 0x81, 0x01, 0x03, 0x00, 1, 1, 0,
            ];
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty(), "attributes={attributes:#04x}");
        }
    }

    #[test]
    fn rejects_unreferenced_feedback_endpoint() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x00,
            9, 5, 0x81, 0x01, 0x03, 0x00, 1, 1, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
    }

    #[test]
    fn rejects_legacy_seven_byte_async_endpoint_without_feedback_association() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            7, 5, 0x01, 0x05, 0x00, 0x04, 1,
            7, 5, 0x81, 0x11, 0x03, 0x00, 1,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("UAC1 AudioStreaming endpoint descriptor length")));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_asynchronous_out_with_dangling_bsynchaddress() {
        // bSynchAddress names 0x81 but no feedback endpoint is present — not implicit.
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_uac1_asynchronous_out_without_explicit_feedback() {
        // bSynchAddress=0 does not authorize nominal-rate scheduling.
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x00,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn rejects_uac2_asynchronous_out_without_explicit_feedback() {
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 2, 16,
            7, 5, 0x01, 0x05, 0x00, 0x04, 1,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        assert!(plan_pcm_playback(&descriptors, 48_000, 2, 16).is_err());
    }

    
    fn uac2_async_feedback_descriptors(feedback_address: u8) -> Vec<u8> {
        vec![
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 1, 1, 2, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 2, 16,
            7, 5, 0x01, 0x05, 0x00, 0x04, 1,
            7, 5, feedback_address, 0x11, 0x04, 0x00, 1,
        ]
    }

    #[test]
    fn accepts_uac2_explicit_feedback_with_distinct_endpoint_numbers() {
        // JadeAudio JA11-style: OUT 0x04 with sole feedback IN 0x85 in the same
        // alternate. Prefer same-number pairing when available; otherwise accept
        // the sole opposite-direction feedback endpoint.
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 2, 1, 2, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 3, 24,
            7, 5, 0x04, 0x05, 0xc4, 0x00, 1,
            7, 5, 0x85, 0x11, 0x04, 0x00, 4,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1, "{:?}", parsed.warnings);
        assert_eq!(parsed.formats[0].endpoint_address, Some(0x04));
        assert_eq!(parsed.formats[0].feedback_endpoint_address, Some(0x85));
        assert!(!parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 24).unwrap();
        assert_eq!(plan.feedback_endpoint_address, Some(0x85));
    }

    #[test]
    fn associates_uac2_explicit_feedback_by_endpoint_number() {
        let descriptors = uac2_async_feedback_descriptors(0x81);
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].feedback_endpoint_address, Some(0x81));
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert_eq!(plan.feedback_endpoint_address, Some(0x81));
        assert_eq!(plan.feedback_max_packet_size, Some(4));
        assert_eq!(plan.feedback_interval, Some(1));
        assert!(plan.requires_uac2_clock_negotiation);
    }

    #[test]
    fn accepts_uac2_feedback_with_mismatched_endpoint_number() {
        // OUT 0x01 with sole feedback IN 0x82 is accepted when the alternate
        // contains exactly one opposite-direction feedback endpoint.
        let descriptors = uac2_async_feedback_descriptors(0x82);
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1, "{:?}", parsed.warnings);
        assert_eq!(parsed.formats[0].endpoint_address, Some(0x01));
        assert_eq!(parsed.formats[0].feedback_endpoint_address, Some(0x82));
        assert!(!parsed.warnings.iter().any(|warning| warning.contains("Invalid USB Audio feedback association")));
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert_eq!(plan.feedback_endpoint_address, Some(0x82));
    }

    #[test]
    fn rejects_uac2_duplicate_feedback_candidates_in_one_alternate() {
        let mut descriptors = uac2_async_feedback_descriptors(0x81);
        // The interface now advertises one data endpoint and two feedback endpoints.
        descriptors[9 + 4] = 3;
        descriptors.extend_from_slice(&[7, 5, 0x82, 0x11, 0x04, 0x00, 1]);
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|w| w.contains("Invalid USB Audio feedback association")));
    }

    #[test]
    fn super_speed_companion_replaces_endpoint_packet_budget() {
        // Minimal UAC2 AS alternate with isochronous async OUT + companion.
        let descriptors = [
            9, 4, 1, 1, 1, 1, 2, 0x20, 0, // interface 1 alt 1, 1 endpoint
            16, 0x24, 0x01, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0, // AS_GENERAL PCM
            6, 0x24, 0x02, 1, 3, 24, // Type I 24-bit in 3-byte subslot
            7, 5, 0x01, 0x09, 0x00, 0x04, 1, // isoc OUT adaptive, wMaxPacketSize=1024
            6, 0x30, 0x02, 0x00, 0x00, 0x0c, // companion: 3 packets/burst, 3072 bytes/interval
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1, "{:?}", parsed.warnings);
        assert_eq!(parsed.formats[0].max_packet_size, Some(0x0c00)); // 3072
        assert_eq!(parsed.formats[0].ss_max_burst, Some(2));
        assert_eq!(parsed.formats[0].ss_mult, Some(0));
    }

    #[test]
    fn rejects_super_speed_endpoint_packet_size_above_1024_bytes() {
        let descriptors = [
            9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 3, 24,
            7, 5, 0x01, 0x05, 0x00, 0x08, 1, // 2048-byte SS wMaxPacketSize is invalid
            6, 0x30, 0x02, 0x00, 0x00, 0x0c,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty(), "accepted oversized SuperSpeed endpoint: {:?}", parsed.warnings);
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid SuperSpeed endpoint companion")));
    }

    #[test]
    fn rejects_invalid_super_speed_isochronous_companion_fields() {
        let cases: [(&str, Vec<u8>); 6] = [
            ("bMaxBurst", vec![6, 0x30, 16, 0, 0, 0x0c]),
            ("reserved Mult", vec![6, 0x30, 2, 3, 0, 0x0c]),
            ("reserved attributes", vec![6, 0x30, 2, 4, 0, 0x0c]),
            ("SSP companion", vec![6, 0x30, 2, 0x80, 0, 0x0c]),
            ("zero interval", vec![6, 0x30, 2, 0, 0, 0]),
            ("over capacity", vec![6, 0x30, 2, 0, 1, 0x0c]),
        ];
        for (field, companion) in cases {
            let mut descriptors = vec![
                9, 4, 1, 1, 1, 1, 2, 0x20, 0,
                16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
                6, 0x24, 2, 1, 3, 24,
                7, 5, 0x01, 0x05, 0x00, 0x04, 1,
            ];
            descriptors.extend_from_slice(&companion);
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty(), "accepted invalid {field}: {:?}", parsed.warnings);
            assert!(parsed.warnings.iter().any(|warning| warning.contains("Invalid SuperSpeed endpoint companion")), "missing {field} warning: {:?}", parsed.warnings);
        }
    }

    #[test]
    fn rejects_non_six_byte_super_speed_isochronous_companion() {
        for companion in [vec![5, 0x30, 0, 0, 0], vec![7, 0x30, 0, 0, 0, 4, 0]] {
            let mut descriptors = vec![
                9, 4, 1, 1, 1, 1, 2, 0x20, 0,
                16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
                6, 0x24, 2, 1, 3, 24,
                7, 5, 0x01, 0x05, 0x00, 0x04, 1,
            ];
            descriptors.extend_from_slice(&companion);
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty(), "accepted malformed companion length: {:?}", parsed.warnings);
        }
    }

    #[test]
    fn parses_uac3_as_general_with_cluster_channels() {
        // Cluster HC header: wLength=7, CS_INTERFACE, CLUSTER, id=0x0001, 2 channels.
        let mut descriptors = vec![
            0x07, 0x00, 0x24, 0x47, 0x01, 0x00, 0x02,
        ];
        // AudioControl interface advertises protocol UAC3 for version detection.
        descriptors.extend_from_slice(&[9, 4, 0, 0, 0, 1, 1, 0x30, 0]);
        // Interface 1 alt 1, AudioStreaming, protocol UAC3, 1 endpoint.
        descriptors.extend_from_slice(&[9, 4, 1, 1, 1, 1, 2, 0x30, 0]);
        // AS_GENERAL 23 bytes: PCM bit0, subslot 3, 24-bit, cluster id 1.
        let mut as_general = vec![0u8; 23];
        as_general[0] = 23;
        as_general[1] = 0x24;
        as_general[2] = 0x01; // AS_GENERAL
        as_general[3] = 0x01; // terminal link
        as_general[8] = 0x01; // cluster id lo
        as_general[9] = 0x00; // cluster id hi
        as_general[10] = 0x01; // bmFormats PCM
        as_general[18] = 3; // subslot
        as_general[19] = 24; // bit resolution
        descriptors.extend_from_slice(&as_general);
        // Adaptive isochronous OUT endpoint; this fixture tests format parsing only.
        descriptors.extend_from_slice(&[7, 5, 0x01, 0x09, 0x00, 0x04, 1]);
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC3"), "{:?}", parsed.warnings);
        assert_eq!(parsed.formats.len(), 1, "{:?}", parsed.warnings);
        let format = &parsed.formats[0];
        assert_eq!(format.protocol, 0x30);
        assert_eq!(format.channels, Some(2));
        assert_eq!(format.subslot_bytes, Some(3));
        assert_eq!(format.bit_resolution, Some(24));
        assert_eq!(format.format_type, Some(1));
        assert!(format.supported_data_formats.contains(&UsbAudioDataFormat::Pcm));
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 24).expect("UAC3 plan");
        assert_eq!(plan.interface_number, 1);
        assert_eq!(plan.protocol, 0x30);
        // Without a resolvable Clock Source path, planning still accepts the
        // host rate; negotiation is required only when topology resolves.
        assert!(plan.requires_uac2_clock_negotiation);
    }

    #[test]
    fn detects_uac3_generic_raw_data_bit_without_claiming_native_dsd() {
        let descriptors = [
            9, 4, 1, 1, 1, 1, 2, 0x30, 0,
            23, 0x24, 1, 1, 0, 0, 0, 0, 1, 0,
            0x40, 0, 0, 0, 0, 0, 0, 0, 8, 64, 0, 0, 0,
            7, 5, 0x01, 0x09, 0x00, 0x02, 1,
            7, 0, 0x24, 0x47, 1, 0, 2,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert!(parsed.formats[0].raw_data);
        assert!(!parsed.formats[0].dsd_format);
        assert!(plan_uac3_native_dsd(&descriptors, 2_822_400, 2).is_err());
    }

    #[test]
    fn plans_native_dsd_only_from_uac3_dsd_format_bit_not_raw_data() {
        let dsd_descriptors = [
            9, 4, 1, 1, 1, 1, 2, 0x30, 0,
            23, 0x24, 1, 1, 0, 0, 0, 0, 1, 0,
            0x20, 0, 0, 0, 0, 0, 0, 0, 8, 64, 0, 0, 0,
            7, 5, 0x01, 0x09, 0x00, 0x02, 1,
            7, 0, 0x24, 0x47, 1, 0, 2,
        ];
        let plan = plan_uac3_native_dsd(&dsd_descriptors, 2_822_400, 2).unwrap();
        assert_eq!(plan.sample_rate, 44_100);
        assert_eq!(plan.subslot_bytes, 8);
        assert_eq!(plan.bit_resolution, 64);
        assert_eq!(plan.output_data_format, "native_dsd");
        assert!(plan.requires_uac2_clock_negotiation);

        let mut implicit_feedback_descriptors = dsd_descriptors;
        implicit_feedback_descriptors[35] = 0x05;
        assert!(plan_uac3_native_dsd(&implicit_feedback_descriptors, 2_822_400, 2).is_err());

        let mut raw_data_descriptors = dsd_descriptors;
        raw_data_descriptors[19] = 0x40;
        assert!(plan_uac3_native_dsd(&raw_data_descriptors, 2_822_400, 2).is_err());
    }

    #[test]
    fn plans_uac2_pcm_and_defers_rate_validation_to_clock_source() {
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0, // UAC2 AudioControl
            8, 0x24, 0x0A, 7, 0x03, 0x02, 0, 0, // Clock Source 7
            17, 0x24, 0x02, 1, 0x01, 0x01, 0, 7, 2, 3, 0, 0, 0, 0, 0, 0, 0, // USB Streaming Input Terminal
            9, 4, 1, 1, 1, 1, 2, 0x20, 0, // UAC2 AudioStreaming alt 1
            16, 0x24, 0x01, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0, // AS_GENERAL
            6, 0x24, 0x02, 1, 4, 24, // Type I, 4-byte subslot, 24 valid bits
            7, 5, 0x01, 0x09, 0x00, 0x14, 1, // Adaptive isochronous OUT
        ];
        let plan = plan_pcm_playback(&descriptors, 48_000, 2, 24).unwrap();
        assert_eq!(plan.interface_number, 1);
        assert_eq!(plan.channels, 2);
        assert_eq!(plan.subslot_bytes, 4);
        assert_eq!(plan.bit_resolution, 24);
        assert!(plan.requires_uac2_clock_negotiation);
    }

    #[test]
    fn identifies_and_plans_uac1_ieee_float_separately_from_pcm() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 3, 0, // wFormatTag = IEEE_FLOAT
            14, 0x24, 2, 1, 2, 4, 32, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00, // Sampling-frequency control is advertised
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats[0].data_format, Some(UsbAudioDataFormat::IeeeFloat));
        let plan = plan_pcm_playback_with_format(
            &descriptors, 48_000, 2, 32, UsbAudioDataFormat::IeeeFloat
        ).unwrap();
        assert_eq!(plan.data_format, UsbAudioDataFormat::IeeeFloat);
        assert!(plan_pcm_playback(&descriptors, 48_000, 2, 32).is_err());
    }

    #[test]
    fn identifies_and_plans_uac2_ieee_float_from_bm_formats() {
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 4, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 4, 32,
            7, 5, 0x01, 0x09, 0x00, 0x14, 1,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats[0].data_format, Some(UsbAudioDataFormat::IeeeFloat));
        let plan = plan_pcm_playback_with_format(
            &descriptors, 48_000, 2, 32, UsbAudioDataFormat::IeeeFloat
        ).unwrap();
        assert!(plan.requires_uac2_clock_negotiation);
        assert_eq!(plan.data_format, UsbAudioDataFormat::IeeeFloat);
    }

    #[test]
    fn rejects_invalid_pcm8_and_ieee_float_container_layouts() {
        let pcm8_wrong_subslot = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 2, 0,
            14, 0x24, 2, 1, 2, 4, 8, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        assert!(plan_pcm_playback_with_format(
            &pcm8_wrong_subslot, 48_000, 2, 8, UsbAudioDataFormat::Pcm8
        ).is_err());

        let float_wrong_width = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 3, 0,
            14, 0x24, 2, 1, 2, 3, 24, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        assert!(plan_pcm_playback_with_format(
            &float_wrong_width, 48_000, 2, 24, UsbAudioDataFormat::IeeeFloat
        ).is_err());
    }

    #[test]
    fn detects_uac2_raw_data_without_misclassifying_it_as_pcm() {
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 0, 0, 0, 0x80, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 4, 32,
            7, 5, 0x01, 0x09, 0x00, 0x02, 1,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert!(parsed.formats[0].raw_data);
        assert!(parsed.formats[0].supported_data_formats.is_empty());
        assert_eq!(parsed.formats[0].format_type, Some(1));
    }

    #[test]
    fn detects_uac3_dsd_format_bit_separately_from_raw_data() {
        let descriptors = [
            9, 4, 1, 1, 1, 1, 2, 0x30, 0,
            23, 0x24, 1, 1, 0, 0, 0, 0, 1, 0,
            0x20, 0, 0, 0, 0, 0, 0, 0, 8, 64, 0, 0, 0,
            7, 5, 0x01, 0x09, 0x00, 0x02, 1,
            7, 0, 0x24, 0x47, 1, 0, 2,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        let format = &parsed.formats[0];
        assert_eq!(format.protocol, 0x30);
        assert!(format.dsd_format);
        assert!(!format.raw_data);
        assert_eq!(format.channels, Some(2));
        assert_eq!(format.format_type, Some(1));
        assert_eq!(format.subslot_bytes, Some(8));
        assert_eq!(format.bit_resolution, Some(64));
    }

    #[test]
    fn supports_multiple_uac2_bm_formats_bits() {
        let descriptors = [
            9, 4, 0, 0, 0, 1, 1, 0x20, 0,
            9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 0, 1, 5, 0, 0, 0, 2, 3, 0, 0, 0, 0,
            6, 0x24, 2, 1, 4, 32,
            7, 5, 0x01, 0x09, 0x00, 0x14, 1,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats[0].data_format, None);
        assert_eq!(
            parsed.formats[0].supported_data_formats,
            vec![UsbAudioDataFormat::Pcm, UsbAudioDataFormat::IeeeFloat]
        );
        assert!(plan_pcm_playback_with_format(
            &descriptors, 48_000, 2, 32, UsbAudioDataFormat::IeeeFloat
        ).is_ok());
        assert!(plan_pcm_playback_with_format(
            &descriptors, 48_000, 2, 32, UsbAudioDataFormat::Pcm
        ).is_ok());
        assert!(plan_pcm_playback_with_format(
            &descriptors, 48_000, 2, 32, UsbAudioDataFormat::Pcm8
        ).is_err());
    }

    #[test]
    fn preserves_high_speed_packet_multiplier_bits() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 2, 0x20, 0,
            9, 4, 2, 1, 1, 1, 2, 0x20, 0,
            16, 0x24, 1, 1, 1, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0,
            6, 0x24, 2, 1, 4, 24,
            7, 5, 0x01, 0x09, 0x00, 0x14, 1,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].max_packet_size, Some(0x1400));
    }

    #[test]
    fn rejects_endpoint_zero_and_reserved_endpoint_address_bits() {
        let prefix = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
        ];
        for address in [0x00, 0x10, 0x70] {
            let mut descriptors = prefix.to_vec();
            descriptors.extend_from_slice(&[9, 5, address, 0x01, 0x00, 0x04, 1, 0, 0]);
            assert!(parse_configuration_descriptors(&descriptors).formats.is_empty());
        }
    }

    #[test]
    fn ignores_feedback_endpoint_with_reserved_address_or_packet_bits() {
        let mut descriptors = vec![
            9, 4, 1, 0, 0, 1, 2, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            9, 5, 0x91, 0x01, 0x03, 0x00, 1, 1, 0,
        ];
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());

        let feedback_offset = descriptors.len() - 9;
        descriptors[feedback_offset + 2] = 0x81;
        descriptors[feedback_offset + 4] = 0x03;
        descriptors[feedback_offset + 5] = 0x20;
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }

    #[test]
    fn malformed_interface_descriptor_terminates_previous_alternate_context() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            4, 4, 3, 0,
            9, 5, 0x02, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].endpoint_address, Some(0x01));
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Truncated interface descriptor")));
    }


    #[test]
    fn rejects_uac1_discrete_rate_list_with_truncated_or_extra_bytes() {
        let prefix = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
        ];
        for format_descriptor in [
            vec![11, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00],
            vec![17, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00, 0, 0, 0],
        ] {
            let mut descriptors = prefix.to_vec();
            descriptors.extend_from_slice(&format_descriptor);
            descriptors.extend_from_slice(&[9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0]);
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty());
            assert!(parsed.warnings.iter().any(|warning| warning.contains("UAC1 FORMAT_TYPE_I length")));
        }
    }


    #[test]
    fn parses_and_plans_uac1_continuous_sample_rate_range() {
        // Continuous range 44.1 kHz .. 96 kHz with endpoint sampling-frequency control.
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 0, 0x44, 0xac, 0x00, 0x00, 0x77, 0x01,
            9, 5, 0x01, 0x0d, 0xc0, 0x03, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.formats.len(), 1);
        assert_eq!(parsed.formats[0].continuous_rate_range, Some((44_100, 96_000)));
        assert!(parsed.formats[0].sample_rates.is_empty());
        assert_eq!(parsed.formats[0].uac1_sampling_frequency_control, Some(true));

        let plan_48 = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert_eq!(plan_48.sample_rate, 48_000);
        assert!(plan_48.requires_uac1_sample_rate_control);

        let plan_min = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan_min.sample_rate, 44_100);

        let plan_max = plan_pcm_playback(&descriptors, 96_000, 2, 16).unwrap();
        assert_eq!(plan_max.sample_rate, 96_000);
    }

    #[test]
    fn rejects_uac1_continuous_rate_outside_advertised_range() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 0, 0x44, 0xac, 0x00, 0x00, 0x77, 0x01,
            9, 5, 0x01, 0x0d, 0xc0, 0x03, 1, 0, 0,
            7, 0x25, 0x01, 0x01, 0x00, 0x00, 0x00,
        ];
        assert!(plan_pcm_playback(&descriptors, 32_000, 2, 16).is_err());
        assert!(plan_pcm_playback(&descriptors, 192_000, 2, 16).is_err());
    }

    #[test]
    fn rejects_uac1_continuous_range_without_endpoint_sampling_frequency_control() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 0, 0x44, 0xac, 0x00, 0x00, 0x77, 0x01,
            9, 5, 0x01, 0x0d, 0xc0, 0x03, 1, 0, 0,
            7, 0x25, 0x01, 0x00, 0x00, 0x00, 0x00,
        ];
        let error = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap_err();
        assert!(error.contains("does not advertise sampling-frequency control"));
    }

    #[test]
    fn rejects_invalid_uac1_continuous_sample_rate_range() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 0, 0x80, 0xbb, 0x00, 0x44, 0xac, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("continuous sample-rate range")));
    }

    #[test]
    fn rejects_interface_endpoint_count_mismatch() {
        let mut descriptors = vec![
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x05, 0x00, 0x04, 1, 0, 0x81,
            9, 5, 0x81, 0x01, 0x03, 0x00, 1, 1, 0,
        ];
        assert_eq!(parse_configuration_descriptors(&descriptors).formats.len(), 1);

        // The interface advertises one endpoint while two descriptors are present.
        descriptors[13] = 1;
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
    }

    #[test]
    fn rejects_multiple_playback_endpoints_in_one_alternate() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 2, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            9, 5, 0x02, 0x0d, 0x00, 0x04, 1, 0, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Multiple playback")));
    }

    #[test]
    fn rejects_truncated_endpoint_descriptor_inside_streaming_alternate() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            6, 5, 0x01, 0x01, 0x00, 0x04,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Truncated endpoint")));
    }

    #[test]
    fn rejects_truncated_uac2_audio_streaming_format_descriptors() {
        let cases = [
            vec![12, 0x24, 0x01, 1, 0, 1, 1, 0, 0, 0, 2, 3],
            vec![5, 0x24, 0x02, 1, 4],
        ];
        for malformed in cases {
            let mut descriptors = vec![
                9, 4, 0, 0, 0, 1, 1, 0x20, 0,
                9, 4, 1, 1, 1, 1, 2, 0x20, 0,
            ];
            descriptors.extend_from_slice(&malformed);
            descriptors.extend_from_slice(&[7, 5, 0x01, 0x09, 0x00, 0x14, 1]);
            let parsed = parse_configuration_descriptors(&descriptors);
            assert!(parsed.formats.is_empty());
            assert!(!parsed.warnings.is_empty());
        }
    }

    #[test]
    fn descriptor_parser_never_panics_for_every_prefix_of_valid_uac1_and_uac2_blobs() {
        let fixtures: [&[u8]; 2] = [
            &[
                9, 4, 1, 0, 0, 1, 1, 0, 0,
                9, 4, 2, 1, 1, 1, 2, 0, 0,
                7, 0x24, 1, 1, 1, 1, 0,
                14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0, 0x80, 0xbb, 0,
                9, 5, 0x01, 0x0d, 0, 4, 1, 0, 0,
            ],
            &[
                9, 4, 0, 0, 0, 1, 1, 0x20, 0,
                9, 4, 1, 1, 1, 1, 2, 0x20, 0,
                16, 0x24, 1, 1, 0, 1, 1, 0, 0, 0, 2, 3, 0, 0, 0, 0,
                6, 0x24, 2, 1, 4, 24,
                7, 5, 0x01, 0x09, 0, 0x14, 1,
            ],
        ];

        for fixture in fixtures {
            for end in 0..=fixture.len() {
                let result = std::panic::catch_unwind(|| parse_configuration_descriptors(&fixture[..end]));
                assert!(result.is_ok(), "parser panicked for descriptor prefix ending at {end}");
            }
        }
    }

    #[test]
    fn descriptor_parser_never_panics_when_descriptor_lengths_are_corrupted() {
        let fixture = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0, 0x80, 0xbb, 0,
            9, 5, 0x01, 0x0d, 0, 4, 1, 0, 0,
        ];

        for offset in (0..fixture.len()).step_by(1) {
            for invalid_length in [0u8, 1, 2, 255] {
                let mut corrupted = fixture;
                corrupted[offset] = invalid_length;
                let result = std::panic::catch_unwind(|| parse_configuration_descriptors(&corrupted));
                assert!(result.is_ok(), "parser panicked at byte {offset} with length {invalid_length}");
            }
        }
    }

    #[test]
    fn descriptor_parser_never_panics_on_deterministic_malformed_byte_sequences() {
        let mut state = 0x6d2b_79f5u32;
        for length in 0..=256usize {
            let mut bytes = Vec::with_capacity(length);
            for _ in 0..length {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                bytes.push((state >> 24) as u8);
            }
            let result = std::panic::catch_unwind(|| parse_configuration_descriptors(&bytes));
            assert!(result.is_ok(), "parser panicked for deterministic malformed input of {length} bytes");
        }
    }


    #[test]
    fn rejects_truncated_uac1_class_specific_endpoint_descriptor() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0x00, 0x80, 0xbb, 0x00,
            9, 5, 0x01, 0x0d, 0x00, 0x04, 1, 0, 0,
            6, 0x25, 0x01, 0x01, 0x00, 0x00,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning| warning.contains("Truncated UAC1 class-specific endpoint descriptor")));
        assert!(plan_pcm_playback(&descriptors, 48_000, 2, 16).is_err());
    }

    #[test]
    fn rejects_oversized_uac1_class_specific_endpoint_descriptor() {
        let descriptors = [
            9, 4, 1, 0, 0, 1, 1, 0, 0,
            9, 4, 2, 1, 1, 1, 2, 0, 0,
            7, 0x24, 1, 1, 1, 1, 0,
            14, 0x24, 2, 1, 2, 2, 16, 2, 0x44, 0xac, 0, 0x80, 0xbb, 0,
            9, 5, 0x01, 0x0d, 0, 4, 1, 0, 0,
            8, 0x25, 0x01, 0x01, 0, 0, 0, 0,
        ];
        let parsed = parse_configuration_descriptors(&descriptors);
        assert!(parsed.formats.is_empty());
        assert!(parsed.warnings.iter().any(|warning|
            warning.contains("Invalid UAC1 class-specific endpoint descriptor length")
        ));
        assert!(plan_pcm_playback(&descriptors, 44_100, 2, 16).is_err());
    }


    #[test]
    fn parses_and_plans_the_captured_physical_uac1_dac_descriptor() {
        let hex = include_str!("../tests/fixtures/uac1_dac_001f_0b23.hex");
        let compact: String = hex.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| line.chars().filter(|character| character.is_ascii_hexdigit()))
            .collect();
        assert_eq!(compact.len(), 590, "captured descriptor must remain byte-exact");
        let descriptors: Vec<u8> = compact
            .as_bytes()
            .as_chunks::<2>().0.iter()
            .map(|pair| {
                u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII hex"), 16)
                    .expect("valid descriptor hex")
            })
            .collect();

        assert_eq!(descriptors.len(), 295);
        assert_eq!(u16::from_le_bytes([descriptors[8], descriptors[9]]), 0x001f);
        assert_eq!(u16::from_le_bytes([descriptors[10], descriptors[11]]), 0x0b23);
        assert_eq!(u16::from_le_bytes([descriptors[2], descriptors[3]]), 0x0200);
        assert_eq!(u16::from_le_bytes([descriptors[20], descriptors[21]]), 277);

        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC1"));
        assert!(
            parsed.warnings.is_empty(),
            "captured descriptor should parse without warnings: {:?}",
            parsed.warnings
        );

        let format_24 = parsed.formats.iter().find(|format| {
            format.interface_number == 1 && format.alternate_setting == 1
        }).expect("24-bit playback alternate");
        assert_eq!(format_24.channels, Some(2));
        assert_eq!(format_24.subslot_bytes, Some(3));
        assert_eq!(format_24.bit_resolution, Some(24));
        assert_eq!(format_24.sample_rates, vec![44_100, 48_000]);
        assert_eq!(format_24.endpoint_address, Some(0x02));
        assert_eq!(format_24.max_packet_size, Some(576));
        assert_eq!(format_24.interval, Some(1));
        assert_eq!(format_24.synchronization_type, Some(3));
        assert_eq!(format_24.feedback_endpoint_address, None);

        let format_16 = parsed.formats.iter().find(|format| {
            format.interface_number == 1 && format.alternate_setting == 2
        }).expect("16-bit playback alternate");
        assert_eq!(format_16.channels, Some(2));
        assert_eq!(format_16.subslot_bytes, Some(2));
        assert_eq!(format_16.bit_resolution, Some(16));
        assert_eq!(format_16.sample_rates, vec![44_100, 48_000]);
        assert_eq!(format_16.endpoint_address, Some(0x02));
        assert_eq!(format_16.max_packet_size, Some(384));
        assert_eq!(format_16.interval, Some(1));
        assert_eq!(format_16.synchronization_type, Some(3));
        assert_eq!(format_16.feedback_endpoint_address, None);

        let plan_16 = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan_16.interface_number, 1);
        assert_eq!(plan_16.alternate_setting, 2);
        assert_eq!(plan_16.endpoint_address, 0x02);
        assert_eq!(plan_16.max_packet_size, 384);
        assert_eq!(plan_16.sample_rate, 44_100);
        assert_eq!(plan_16.synchronization_type, Some(3));
        assert_eq!(plan_16.feedback_endpoint_address, None);
        assert!(!plan_16.requires_uac2_clock_negotiation);
        assert!(plan_16.requires_uac1_sample_rate_control);

        let plan_24_441 = plan_pcm_playback(&descriptors, 44_100, 2, 24).unwrap();
        assert_eq!(plan_24_441.alternate_setting, 1);
        assert_eq!(plan_24_441.sample_rate, 44_100);
        assert_eq!(plan_24_441.endpoint_address, 0x02);
        assert_eq!(plan_24_441.max_packet_size, 576);
        assert_eq!(plan_24_441.synchronization_type, Some(3));
        assert_eq!(plan_24_441.feedback_endpoint_address, None);
        assert!(plan_24_441.requires_uac1_sample_rate_control);

        let plan_16_48 = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert_eq!(plan_16_48.alternate_setting, 2);
        assert_eq!(plan_16_48.sample_rate, 48_000);
        assert_eq!(plan_16_48.endpoint_address, 0x02);
        assert_eq!(plan_16_48.max_packet_size, 384);
        assert_eq!(plan_16_48.synchronization_type, Some(3));
        assert_eq!(plan_16_48.feedback_endpoint_address, None);
        assert!(plan_16_48.requires_uac1_sample_rate_control);

        let plan_24_44100 = plan_pcm_playback(&descriptors, 44_100, 2, 24).unwrap();
        assert_eq!(plan_24_44100.interface_number, 1);
        assert_eq!(plan_24_44100.alternate_setting, 1);
        assert_eq!(plan_24_44100.endpoint_address, 0x02);
        assert_eq!(plan_24_44100.max_packet_size, 576);
        assert_eq!(plan_24_44100.sample_rate, 44_100);
        assert_eq!(plan_24_44100.synchronization_type, Some(3));
        assert_eq!(plan_24_44100.feedback_endpoint_address, None);

        let plan_24 = plan_pcm_playback(&descriptors, 48_000, 2, 24).unwrap();
        assert_eq!(plan_24.interface_number, 1);
        assert_eq!(plan_24.alternate_setting, 1);
        assert_eq!(plan_24.endpoint_address, 0x02);
        assert_eq!(plan_24.max_packet_size, 576);
        assert_eq!(plan_24.sample_rate, 48_000);
        assert_eq!(plan_24.synchronization_type, Some(3));
        assert_eq!(plan_24.feedback_endpoint_address, None);
        assert!(!plan_24.requires_uac2_clock_negotiation);
        assert!(plan_24.requires_uac1_sample_rate_control);

        // The DAC advertises only 44.1/48 kHz. High-rate sources must be
        // resampled before transport planning, never sent as 96/192 kHz.
        assert!(plan_pcm_playback(&descriptors, 96_000, 2, 24).is_err());
        assert!(plan_pcm_playback(&descriptors, 192_000, 2, 24).is_err());
    }


    #[test]
    fn parses_and_plans_the_captured_physical_ab13x_uac1_descriptor() {
        let hex = include_str!("../tests/fixtures/uac1_dac_001f_0b21.hex");
        let compact: String = hex.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| line.chars().filter(|character| character.is_ascii_hexdigit()))
            .collect();
        assert_eq!(compact.len(), 478, "AB13X descriptor must remain byte-exact");
        let descriptors: Vec<u8> = compact
            .as_bytes()
            .as_chunks::<2>().0.iter()
            .map(|pair| {
                u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII hex"), 16)
                    .expect("valid descriptor hex")
            })
            .collect();

        assert_eq!(descriptors.len(), 239);
        assert_eq!(u16::from_le_bytes([descriptors[8], descriptors[9]]), 0x001f);
        assert_eq!(u16::from_le_bytes([descriptors[10], descriptors[11]]), 0x0b21);
        assert_eq!(u16::from_le_bytes([descriptors[2], descriptors[3]]), 0x0200);
        assert_eq!(u16::from_le_bytes([descriptors[20], descriptors[21]]), 221);

        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC1"));
        assert!(
            parsed.warnings.is_empty(),
            "captured AB13X descriptor should parse without warnings: {:?}",
            parsed.warnings
        );

        let playback = parsed.formats.iter().find(|format| {
            format.interface_number == 1 && format.alternate_setting == 1
        }).expect("AB13X playback alternate");
        assert_eq!(playback.protocol, 0x00);
        assert_eq!(playback.channels, Some(2));
        assert_eq!(playback.subslot_bytes, Some(2));
        assert_eq!(playback.bit_resolution, Some(16));
        assert_eq!(playback.sample_rates, vec![44_100, 48_000]);
        assert_eq!(playback.endpoint_address, Some(0x03));
        assert_eq!(playback.max_packet_size, Some(384));
        assert_eq!(playback.interval, Some(1));
        assert_eq!(playback.synchronization_type, Some(2));
        assert_eq!(playback.uac1_sampling_frequency_control, Some(true));
        assert_eq!(playback.feedback_endpoint_address, None);

        // The parser is playback-oriented: the raw capture endpoint 0x83 is
        // present in the fixture, but must not appear as a playback format.
        assert!(descriptors.windows(7).any(|window| {
            window[1] == 0x05 && window[2] == 0x83
        }));
        assert!(parsed.formats.iter().all(|format| format.endpoint_address != Some(0x83)));

        let plan_441 = plan_pcm_playback(&descriptors, 44_100, 2, 16).unwrap();
        assert_eq!(plan_441.interface_number, 1);
        assert_eq!(plan_441.alternate_setting, 1);
        assert_eq!(plan_441.endpoint_address, 0x03);
        assert_eq!(plan_441.max_packet_size, 384);
        assert_eq!(plan_441.sample_rate, 44_100);
        assert_eq!(plan_441.synchronization_type, Some(2));
        assert!(plan_441.requires_uac1_sample_rate_control);

        let plan_48 = plan_pcm_playback(&descriptors, 48_000, 2, 16).unwrap();
        assert_eq!(plan_48.endpoint_address, 0x03);
        assert_eq!(plan_48.sample_rate, 48_000);
        assert!(plan_48.requires_uac1_sample_rate_control);

        // This captured descriptor advertises a 2-byte/16-bit subslot only.
        assert!(plan_pcm_playback(&descriptors, 48_000, 2, 24).is_err());
    }

}
