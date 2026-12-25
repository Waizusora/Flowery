//! Versioned Kotlin-to-JNI metadata contract for UAC2 Native DSD.
//!
//! This module validates the shape and internal arithmetic of metadata only.
//! It does not validate descriptors, authorize a device profile, or enable USB
//! transfers; those checks belong to the subsequent integration stages.

use serde::Deserialize;
use crate::usb_uac2::{Uac2MultiplierStep, Uac2SelectorStep};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Uac2NativeDsdMetadata {
    pub schema_version: u8,
    pub vendor_id: u16,
    pub product_id: u16,
    pub control_interface_number: u8,
    pub streaming_interface_number: u8,
    pub alternate_setting: u8,
    pub endpoint_address: u8,
    pub max_packet_size: u16,
    pub interval: u8,
    pub synchronization_type: u8,
    pub feedback_endpoint_address: Option<u8>,
    pub channels: u8,
    pub subslot_bytes: u8,
    pub bit_resolution: u8,
    pub packing: String,
    pub bit_order: String,
    pub clock_divisor: u8,
    pub dsd_rate: u32,
    pub transport_rate: u32,
    pub clock_source_entity_id: u8,
    pub clock_source_controls: u8,
    pub clock_path_entities: Vec<u8>,
    pub clock_selector_steps: Vec<Uac2SelectorStep>,
    pub clock_multiplier_steps: Vec<Uac2MultiplierStep>,
}

impl Uac2NativeDsdMetadata {
    pub(crate) fn validate(self) -> Result<Self, String> {
        if self.schema_version != 2 { return Err("Unsupported UAC2 Native DSD metadata schema version".into()); }
        if self.vendor_id == 0 || self.product_id == 0 { return Err("UAC2 metadata requires non-zero VID/PID".into()); }
        if self.control_interface_number == self.streaming_interface_number { return Err("UAC2 control and streaming interfaces must be distinct".into()); }
        if self.endpoint_address & 0x80 != 0 || self.endpoint_address & 0x0f == 0 { return Err("UAC2 data endpoint must be a non-zero OUT endpoint".into()); }
        if self.max_packet_size == 0 || !(1..=16).contains(&self.interval) { return Err("Invalid UAC2 endpoint packet size or interval".into()); }
        if !(1..=8).contains(&self.channels) || !(1..=8).contains(&self.subslot_bytes) || self.bit_resolution == 0 || u16::from(self.bit_resolution) > u16::from(self.subslot_bytes) * 8 { return Err("Invalid UAC2 channel, subslot, or bit-resolution tuple".into()); }
        let word_bytes = match self.packing.as_str() { "ByteInterleaved" => 1, "Word16Le" => 2, "Word32Le" | "Word32Be" => 4, _ => return Err("Unsupported UAC2 Native DSD packing identifier".into()) };
        if usize::from(self.subslot_bytes) % word_bytes != 0 { return Err("UAC2 subslot size is incompatible with packing word size".into()); }
        if !matches!(self.bit_order.as_str(), "MostSignificantBitFirst" | "LeastSignificantBitFirst") { return Err("Unsupported UAC2 Native DSD bit-order identifier".into()); }
        if self.clock_divisor == 0 || self.dsd_rate == 0 || self.transport_rate == 0 || !self.dsd_rate.is_multiple_of(u32::from(self.clock_divisor)) || self.dsd_rate / u32::from(self.clock_divisor) != self.transport_rate { return Err("UAC2 DSD and transport rates do not match the declared clock divisor".into()); }
        if self.clock_source_entity_id == 0 || !matches!(self.clock_source_controls & 0x03, 1 | 3) { return Err("UAC2 Clock Source frequency control is absent or has an invalid entity ID".into()); }
        if self.clock_path_entities.is_empty() || self.clock_path_entities.len() > 16 || self.clock_path_entities.last() != Some(&self.clock_source_entity_id) || self.clock_path_entities.contains(&0) { return Err("UAC2 clock path is empty, oversized, or does not terminate at its Clock Source".into()); }
        let mut unique = self.clock_path_entities.clone(); unique.sort_unstable(); unique.dedup();
        if unique.len() != self.clock_path_entities.len() { return Err("UAC2 clock path contains duplicate entity IDs".into()); }
        if self.synchronization_type > 3 { return Err("Invalid UAC2 endpoint synchronization type".into()); }
        match self.feedback_endpoint_address {
            Some(address) if address & 0x80 != 0 && address & 0x0f != 0 => {},
            Some(_) => return Err("UAC2 feedback endpoint must be a non-zero IN endpoint".into()),
            None if self.synchronization_type == 1 => return Err("Implicit-feedback UAC2 endpoint requires a feedback association".into()),
            None => {},
        }
        Ok(self)
    }
}

