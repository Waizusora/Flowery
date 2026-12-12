//! Versioned Kotlin-to-JNI metadata contract for UAC2 Native DSD.
//!
//! This module validates the shape and internal arithmetic of metadata only.
//! It does not validate descriptors, authorize a device profile, or enable USB
//! transfers; those checks belong to the subsequent integration stages.

use serde::Deserialize;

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
}

impl Uac2NativeDsdMetadata {
    pub(crate) fn validate(self) -> Result<Self, String> {
        if self.schema_version != 1 { return Err("Unsupported UAC2 Native DSD metadata schema version".into()); }
        if self.vendor_id == 0 || self.product_id == 0 { return Err("UAC2 metadata requires non-zero VID/PID".into()); }
        if self.control_interface_number == self.streaming_interface_number { return Err("UAC2 control and streaming interfaces must be distinct".into()); }
        if self.endpoint_address & 0x80 != 0 || self.endpoint_address & 0x0f == 0 { return Err("UAC2 data endpoint must be a non-zero OUT endpoint".into()); }
        if self.max_packet_size == 0 || !(1..=16).contains(&self.interval) { return Err("Invalid UAC2 endpoint packet size or interval".into()); }
        if !(1..=8).contains(&self.channels) || !(1..=8).contains(&self.subslot_bytes) || self.bit_resolution == 0 || u16::from(self.bit_resolution) > u16::from(self.subslot_bytes) * 8 { return Err("Invalid UAC2 channel, subslot, or bit-resolution tuple".into()); }
        let word_bytes = match self.packing.as_str() { "ByteInterleaved" => 1, "Word16Le" => 2, "Word32Le" | "Word32Be" => 4, _ => return Err("Unsupported UAC2 Native DSD packing identifier".into()) };
        if usize::from(self.subslot_bytes) % word_bytes != 0 { return Err("UAC2 subslot size is incompatible with packing word size".into()); }
        if !matches!(self.bit_order.as_str(), "MostSignificantBitFirst" | "LeastSignificantBitFirst") { return Err("Unsupported UAC2 Native DSD bit-order identifier".into()); }
        if self.clock_divisor == 0 || self.dsd_rate == 0 || self.transport_rate == 0 || self.dsd_rate % u32::from(self.clock_divisor) != 0 || self.dsd_rate / u32::from(self.clock_divisor) != self.transport_rate { return Err("UAC2 DSD and transport rates do not match the declared clock divisor".into()); }
        if self.clock_source_entity_id == 0 || !matches!(self.clock_source_controls & 0x03, 1 | 3) { return Err("UAC2 Clock Source frequency control is absent or has an invalid entity ID".into()); }
        if self.clock_path_entities.is_empty() || self.clock_path_entities.len() > 16 || self.clock_path_entities.last() != Some(&self.clock_source_entity_id) || self.clock_path_entities.iter().any(|id| *id == 0) { return Err("UAC2 clock path is empty, oversized, or does not terminate at its Clock Source".into()); }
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

#[cfg(test)]
mod tests {
    use super::validate_json;
    fn valid() -> &'static str { r#"{"schema_version":1,"vendor_id":4660,"product_id":22136,"control_interface_number":0,"streaming_interface_number":1,"alternate_setting":2,"endpoint_address":1,"max_packet_size":512,"interval":1,"synchronization_type":2,"feedback_endpoint_address":null,"channels":2,"subslot_bytes":4,"bit_resolution":32,"packing":"Word32Le","bit_order":"MostSignificantBitFirst","clock_divisor":32,"dsd_rate":2822400,"transport_rate":88200,"clock_source_entity_id":7,"clock_source_controls":3,"clock_path_entities":[7]}"# }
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
}
