//! Strict, evidence-backed manifest contract for UAC2 Native DSD profiles.
//!
//! A manifest is a qualification record, not an automatic registry entry.
//! Only physically verified manifests may resolve a transport plan, and the
//! existing descriptor/clock resolver remains the final compatibility gate.
#![allow(dead_code)]

use serde::Deserialize;

use crate::dsd_uac2_profiles::{
    resolve, Uac2DsdBitOrder, Uac2DsdPacking, Uac2NativeDsdPlan,
    Uac2NativeDsdProfile,
};
use crate::usb_audio::UsbAudioFormat;

const MAX_MANIFEST_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum QualificationStatus {
    BenchOnly,
    PhysicalVerified,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    /// SHA-256 of the exact raw configuration-descriptor snapshot used for qualification.
    descriptor_sha256: String,
    /// Stable artifact references, normally paths in the qualification bundle.
    packing_reference: String,
    bit_order_reference: String,
    clock_ratio_reference: String,
    physical_test_reference: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileManifest {
    schema_version: u8,
    vendor_id: u16,
    product_id: u16,
    interface_number: u8,
    alternate_setting: u8,
    channels: u8,
    subslot_bytes: u8,
    bit_resolution: u8,
    packing: String,
    bit_order: String,
    clock_divisor: u8,
    qualification_status: QualificationStatus,
    evidence: Evidence,
}

impl ProfileManifest {
    fn validate(self) -> Result<Uac2NativeDsdProfile, String> {
        if self.schema_version != 1 {
            return Err("Unsupported UAC2 Native DSD profile manifest schema".into());
        }
        if self.vendor_id == 0 || self.product_id == 0 {
            return Err("Profile manifest requires non-zero VID/PID".into());
        }
        if !(1..=8).contains(&self.channels)
            || !(1..=8).contains(&self.subslot_bytes)
            || self.bit_resolution == 0
            || u16::from(self.bit_resolution) > u16::from(self.subslot_bytes) * 8
            || self.clock_divisor == 0
        {
            return Err("Profile manifest contains an invalid channel, subslot, bit, or clock tuple".into());
        }

        let packing = match self.packing.as_str() {
            "ByteInterleaved" => Uac2DsdPacking::ByteInterleaved,
            "Word16Le" => Uac2DsdPacking::Word16Le,
            "Word32Le" => Uac2DsdPacking::Word32Le,
            "Word32Be" => Uac2DsdPacking::Word32Be,
            _ => return Err("Unsupported UAC2 Native DSD packing identifier".into()),
        };
        let word_bytes = match packing {
            Uac2DsdPacking::ByteInterleaved => 1,
            Uac2DsdPacking::Word16Le => 2,
            Uac2DsdPacking::Word32Le | Uac2DsdPacking::Word32Be => 4,
        };
        if usize::from(self.subslot_bytes) % word_bytes != 0 {
            return Err("Profile subslot size is incompatible with its packing word size".into());
        }
        let bit_order = match self.bit_order.as_str() {
            "MostSignificantBitFirst" => Uac2DsdBitOrder::MostSignificantBitFirst,
            "LeastSignificantBitFirst" => Uac2DsdBitOrder::LeastSignificantBitFirst,
            _ => return Err("Unsupported UAC2 Native DSD bit-order identifier".into()),
        };

        let digest = self.evidence.descriptor_sha256.as_bytes();
        if digest.len() != 64
            || !digest.iter().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
        {
            return Err("Descriptor evidence must contain a lowercase 64-character SHA-256 digest".into());
        }
        for reference in [
            &self.evidence.packing_reference,
            &self.evidence.bit_order_reference,
            &self.evidence.clock_ratio_reference,
            &self.evidence.physical_test_reference,
        ] {
            if reference.trim().is_empty() {
                return Err("Every profile qualification evidence reference must be non-empty".into());
            }
        }
        if self.qualification_status != QualificationStatus::PhysicalVerified {
            return Err("Bench-only UAC2 Native DSD profiles are not eligible for transport resolution".into());
        }

        Ok(Uac2NativeDsdProfile {
            vendor_id: self.vendor_id,
            product_id: self.product_id,
            interface_number: self.interface_number,
            alternate_setting: self.alternate_setting,
            channels: self.channels,
            subslot_bytes: self.subslot_bytes,
            bit_resolution: self.bit_resolution,
            packing,
            bit_order,
            clock_divisor: self.clock_divisor,
        })
    }
}

/// Resolve a physically qualified manifest against the current parsed
/// descriptor alternate and the live Clock Source rate. This does not add the
/// manifest to the production registry.
pub(crate) fn resolve_manifest(
    json: &str,
    format: &UsbAudioFormat,
    dsd_rate: u32,
    negotiated_clock_rate: u32,
    live_descriptor_sha256: &str,
) -> Result<Uac2NativeDsdPlan, String> {
    if json.len() > MAX_MANIFEST_BYTES {
        return Err("UAC2 Native DSD profile manifest exceeds the 16 KiB limit".into());
    }
    let manifest: ProfileManifest = serde_json::from_str(json)
        .map_err(|error| format!("Invalid UAC2 Native DSD profile manifest: {error}"))?;
    let expected_descriptor_sha256 = manifest.evidence.descriptor_sha256.clone();
    let profile = manifest.validate()?;
    if live_descriptor_sha256 != expected_descriptor_sha256 {
        return Err("Live configuration-descriptor SHA-256 does not match the qualified profile evidence".into());
    }
    resolve(
        profile.vendor_id,
        profile.product_id,
        &profile,
        format,
        dsd_rate,
        negotiated_clock_rate,
    )
}

#[cfg(test)]
mod tests {
    use super::resolve_manifest;
    use crate::usb_audio::{UsbAudioDataFormat, UsbAudioFormat};

    const VALID: &str = r#"{
      "schema_version":1,"vendor_id":4660,"product_id":22136,
      "interface_number":2,"alternate_setting":3,"channels":2,
      "subslot_bytes":4,"bit_resolution":32,"packing":"Word32Le",
      "bit_order":"MostSignificantBitFirst","clock_divisor":32,
      "qualification_status":"physical_verified",
      "evidence":{
        "descriptor_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "packing_reference":"lab/packing-capture.bin",
        "bit_order_reference":"lab/bit-order-analysis.txt",
        "clock_ratio_reference":"lab/clock-measurements.csv",
        "physical_test_reference":"lab/long-run-report.md"
      }
    }"#;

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

    #[test]
    fn physically_qualified_manifest_resolves_only_matching_descriptor_and_clock() {
        let plan = resolve_manifest(VALID, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).unwrap();
        assert_eq!(plan.transport_rate, 88_200);
        assert_eq!(plan.endpoint_address, 0x01);
    }

    #[test]
    fn bench_only_or_missing_evidence_is_not_transport_eligible() {
        let bench = VALID.replace("physical_verified", "bench_only");
        assert!(resolve_manifest(&bench, &raw_format(), 2_822_400, 88_200, &"a".repeat(64))
            .unwrap_err().contains("Bench-only"));
        let missing = VALID.replace("lab/clock-measurements.csv", "");
        assert!(resolve_manifest(&missing, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).is_err());
    }

    #[test]
    fn invalid_digest_packing_unknown_fields_and_schema_are_rejected() {
        let digest = "a".repeat(64);
        let replacement = "z".repeat(64);
        let bad_digest = VALID.replace(digest.as_str(), replacement.as_str());
        assert!(resolve_manifest(&bad_digest, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).is_err());
        let bad_packing = VALID.replace("Word32Le", "Word24Le");
        assert!(resolve_manifest(&bad_packing, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).is_err());
        let bad_schema = VALID.replace("\"schema_version\":1", "\"schema_version\":2");
        assert!(resolve_manifest(&bad_schema, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).is_err());
        let unknown = VALID.replace("\"schema_version\":1", "\"schema_version\":1,\"allow_any_device\":true");
        assert!(resolve_manifest(&unknown, &raw_format(), 2_822_400, 88_200, &"a".repeat(64)).is_err());
    }

    #[test]
    fn descriptor_identity_and_live_clock_must_match_manifest() {
        assert!(resolve_manifest(VALID, &raw_format(), 2_822_400, 44_100, &"a".repeat(64)).is_err());
        let mut mismatched = raw_format();
        mismatched.alternate_setting = 4;
        assert!(resolve_manifest(VALID, &mismatched, 2_822_400, 88_200, &"a".repeat(64)).is_err());
        assert!(resolve_manifest(VALID, &raw_format(), 2_822_400, 88_200, &"b".repeat(64))
            .unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn manifest_size_is_bounded() {
        let oversized = format!("{}{}", VALID, " ".repeat(16 * 1024));
        assert!(resolve_manifest(&oversized, &raw_format(), 2_822_400, 88_200, &"a".repeat(64))
            .unwrap_err().contains("16 KiB"));
    }
}