pub(crate) fn validate_json(json: &str) -> Result<Uac2NativeDsdMetadata, String> {
    if json.len() > 16 * 1024 { return Err("UAC2 metadata JSON exceeds the 16 KiB contract limit".into()); }
    let metadata: Uac2NativeDsdMetadata = serde_json::from_str(json).map_err(|error| format!("Invalid UAC2 metadata JSON: {error}"))?;
    metadata.validate()
}



/// Construct the versioned candidate contract exclusively from a resolved profile,
/// the matching parsed alternate, and a descriptor-derived clock path.
pub(crate) fn candidate_json(
    plan: &crate::dsd_uac2_profiles::Uac2NativeDsdPlan,
    format: &crate::usb_audio::UsbAudioFormat,
    clock: &crate::usb_uac2::Uac2ClockInfo,
) -> Result<String, String> {
    let profile = plan.profile;
    if format.protocol != 0x20 || !format.raw_data || format.dsd_format || format.format_type != Some(1)
        || format.interface_number != profile.interface_number
        || format.alternate_setting != profile.alternate_setting
        || format.endpoint_address != Some(plan.endpoint_address)
        || format.channels != Some(profile.channels)
        || format.subslot_bytes != Some(profile.subslot_bytes)
        || format.bit_resolution != Some(profile.bit_resolution)
        || clock.streaming_interface_number != profile.interface_number
    {
        return Err("UAC2 profile candidate does not match its parsed descriptor alternate".into());
    }
    let path = clock.clock_paths.first()
        .ok_or_else(|| "UAC2 profile candidate has no descriptor-derived Clock Source path".to_string())?;
    let packing = match profile.packing {
        crate::dsd_uac2_profiles::Uac2DsdPacking::ByteInterleaved => "ByteInterleaved",
        crate::dsd_uac2_profiles::Uac2DsdPacking::Word16Le => "Word16Le",
        crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Le => "Word32Le",
        crate::dsd_uac2_profiles::Uac2DsdPacking::Word32Be => "Word32Be",
    };
    let bit_order = match profile.bit_order {
        crate::dsd_uac2_profiles::Uac2DsdBitOrder::MostSignificantBitFirst => "MostSignificantBitFirst",
        crate::dsd_uac2_profiles::Uac2DsdBitOrder::LeastSignificantBitFirst => "LeastSignificantBitFirst",
    };
    let metadata = serde_json::json!({
        "schema_version": 2,
        "vendor_id": profile.vendor_id,
        "product_id": profile.product_id,
        "control_interface_number": clock.control_interface_number,
        "streaming_interface_number": profile.interface_number,
        "alternate_setting": profile.alternate_setting,
        "endpoint_address": plan.endpoint_address,
        "max_packet_size": format.max_packet_size.ok_or("UAC2 alternate has no max packet size")?,
        "interval": format.interval.ok_or("UAC2 alternate has no service interval")?,
        "synchronization_type": format.synchronization_type.ok_or("UAC2 alternate has no synchronization type")?,
        "feedback_endpoint_address": format.feedback_endpoint_address,
        "channels": profile.channels,
        "subslot_bytes": profile.subslot_bytes,
        "bit_resolution": profile.bit_resolution,
        "packing": packing,
        "bit_order": bit_order,
        "clock_divisor": profile.clock_divisor,
        "dsd_rate": plan.dsd_rate,
        "transport_rate": plan.transport_rate,
        "clock_source_entity_id": path.source_entity_id,
        "clock_source_controls": path.source_controls,
        "clock_path_entities": path.clock_entities,
        "clock_selector_steps": path.selectors,
        "clock_multiplier_steps": path.multipliers
    });
    let json = metadata.to_string();
    validate_json(&json)?;
    Ok(json)
}

fn profile_matches_metadata(
    metadata: &Uac2NativeDsdMetadata,
    profile: &crate::dsd_uac2_profiles::Uac2NativeDsdProfile,
) -> Result<(), String> {
    use crate::dsd_uac2_profiles::{Uac2DsdBitOrder, Uac2DsdPacking};
    let packing = match profile.packing {
        Uac2DsdPacking::ByteInterleaved => "ByteInterleaved",
        Uac2DsdPacking::Word16Le => "Word16Le",
        Uac2DsdPacking::Word32Le => "Word32Le",
        Uac2DsdPacking::Word32Be => "Word32Be",
    };
    let bit_order = match profile.bit_order {
        Uac2DsdBitOrder::MostSignificantBitFirst => "MostSignificantBitFirst",
        Uac2DsdBitOrder::LeastSignificantBitFirst => "LeastSignificantBitFirst",
    };
    if metadata.vendor_id != profile.vendor_id
        || metadata.product_id != profile.product_id
        || metadata.streaming_interface_number != profile.interface_number
        || metadata.alternate_setting != profile.alternate_setting
        || metadata.channels != profile.channels
        || metadata.subslot_bytes != profile.subslot_bytes
        || metadata.bit_resolution != profile.bit_resolution
        || metadata.packing != packing
        || metadata.bit_order != bit_order
        || metadata.clock_divisor != profile.clock_divisor
    {
        return Err("UAC2 schema v2 transport metadata does not match the exact validated device profile".into());
    }
    Ok(())
}

/// Revalidate the versioned contract at the native transfer boundary and
/// authorize its packing only through the exact production VID/PID profile.
#[cfg(target_os = "android")]
pub(crate) fn resolve_profile_for_transfer(
    json: &str,
    descriptors: &[u8],
    actual_vendor_id: u16,
    actual_product_id: u16,
) -> Result<(crate::dsd_uac2_profiles::Uac2NativeDsdProfile, Uac2NativeDsdMetadata), String> {
    let metadata = validate_json_against_descriptors(
        json, descriptors, actual_vendor_id, actual_product_id,
    )?;
    let profile = crate::dsd_uac2_profiles::find_profile(
        actual_vendor_id,
        actual_product_id,
        metadata.streaming_interface_number,
        metadata.alternate_setting,
    ).copied().ok_or_else(|| {
        "No production-validated UAC2 Native DSD profile authorizes this USB alternate".to_string()
    })?;
    profile_matches_metadata(&metadata, &profile)?;
    Ok((profile, metadata))
}

/// Validate metadata against the exact raw USB configuration descriptor snapshot.
/// This is structural validation only; it does not authorize a production profile.
pub(crate) fn validate_json_against_descriptors(json: &str, descriptors: &[u8], actual_vendor_id: u16, actual_product_id: u16) -> Result<Uac2NativeDsdMetadata, String> {
    if descriptors.len() < 9 || descriptors.len() > 65_535 {
        return Err("USB descriptor snapshot must be between 9 and 65535 bytes".into());
    }
    let metadata = validate_json(json)?;
    if metadata.vendor_id != actual_vendor_id || metadata.product_id != actual_product_id {
        return Err("UAC2 metadata VID/PID does not match the connected USB device identity".into());
    }
    let parsed = crate::usb_audio::parse_configuration_descriptors(descriptors);
    if !parsed.warnings.is_empty() {
        return Err(format!("USB descriptor snapshot contains parser warnings: {}", parsed.warnings.join("; ")));
    }
    let format = parsed.formats.iter().find(|format| {
        format.protocol == 0x20
            && format.interface_number == metadata.streaming_interface_number
            && format.alternate_setting == metadata.alternate_setting
    }).ok_or_else(|| "No valid matching UAC2 playback alternate in descriptor snapshot".to_string())?;
    if !format.raw_data || format.dsd_format || format.format_type != Some(1) {
        return Err("Matched alternate is not UAC2 Type I RAW_DATA".into());
    }
    if format.endpoint_address != Some(metadata.endpoint_address)
        || format.max_packet_size != Some(metadata.max_packet_size)
        || format.interval != Some(metadata.interval)
        || format.synchronization_type != Some(metadata.synchronization_type)
        || format.feedback_endpoint_address != metadata.feedback_endpoint_address {
        return Err("Metadata endpoint tuple does not match raw descriptors".into());
    }
    if format.channels != Some(metadata.channels)
        || format.subslot_bytes != Some(metadata.subslot_bytes)
        || format.bit_resolution != Some(metadata.bit_resolution) {
        return Err("Metadata sample geometry does not match raw descriptors".into());
    }
    let clock = crate::usb_uac2::parse_playback_clock_info_for_interface(descriptors, Some(metadata.streaming_interface_number))?;
    if clock.control_interface_number != metadata.control_interface_number {
        return Err("Metadata control interface does not match raw descriptors".into());
    }
    let path_matches = clock.clock_paths.iter().any(|path| {
        path.source_entity_id == metadata.clock_source_entity_id
            && path.source_controls == metadata.clock_source_controls
            && path.clock_entities == metadata.clock_path_entities
            && path.selectors == metadata.clock_selector_steps
            && path.multipliers == metadata.clock_multiplier_steps
    });
    if !path_matches {
        return Err("Metadata clock source/path does not match raw descriptors".into());
    }
    Ok(metadata)
}
#[cfg(test)]
mod tests {
    use super::{candidate_json, validate_json, validate_json_against_descriptors};
    fn valid() -> &'static str { r#"{"schema_version":2,"vendor_id":4660,"product_id":22136,"control_interface_number":0,"streaming_interface_number":1,"alternate_setting":2,"endpoint_address":1,"max_packet_size":512,"interval":1,"synchronization_type":2,"feedback_endpoint_address":null,"channels":2,"subslot_bytes":4,"bit_resolution":32,"packing":"Word32Le","bit_order":"MostSignificantBitFirst","clock_divisor":32,"dsd_rate":2822400,"transport_rate":88200,"clock_source_entity_id":7,"clock_source_controls":3,"clock_path_entities":[7],"clock_selector_steps":[],"clock_multiplier_steps":[]}"# }
    #[test]
    fn schema_v2_transport_tuple_must_match_exact_profile() {
        use crate::dsd_uac2_profiles::{Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdProfile};
        let metadata: super::Uac2NativeDsdMetadata = serde_json::from_str(valid()).unwrap();
        let profile = Uac2NativeDsdProfile {
            vendor_id: 0x1234, product_id: 0x5678,
            interface_number: 1, alternate_setting: 2,
            channels: 2, subslot_bytes: 4, bit_resolution: 32,
            packing: Uac2DsdPacking::Word32Le,
            bit_order: Uac2DsdBitOrder::MostSignificantBitFirst,
            clock_divisor: 32,
        };
        assert!(super::profile_matches_metadata(&metadata, &profile).is_ok());
        let mut wrong_packing = profile;
        wrong_packing.packing = Uac2DsdPacking::Word32Be;
        assert!(super::profile_matches_metadata(&metadata, &wrong_packing).is_err());
        let mut wrong_order = profile;
        wrong_order.bit_order = Uac2DsdBitOrder::LeastSignificantBitFirst;
        assert!(super::profile_matches_metadata(&metadata, &wrong_order).is_err());
        let mut wrong_clock = profile;
        wrong_clock.clock_divisor = 64;
        assert!(super::profile_matches_metadata(&metadata, &wrong_clock).is_err());
    }

    #[test] fn accepts_well_formed_metadata_contract() { assert!(validate_json(valid()).is_ok()); }
    #[test] fn rejects_unknown_fields_and_oversized_payloads() {
        let malformed = format!("{},\"unexpected\":true}}", valid().trim_end_matches('}'));
        assert!(validate_json(&malformed).is_err());
        assert!(validate_json(&" ".repeat(16 * 1024 + 1)).is_err());
    }
    #[test] fn rejects_rate_divisor_mismatch() { assert!(validate_json(&valid().replace("88200", "96000")).is_err()); }
    #[test] fn rejects_invalid_endpoint_and_clock_path() {
        assert!(validate_json(&valid().replace("\"endpoint_address\":1", "\"endpoint_address\":129")).is_err());
        assert!(validate_json(&valid().replace("[7]", "[7,7]")).is_err());
    }
    fn matching_uac2_raw_descriptors() -> Vec<u8> {
        vec![
            9,4,0,0,0,1,1,0x20,0,
            8,0x24,0x0A,7,0,3,0,0,
            17,0x24,0x02,1,0x01,0x01,0,7,2,3,0,0,0,0,0,0,0,
            9,4,1,1,1,1,2,0x20,0,
            16,0x24,0x01,1,0,1,0,0,0,0x80,2,3,0,0,0,0,
            6,0x24,0x02,1,4,32,
            7,5,0x01,0x09,0x00,0x02,1,
        ]
    }

    fn matching_metadata_json() -> String {
        valid().replace("\"alternate_setting\":2", "\"alternate_setting\":1")
    }

    #[test]
    fn builds_candidate_from_profile_and_parsed_descriptor_clock_path() {
        use crate::dsd_uac2_profiles::{Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdPlan, Uac2NativeDsdProfile};
        let descriptors = matching_uac2_raw_descriptors();
        let parsed = crate::usb_audio::parse_configuration_descriptors(&descriptors);
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        let format = parsed.formats.iter().find(|format| {
            format.interface_number == 1 && format.alternate_setting == 1
        }).expect("matching RAW_DATA alternate");
        let clock = crate::usb_uac2::parse_playback_clock_info_for_interface(&descriptors, Some(1)).unwrap();
        let profile = Uac2NativeDsdProfile {
            vendor_id: 0x1234,
            product_id: 0x5678,
            interface_number: 1,
            alternate_setting: 1,
            channels: 2,
            subslot_bytes: 4,
            bit_resolution: 32,
            packing: Uac2DsdPacking::Word32Le,
            bit_order: Uac2DsdBitOrder::MostSignificantBitFirst,
            clock_divisor: 32,
        };
        let plan = Uac2NativeDsdPlan {
            profile,
            dsd_rate: 2_822_400,
            transport_rate: 88_200,
            endpoint_address: 1,
        };
        let metadata = candidate_json(&plan, format, &clock).expect("candidate metadata");
        let value: serde_json::Value = serde_json::from_str(&metadata).unwrap();
        assert_eq!(value["schema_version"], 2);
        assert_eq!(value["clock_path_entities"], serde_json::json!([7]));
        assert_eq!(value["clock_selector_steps"], serde_json::json!([]));
        assert_eq!(value["clock_multiplier_steps"], serde_json::json!([]));
        assert!(validate_json_against_descriptors(&metadata, &descriptors, 0x1234, 0x5678).is_ok());
    }

    #[test]
    fn accepts_metadata_only_when_raw_uac2_descriptor_tuple_matches() {
        let result = validate_json_against_descriptors(
            &matching_metadata_json(), &matching_uac2_raw_descriptors(), 0x1234, 0x5678,
        );
        assert!(result.is_ok(), "{result:?}");
    }

    #[test]
    fn rejects_descriptor_endpoint_and_identity_mismatches() {
        let metadata = matching_metadata_json();
        let descriptors = matching_uac2_raw_descriptors();
        assert!(validate_json_against_descriptors(&metadata, &descriptors, 0x4321, 0x5678).is_err());
        assert!(validate_json_against_descriptors(&metadata, &descriptors, 0x1234, 0x8765).is_err());
        let wrong_endpoint = metadata.replace("\"endpoint_address\":1", "\"endpoint_address\":2");
        assert!(validate_json_against_descriptors(&wrong_endpoint, &descriptors, 0x1234, 0x5678).is_err());
        let wrong_geometry = metadata.replace("\"channels\":2", "\"channels\":1");
        assert!(validate_json_against_descriptors(&wrong_geometry, &descriptors, 0x1234, 0x5678).is_err());
    }

    #[test]
    fn rejects_metadata_with_wrong_clock_path() {
        let wrong_path = matching_metadata_json().replace("\"clock_path_entities\":[7]", "\"clock_path_entities\":[8]");
        assert!(validate_json_against_descriptors(
            &wrong_path, &matching_uac2_raw_descriptors(), 0x1234, 0x5678,
        ).is_err());
    }

    #[test]
    fn rejects_selector_or_multiplier_topology_not_present_in_descriptor_graph() {
        let base = matching_metadata_json();
        let selector = base
            .replace(r#""clock_path_entities":[7]"#, r#""clock_path_entities":[8,7]"#)
            .replace(
                "\"clock_selector_steps\":[]",
                r#""clock_selector_steps":[{"entity_id":8,"controls":3,"input_sources":[7],"selected_pin":1}]"#,
            );
        assert!(validate_json_against_descriptors(
            &selector, &matching_uac2_raw_descriptors(), 0x1234, 0x5678,
        ).is_err());

        let multiplier = base
            .replace(r#""clock_path_entities":[7]"#, r#""clock_path_entities":[8,7]"#)
            .replace(
                "\"clock_multiplier_steps\":[]",
                r#""clock_multiplier_steps":[{"entity_id":8,"controls":5,"input_clock_id":7}]"#,
            );
        assert!(validate_json_against_descriptors(
            &multiplier, &matching_uac2_raw_descriptors(), 0x1234, 0x5678,
        ).is_err());
    }

    #[test]
    fn rejects_metadata_when_descriptor_snapshot_changes_after_planning() {
        let metadata = matching_metadata_json();
        let mut changed = matching_uac2_raw_descriptors();
        let endpoint_address_offset = changed.len() - 5;
        changed[endpoint_address_offset] = 0x02;
        assert!(validate_json_against_descriptors(
            &metadata, &changed, 0x1234, 0x5678,
        ).is_err());
    }

    #[test]
    fn rejects_malformed_descriptor_snapshot_even_if_valid_prefix_exists() {
        let mut descriptors = matching_uac2_raw_descriptors();
        descriptors.extend_from_slice(&[9, 4, 1]);
        assert!(validate_json_against_descriptors(
            &matching_metadata_json(), &descriptors, 0x1234, 0x5678,
        ).is_err());
    }

}
