//! Descriptor-driven output compatibility planning.
//!
//! This module chooses a DAC-supported PCM tuple without changing the decoder's
//! native sample representation. It describes required processing; it does not
//! perform resampling or quantization.

use serde::Serialize;

use crate::usb_audio::{parse_configuration_descriptors, UsbAudioDataFormat, UsbAudioFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceSampleFormat {
    Integer,
    Float32,
}

impl SourceSampleFormat {
    pub fn from_uac_code(code: u8) -> Result<Self, &'static str> {
        match code {
            1 | 2 => Ok(Self::Integer),
            3 => Ok(Self::Float32),
            _ => Err("Unsupported source PCM representation"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcePcm {
    pub sample_rate: u32,
    pub channels: u8,
    pub valid_bits: u8,
    pub sample_format: SourceSampleFormat,
}

impl SourcePcm {
    pub fn validate(self) -> Result<Self, &'static str> {
        if self.sample_rate == 0 || !(1..=8).contains(&self.channels) {
            return Err("Invalid source sample rate or channel count");
        }
        if !matches!(self.valid_bits, 8 | 16 | 20 | 24 | 32) {
            return Err("Unsupported source PCM bit depth");
        }
        if self.sample_format == SourceSampleFormat::Float32 && self.valid_bits != 32 {
            return Err("Float32 source PCM must declare 32 valid bits");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BitPerfectAssessment {
    Candidate,
    NotBitPerfect,
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputCompatibilityPlan {
    pub ok: bool,
    pub source_sample_rate: u32,
    pub source_channels: u8,
    pub source_valid_bits: u8,
    pub source_sample_format: SourceSampleFormat,
    pub output_sample_rate: Option<u32>,
    pub output_channels: Option<u8>,
    pub output_valid_bits: Option<u8>,
    pub output_subslot_bytes: Option<u8>,
    pub output_data_format: Option<UsbAudioDataFormat>,
    pub requires_resampling: bool,
    pub requires_bit_depth_conversion: bool,
    pub requires_bit_depth_reduction: bool,
    pub requires_bit_depth_expansion: bool,
    pub requires_sample_format_conversion: bool,
    pub requires_channel_mapping: bool,
    pub bit_perfect: BitPerfectAssessment,
    pub bit_perfect_reason: String,
    pub interface_number: Option<u8>,
    pub alternate_setting: Option<u8>,
    pub endpoint_address: Option<u8>,
    /// Where the selected sample rate is authoritative before clock negotiation.
    /// `descriptor_discrete` / `descriptor_continuous` for UAC1 lists or ranges;
    /// `provisional_uac2_clock` when UAC2 AudioStreaming omits rates and the
    /// Clock Source GET_RANGE must confirm the rate at startup.
    pub rate_authority: Option<&'static str>,
    /// Number of playback alternates accepted by the descriptor parser.
    /// Zero usually means every AudioStreaming candidate was rejected during parse.
    pub parsed_format_count: usize,
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

impl OutputCompatibilityPlan {
    fn failure(source: SourcePcm, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            source_sample_rate: source.sample_rate,
            source_channels: source.channels,
            source_valid_bits: source.valid_bits,
            source_sample_format: source.sample_format,
            output_sample_rate: None,
            output_channels: None,
            output_valid_bits: None,
            output_subslot_bytes: None,
            output_data_format: None,
            requires_resampling: false,
            requires_bit_depth_conversion: false,
            requires_bit_depth_reduction: false,
            requires_bit_depth_expansion: false,
            requires_sample_format_conversion: false,
            requires_channel_mapping: false,
            bit_perfect: BitPerfectAssessment::NotApplicable,
            bit_perfect_reason: "No compatible USB alternate was found".into(),
            interface_number: None,
            alternate_setting: None,
            endpoint_address: None,
            rate_authority: None,
            parsed_format_count: 0,
            warnings: Vec::new(),
            error: Some(error.into()),
        }
    }
}

fn candidate_rates(format: &UsbAudioFormat, source_rate: u32, forced_output_rate: Option<u32>) -> Vec<u32> {
    let mut rates = format.sample_rates.clone();
    if let Some((min, max)) = format.continuous_rate_range {
        rates.extend([min, max, source_rate.clamp(min, max)]);
        // A continuous UAC1 range supports intermediate family rates even
        // though the descriptor does not enumerate them individually.
        for rate in [44_100, 88_200, 176_400, 352_800, 705_600,
                     48_000, 96_000, 192_000, 384_000, 768_000] {
            if (min..=max).contains(&rate) && rate <= source_rate {
                rates.push(rate);
            }
        }
    } else if matches!(format.protocol, 0x20 | 0x30) && rates.is_empty() {
        // UAC2/UAC3 AudioStreaming descriptors do not carry sample-rate lists.
        // The authoritative range belongs to the Clock Source entity and is
        // queried later during USB clock negotiation. Keep the source rate as
        // a provisional candidate; start() must still verify it with GET_RANGE.
        rates.push(forced_output_rate.unwrap_or(source_rate));
    }
    rates.sort_unstable();
    rates.dedup();
    rates
}

fn candidate_depths(format: &UsbAudioFormat, source: SourcePcm) -> Vec<(u8, u8, UsbAudioDataFormat)> {
    let mut candidates = Vec::new();
    let formats = if format.supported_data_formats.is_empty() {
        format.data_format.into_iter().collect::<Vec<_>>()
    } else {
        format.supported_data_formats.clone()
    };

    for data_format in formats {
        match data_format {
            UsbAudioDataFormat::Pcm => {
                if let (Some(bits), Some(subslot)) = (format.bit_resolution, format.subslot_bytes) {
                    if matches!(bits, 16 | 20 | 24 | 32)
                        && (1..=4).contains(&subslot)
                        && bits <= subslot.saturating_mul(8)
                    {
                        candidates.push((bits, subslot, data_format));
                    }
                }
            }
            UsbAudioDataFormat::Pcm8 => {
                if let Some(subslot) = format.subslot_bytes {
                    if subslot == 1 {
                        candidates.push((8, subslot, data_format));
                    }
                }
            }
            UsbAudioDataFormat::IeeeFloat => {
                if source.sample_format == SourceSampleFormat::Float32
                    && format.bit_resolution == Some(32)
                    && format.subslot_bytes == Some(4)
                {
                    candidates.push((32, 4, data_format));
                }
            }
        }
    }
    candidates
}

fn rate_distance(a: u32, b: u32) -> u64 {
    u64::from(a.abs_diff(b))
}

fn same_rate_family(source_rate: u32, output_rate: u32) -> bool {
    let family = |rate: u32, base: u32| rate >= base && rate.is_multiple_of(base);
    (family(source_rate, 44_100) && family(output_rate, 44_100))
        || (family(source_rate, 48_000) && family(output_rate, 48_000))
}

fn plan_score(
    source: SourcePcm,
    rate: u32,
    bits: u8,
    data_format: UsbAudioDataFormat,
) -> (u8, u8, u8, u8, u8, u64) {
    let precision_reduction = u8::from(bits < source.valid_bits);
    let rate_changed = u8::from(rate != source.sample_rate);
    // When the native rate is unavailable, prefer a lower rate in the same
    // 44.1-kHz or 48-kHz family before considering cross-family conversion.
    // This gives 176.4 -> 88.2 -> 44.1 and 192 -> 96 -> 48.
    let family_fallback = u8::from(
        rate != source.sample_rate
            && !(rate < source.sample_rate && same_rate_family(source.sample_rate, rate)),
    );
    let sample_format_changed = u8::from(
        (source.sample_format == SourceSampleFormat::Float32)
            != (data_format == UsbAudioDataFormat::IeeeFloat),
    );
    let depth_changed = u8::from(bits != source.valid_bits);
    (
        rate_changed,
        family_fallback,
        precision_reduction,
        sample_format_changed,
        depth_changed,
        rate_distance(rate, source.sample_rate),
    )
}

/// Select the best descriptor-advertised UAC playback tuple for the source.
/// The planner never claims that a resampler or converter has already run.
pub fn plan_usb_output_compatibility(
    descriptors: &[u8],
    source: SourcePcm,
) -> OutputCompatibilityPlan {
    plan_usb_output_compatibility_at_rate(descriptors, source, None)
}

/// Plans the source-to-output conversion against one clock-confirmed output rate.
/// The source tuple remains unchanged so resampling and bit-depth conversion are
/// still derived from the original decoded PCM signature.
pub fn plan_usb_output_compatibility_at_rate(
    descriptors: &[u8],
    source: SourcePcm,
    forced_output_rate: Option<u32>,
) -> OutputCompatibilityPlan {
    let parsed = parse_configuration_descriptors(descriptors);
    plan_from_usb_formats_with_rate(&parsed.formats, parsed.warnings, source, forced_output_rate)
}

/// Pure planner entry point used by deterministic tests.
#[cfg(test)]
fn plan_from_usb_formats(
    formats: &[UsbAudioFormat],
    parser_warnings: Vec<String>,
    source: SourcePcm,
) -> OutputCompatibilityPlan {
    plan_from_usb_formats_with_rate(formats, parser_warnings, source, None)
}

fn plan_from_usb_formats_with_rate(
    formats: &[UsbAudioFormat],
    parser_warnings: Vec<String>,
    source: SourcePcm,
    forced_output_rate: Option<u32>,
) -> OutputCompatibilityPlan {
    let source = match source.validate() {
        Ok(source) => source,
        Err(error) => return OutputCompatibilityPlan::failure(source, error),
    };
    let mut choices = Vec::new();

    for format in formats {
        if format.channels != Some(source.channels) {
            continue;
        }
        let depths = candidate_depths(format, source);
        for rate in candidate_rates(format, source.sample_rate, forced_output_rate) {
            if forced_output_rate.is_some_and(|forced| rate != forced) {
                continue;
            }
            for &(bits, subslot, data_format) in &depths {
                choices.push((plan_score(source, rate, bits, data_format), format, rate, bits, subslot, data_format));
            }
        }
    }

    choices.sort_by_key(|choice| choice.0);
    let Some((_, format, output_rate, output_bits, output_subslot, output_format)) = choices.first().copied() else {
        let mut failure = OutputCompatibilityPlan::failure(
            source,
            "No USB playback alternate supports the source channel count and a compatible PCM encoding",
        );
        failure.parsed_format_count = formats.len();
        failure.warnings = parser_warnings;
        return failure;
    };

    let requires_resampling = output_rate != source.sample_rate;
    let requires_bit_depth_conversion = output_bits != source.valid_bits;
    let requires_bit_depth_reduction = output_bits < source.valid_bits;
    let requires_bit_depth_expansion = output_bits > source.valid_bits;
    let requires_sample_format_conversion = match source.sample_format {
        SourceSampleFormat::Integer => {
            let native_format = if source.valid_bits == 8 {
                UsbAudioDataFormat::Pcm8
            } else {
                UsbAudioDataFormat::Pcm
            };
            output_format != native_format
        }
        SourceSampleFormat::Float32 => output_format != UsbAudioDataFormat::IeeeFloat,
    };
    let exact_native_tuple = !requires_resampling
        && !requires_bit_depth_conversion
        && !requires_sample_format_conversion
        && format.channels == Some(source.channels);

    let rate_authority: &'static str = if forced_output_rate.is_some()
        && matches!(format.protocol, 0x20 | 0x30)
        && format.sample_rates.is_empty()
        && format.continuous_rate_range.is_none()
    {
        if format.protocol == 0x30 { "uac3_clock_range" } else { "uac2_clock_range" }
    } else if matches!(format.protocol, 0x20 | 0x30)
        && format.sample_rates.is_empty()
        && format.continuous_rate_range.is_none()
    {
        if format.protocol == 0x30 { "provisional_uac3_clock" } else { "provisional_uac2_clock" }
    } else if format.continuous_rate_range.is_some() && !format.sample_rates.contains(&output_rate) {
        "descriptor_continuous"
    } else {
        "descriptor_discrete"
    };

    let mut warnings = parser_warnings;
    if matches!(rate_authority, "provisional_uac2_clock" | "provisional_uac3_clock") {
        warnings.push(
            "UAC2 sample rate is provisional until Clock Source GET_RANGE confirms it during startup"
                .into(),
        );
    }
    if requires_resampling {
        warnings.push("High-quality sample-rate conversion is required before USB packing".into());
    }
    if requires_bit_depth_conversion {
        warnings.push(if requires_bit_depth_reduction {
            "Bit-depth reduction is required; apply TPDF dither before integer PCM packing".into()
        } else {
            "Bit-depth expansion is required; preserve the integer sample value without adding precision".into()
        });
    }
    if requires_sample_format_conversion {
        warnings.push("Sample-format conversion is required at the output boundary".into());
    }

    OutputCompatibilityPlan {
        ok: true,
        source_sample_rate: source.sample_rate,
        source_channels: source.channels,
        source_valid_bits: source.valid_bits,
        source_sample_format: source.sample_format,
        output_sample_rate: Some(output_rate),
        output_channels: Some(source.channels),
        output_valid_bits: Some(output_bits),
        output_subslot_bytes: Some(output_subslot),
        output_data_format: Some(output_format),
        requires_resampling,
        requires_bit_depth_conversion,
        requires_bit_depth_reduction,
        requires_bit_depth_expansion,
        requires_sample_format_conversion,
        requires_channel_mapping: false,
        bit_perfect: if exact_native_tuple { BitPerfectAssessment::Candidate } else { BitPerfectAssessment::NotBitPerfect },
        bit_perfect_reason: if exact_native_tuple {
            "Native source PCM tuple matches the selected USB alternate; hardware and transport verification are still required".into()
        } else {
            "Output rate, precision, or sample representation differs from the decoded source".into()
        },
        interface_number: Some(format.interface_number),
        alternate_setting: Some(format.alternate_setting),
        endpoint_address: format.endpoint_address,
        rate_authority: Some(rate_authority),
        parsed_format_count: formats.len(),
        warnings,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(rate: u32, bits: u8, subslot: u8) -> UsbAudioFormat {
        UsbAudioFormat {
            interface_number: 1,
            alternate_setting: 1,
            protocol: 0x20,
            channels: Some(2),
            subslot_bytes: Some(subslot),
            bit_resolution: Some(bits),
            format_type: Some(1),
            data_format: Some(UsbAudioDataFormat::Pcm),
            supported_data_formats: vec![UsbAudioDataFormat::Pcm],
            raw_data: false,
            dsd_format: false,
            sample_rates: vec![rate],
            continuous_rate_range: None,
            uac1_sampling_frequency_control: None,
            endpoint_address: Some(0x01),
            max_packet_size: Some(196),
            interval: Some(1),
            synchronization_type: Some(1),
            feedback_endpoint_address: None,
            feedback_max_packet_size: None,
            feedback_interval: None,
            ss_max_burst: None,
            ss_mult: None,
        }
    }

    fn captured_uac1_descriptor_formats() -> Vec<UsbAudioFormat> {
        let hex = include_str!("../tests/fixtures/uac1_dac_001f_0b23.hex");
        let compact: String = hex.lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .flat_map(|line| line.chars().filter(|character| character.is_ascii_hexdigit()))
            .collect();
        assert_eq!(compact.len(), 590, "captured UAC1 descriptor fixture must remain byte-exact");
        let descriptors: Vec<u8> = compact.as_bytes()
            .as_chunks::<2>().0.iter()
            .map(|pair| {
                u8::from_str_radix(std::str::from_utf8(pair).expect("ASCII hex"), 16)
                    .expect("valid descriptor hex")
            })
            .collect();
        assert_eq!(descriptors.len(), 295);

        let parsed = crate::usb_audio::parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC1"));
        assert!(parsed.warnings.is_empty(), "captured UAC1 descriptor warnings: {:?}", parsed.warnings);
        parsed.formats
    }

    #[test]
    fn exact_native_24_48_tuple_is_a_candidate_not_a_hardware_claim() {
        let source = SourcePcm { sample_rate: 48_000, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(&[format(48_000, 24, 3)], Vec::new(), source);
        assert!(plan.ok);
        assert!(!plan.requires_resampling);
        assert!(!plan.requires_bit_depth_conversion);
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::Candidate);
    }

    #[test]
    fn twenty_four_96_source_on_twenty_four_48_dac_requires_resampling_only() {
        let source = SourcePcm { sample_rate: 96_000, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(&[format(48_000, 24, 3)], Vec::new(), source);
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert!(plan.requires_resampling);
        assert!(!plan.requires_bit_depth_conversion);
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);
    }

    #[test]
    fn captured_uac1_descriptor_keeps_native_rates_and_resamples_high_rate_sources_to_48khz() {
        let formats = captured_uac1_descriptor_formats();

        for source_rate in [44_100, 48_000] {
            let source = SourcePcm {
                sample_rate: source_rate,
                channels: 2,
                valid_bits: 24,
                sample_format: SourceSampleFormat::Integer,
            };
            let plan = plan_from_usb_formats(&formats, Vec::new(), source);
            assert!(plan.ok, "native {source_rate} Hz plan failed: {:?}", plan.error);
            assert_eq!(plan.output_sample_rate, Some(source_rate));
            assert_eq!(plan.output_valid_bits, Some(24));
            assert_eq!(plan.output_subslot_bytes, Some(3));
            assert_eq!(plan.alternate_setting, Some(1));
            assert!(!plan.requires_resampling);
            assert!(!plan.requires_bit_depth_conversion);
            assert_eq!(plan.bit_perfect, BitPerfectAssessment::Candidate);
        }

        for source_rate in [96_000, 192_000] {
            let source = SourcePcm {
                sample_rate: source_rate,
                channels: 2,
                valid_bits: 24,
                sample_format: SourceSampleFormat::Integer,
            };
            let plan = plan_from_usb_formats(&formats, Vec::new(), source);
            assert!(plan.ok, "resampled {source_rate} Hz plan failed: {:?}", plan.error);
            assert_eq!(plan.output_sample_rate, Some(48_000));
            assert_eq!(plan.output_valid_bits, Some(24));
            assert_eq!(plan.output_subslot_bytes, Some(3));
            assert_eq!(plan.alternate_setting, Some(1));
            assert!(plan.requires_resampling);
            assert!(!plan.requires_bit_depth_conversion);
            assert_eq!(plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);
        }
    }

    #[test]
    fn dsd_pcm_preference_selects_44100_when_available_and_falls_back_to_48000() {
        let formats = captured_uac1_descriptor_formats();
        let preferred = SourcePcm {
            sample_rate: 44_100,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(&formats, Vec::new(), preferred);
        assert!(plan.ok, "44.1 kHz DSD PCM preference failed: {:?}", plan.error);
        assert_eq!(plan.output_sample_rate, Some(44_100));
        assert_eq!(plan.output_valid_bits, Some(24));
        assert_eq!(plan.output_subslot_bytes, Some(3));

        let only_48k: Vec<_> = formats.into_iter()
            .filter(|format| format.sample_rates.contains(&48_000))
            .map(|mut format| {
                format.sample_rates.retain(|rate| *rate == 48_000);
                format
            })
            .collect();
        let fallback = plan_from_usb_formats(&only_48k, Vec::new(), preferred);
        assert!(fallback.ok, "48 kHz fallback failed: {:?}", fallback.error);
        assert_eq!(fallback.output_sample_rate, Some(48_000));
        assert!(fallback.requires_resampling);
    }
    #[test]
    fn high_rate_sources_downsample_within_their_native_rate_family() {
        let formats = [
            format(44_100, 24, 3),
            format(48_000, 24, 3),
            format(88_200, 24, 3),
            format(96_000, 24, 3),
        ];
        let source = |sample_rate| SourcePcm {
            sample_rate,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };

        let plan_176_to_88 = plan_from_usb_formats(&formats, Vec::new(), source(176_400));
        assert_eq!(plan_176_to_88.output_sample_rate, Some(88_200));
        assert!(plan_176_to_88.requires_resampling);

        let plan_176_to_44 = plan_from_usb_formats(
            &[format(44_100, 24, 3), format(48_000, 24, 3)],
            Vec::new(),
            source(176_400),
        );
        assert_eq!(plan_176_to_44.output_sample_rate, Some(44_100));
        assert!(plan_176_to_44.requires_resampling);

        let plan_88_to_44 = plan_from_usb_formats(
            &[format(44_100, 24, 3), format(48_000, 24, 3)],
            Vec::new(),
            source(88_200),
        );
        assert_eq!(plan_88_to_44.output_sample_rate, Some(44_100));

        let plan_192_to_96 = plan_from_usb_formats(&formats, Vec::new(), source(192_000));
        assert_eq!(plan_192_to_96.output_sample_rate, Some(96_000));

        let plan_192_to_48 = plan_from_usb_formats(
            &[format(44_100, 24, 3), format(48_000, 24, 3)],
            Vec::new(),
            source(192_000),
        );
        assert_eq!(plan_192_to_48.output_sample_rate, Some(48_000));
    }

    #[test]
    fn confirmed_clock_rate_overrides_family_preference() {
        let formats = [format(44_100, 24, 3), format(48_000, 24, 3)];
        let source = SourcePcm {
            sample_rate: 176_400,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats_with_rate(&formats, Vec::new(), source, Some(48_000));
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert!(plan.requires_resampling);
    }

    #[test]
    fn dsd_pcm_source_prefers_88200_when_dac_advertises_it() {
        let source = SourcePcm {
            sample_rate: 88_200,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(
            &[
                format(44_100, 24, 3),
                format(48_000, 24, 3),
                format(88_200, 24, 3),
                format(96_000, 24, 3),
            ],
            Vec::new(),
            source,
        );
        assert!(plan.ok, "88.2 kHz DSD PCM preference failed: {:?}", plan.error);
        assert_eq!(plan.output_sample_rate, Some(88_200));
        assert!(!plan.requires_resampling);
    }


    #[test]
    fn twenty_four_bit_source_on_sixteen_bit_48khz_dac_requires_resampling_and_dithered_reduction() {
        let source = SourcePcm { sample_rate: 96_000, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(&[format(48_000, 16, 2)], Vec::new(), source);
        assert!(plan.ok);
        assert_eq!(plan.output_valid_bits, Some(16));
        assert!(plan.requires_resampling);
        assert!(plan.requires_bit_depth_conversion);
        assert!(plan.requires_bit_depth_reduction);
        assert!(plan.warnings.iter().any(|warning| warning.contains("TPDF")));
    }

    #[test]
    fn float_lossy_decode_can_target_integer_pcm_without_changing_decoder_output() {
        let source = SourcePcm { sample_rate: 44_100, channels: 2, valid_bits: 32, sample_format: SourceSampleFormat::Float32 };
        let plan = plan_from_usb_formats(&[format(48_000, 24, 3)], Vec::new(), source);
        assert!(plan.ok);
        assert!(plan.requires_resampling);
        assert!(plan.requires_bit_depth_conversion);
        assert!(plan.requires_sample_format_conversion);
    }

    #[test]
    fn preserves_supported_source_rate_instead_of_resampling_for_more_bit_depth() {
        let source = SourcePcm { sample_rate: 48_000, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(
            &[format(44_100, 24, 3), format(48_000, 16, 2)],
            Vec::new(),
            source,
        );
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert_eq!(plan.output_valid_bits, Some(16));
        assert!(!plan.requires_resampling);
        assert!(plan.requires_bit_depth_conversion);
        assert!(plan.requires_bit_depth_reduction);
    }

    #[test]
    fn uac2_without_as_sample_rate_list_uses_provisional_source_rate() {
        let mut uac2 = format(48_000, 24, 3);
        uac2.protocol = 0x20;
        uac2.sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(&[uac2], Vec::new(), source);
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(96_000));
        assert!(!plan.requires_resampling);
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::Candidate);
    }

    #[test]
    fn source_rate_is_preferred_when_the_dac_advertises_it() {
        let source = SourcePcm { sample_rate: 48_000, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(&[format(44_100, 24, 3), format(48_000, 24, 3)], Vec::new(), source);
        assert_eq!(plan.output_sample_rate, Some(48_000));
    }

    #[test]
    fn confirmed_uac2_clock_rate_forces_48khz_without_losing_source_conversion_metadata() {
        let mut only_48k = format(48_000, 16, 2);
        only_48k.sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats_with_rate(
            &[only_48k],
            Vec::new(),
            source,
            Some(48_000),
        );
        assert!(plan.ok);
        assert_eq!(plan.source_sample_rate, 96_000);
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert_eq!(plan.output_valid_bits, Some(16));
        assert!(plan.requires_resampling);
        assert!(plan.requires_bit_depth_reduction);
        assert_eq!(plan.rate_authority, Some("uac2_clock_range"));
    }

    #[test]
    fn confirmed_uac2_rate_selects_best_precision_at_that_rate_for_reference_dacs() {
        let mut dac1 = [
            format(44_100, 16, 2),
            format(48_000, 16, 2),
            format(44_100, 24, 3),
            format(48_000, 24, 3),
        ];
        for alternate in &mut dac1 {
            alternate.sample_rates.clear();
        }
        let mut dac2 = [format(48_000, 16, 2)];
        dac2[0].sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };

        let first = plan_from_usb_formats_with_rate(&dac1, Vec::new(), source, Some(48_000));
        assert!(first.ok);
        assert_eq!(first.output_sample_rate, Some(48_000));
        assert_eq!(first.output_valid_bits, Some(24));
        assert!(first.requires_resampling);
        assert!(!first.requires_bit_depth_conversion);

        let second = plan_from_usb_formats_with_rate(&dac2, Vec::new(), source, Some(48_000));
        assert!(second.ok);
        assert_eq!(second.output_sample_rate, Some(48_000));
        assert_eq!(second.output_valid_bits, Some(16));
        assert!(second.requires_resampling);
        assert!(second.requires_bit_depth_reduction);
    }

    #[test]
    fn rejects_invalid_source_tuple() {
        let source = SourcePcm { sample_rate: 0, channels: 2, valid_bits: 24, sample_format: SourceSampleFormat::Integer };
        let plan = plan_from_usb_formats(&[], Vec::new(), source);
        assert!(!plan.ok);
        assert!(plan.error.is_some());
    }
    #[test]
    fn continuous_uac1_range_selects_source_rate_and_marks_authority() {
        let mut continuous = format(48_000, 24, 3);
        continuous.protocol = 0x00;
        continuous.sample_rates.clear();
        continuous.continuous_rate_range = Some((44_100, 96_000));
        continuous.uac1_sampling_frequency_control = Some(true);
        let source = SourcePcm {
            sample_rate: 88_200,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(&[continuous], Vec::new(), source);
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(88_200));
        assert!(!plan.requires_resampling);
        assert_eq!(plan.rate_authority, Some("descriptor_continuous"));
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::Candidate);
    }

    #[test]
    fn continuous_uac1_range_clamps_to_nearest_bound_when_source_outside() {
        let mut continuous = format(48_000, 24, 3);
        continuous.protocol = 0x00;
        continuous.sample_rates.clear();
        continuous.continuous_rate_range = Some((44_100, 48_000));
        continuous.uac1_sampling_frequency_control = Some(true);
        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(&[continuous], Vec::new(), source);
        assert!(plan.ok);
        // candidate_rates includes min, max, and clamped source rate
        assert!(plan.output_sample_rate == Some(44_100) || plan.output_sample_rate == Some(48_000));
        assert!(plan.requires_resampling);
        assert_eq!(plan.rate_authority, Some("descriptor_continuous"));
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);
    }



    #[test]
    fn adaptive_usb_pipeline_matches_the_two_reference_dac_capabilities() {
        use crate::pcm_format::{PcmFormat, UsbPcmOutputPipeline, UsbPcmSamples};

        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let dac1 = [
            format(44_100, 16, 2),
            format(48_000, 16, 2),
            format(44_100, 24, 3),
            format(48_000, 24, 3),
        ];
        let dac2 = [format(48_000, 16, 2)];

        let dac1_plan = plan_from_usb_formats(&dac1, Vec::new(), source);
        assert!(dac1_plan.ok);
        assert_eq!(dac1_plan.output_sample_rate, Some(48_000));
        assert_eq!(dac1_plan.output_valid_bits, Some(24));
        assert!(dac1_plan.requires_resampling);
        assert!(!dac1_plan.requires_bit_depth_conversion);
        assert_eq!(dac1_plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);

        let dac2_plan = plan_from_usb_formats(&dac2, Vec::new(), source);
        assert!(dac2_plan.ok);
        assert_eq!(dac2_plan.output_sample_rate, Some(48_000));
        assert_eq!(dac2_plan.output_valid_bits, Some(16));
        assert!(dac2_plan.requires_resampling);
        assert!(dac2_plan.requires_bit_depth_reduction);
        assert_eq!(dac2_plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);

        let source_samples = UsbPcmSamples::S24(
            (0..4_096)
                .flat_map(|frame| {
                    let sample = if frame % 2 == 0 { 4_194_304 } else { -4_194_304 };
                    [sample, -sample]
                })
                .collect(),
        );

        let render = |plan: &OutputCompatibilityPlan, seed: u64| {
            let output_format = PcmFormat {
                sample_rate: plan.output_sample_rate.unwrap(),
                channels: u16::from(plan.output_channels.unwrap()),
                valid_bits: plan.output_valid_bits.unwrap(),
                subslot_bytes: plan.output_subslot_bytes.unwrap(),
                little_endian: true,
            };
            let mut pipeline = UsbPcmOutputPipeline::new(
                source.sample_rate,
                source.valid_bits,
                1,
                output_format,
                1,
                seed,
            )
            .unwrap();
            let mut bytes = pipeline.process(&source_samples).unwrap();
            bytes.extend(pipeline.finish().unwrap());
            bytes
        };

        let dac1_bytes = render(&dac1_plan, 0xD1);
        let dac2_bytes = render(&dac2_plan, 0xD2);
        let expected_output_frames = 2_048;
        assert_eq!(dac1_bytes.len(), expected_output_frames * 2 * 3);
        assert_eq!(dac2_bytes.len(), expected_output_frames * 2 * 2);
        assert!(dac1_bytes.as_chunks::<6>().0.len() == expected_output_frames);
        assert!(dac2_bytes.as_chunks::<4>().0.len() == expected_output_frames);
    }


    #[test]
    fn uac3_without_as_sample_rate_list_uses_provisional_clock_candidate() {
        let mut uac3 = format(48_000, 24, 3);
        uac3.protocol = 0x30;
        uac3.sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 96_000,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats(&[uac3], Vec::new(), source);
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(96_000));
        assert_eq!(plan.rate_authority, Some("provisional_uac3_clock"));
        assert!(plan.warnings.iter().any(|warning| warning.contains("provisional until Clock Source GET_RANGE")));
    }

    #[test]
    fn confirmed_uac3_clock_rate_is_preserved_by_the_compatibility_planner() {
        let mut uac3 = format(48_000, 24, 3);
        uac3.protocol = 0x30;
        uac3.sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 44_100,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats_with_rate(&[uac3], Vec::new(), source, Some(48_000));
        assert!(plan.ok);
        assert_eq!(plan.source_sample_rate, 44_100);
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert!(plan.requires_resampling);
        assert_eq!(plan.rate_authority, Some("uac3_clock_range"));
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);
    }

    #[test]
    fn confirmed_48khz_only_dac_resamples_44khz_source_to_exact_clock_rate() {
        use crate::pcm_format::{PcmFormat, UsbPcmOutputPipeline, UsbPcmSamples};

        let mut only_48k = format(48_000, 24, 3);
        only_48k.protocol = 0x20;
        only_48k.sample_rates.clear();
        let source = SourcePcm {
            sample_rate: 44_100,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let plan = plan_from_usb_formats_with_rate(&[only_48k], Vec::new(), source, Some(48_000));
        assert!(plan.ok);
        assert_eq!(plan.output_sample_rate, Some(48_000));
        assert!(plan.requires_resampling);
        assert_eq!(plan.bit_perfect, BitPerfectAssessment::NotBitPerfect);

        let output_format = PcmFormat {
            sample_rate: 48_000,
            channels: 2,
            valid_bits: 24,
            subslot_bytes: 3,
            little_endian: true,
        };
        let samples = UsbPcmSamples::S24(vec![0; 4_410 * 2]);
        let mut pipeline = UsbPcmOutputPipeline::new(
            source.sample_rate, source.valid_bits, 1, output_format, 1, 0x484B,
        ).unwrap();
        assert!(pipeline.is_resampling());
        assert!(!pipeline.is_passthrough());
        let mut bytes = pipeline.process(&samples).unwrap();
        bytes.extend(pipeline.finish().unwrap());
        assert_eq!(bytes.len() % 6, 0);
        let output_frames = bytes.len() / 6;
        assert!((4_790..=4_810).contains(&output_frames), "unexpected output frame count: {output_frames}");
    }

    #[test]
    fn multi_rate_uac2_output_uses_confirmed_rate_and_skips_resampling_when_source_matches() {
        let source = SourcePcm {
            sample_rate: 44_100,
            channels: 2,
            valid_bits: 24,
            sample_format: SourceSampleFormat::Integer,
        };
        let mut alternates = [format(44_100, 24, 3), format(48_000, 24, 3)];
        for alternate in &mut alternates {
            alternate.protocol = 0x20;
            alternate.sample_rates.clear();
        }
        let native_rate = plan_from_usb_formats_with_rate(&alternates, Vec::new(), source, Some(44_100));
        assert!(native_rate.ok);
        assert_eq!(native_rate.output_sample_rate, Some(44_100));
        assert!(!native_rate.requires_resampling);
        assert_eq!(native_rate.bit_perfect, BitPerfectAssessment::Candidate);

        let alternate_rate = plan_from_usb_formats_with_rate(&alternates, Vec::new(), source, Some(48_000));
        assert!(alternate_rate.ok);
        assert_eq!(alternate_rate.output_sample_rate, Some(48_000));
        assert!(alternate_rate.requires_resampling);
        assert_eq!(alternate_rate.bit_perfect, BitPerfectAssessment::NotBitPerfect);
    }


    #[test]
    fn captured_uac1_descriptor_resamples_unsupported_high_rates_to_advertised_48khz() {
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

        let parsed = parse_configuration_descriptors(&descriptors);
        assert_eq!(parsed.uac_version, Some("UAC1"));
        assert_eq!(parsed.formats.len(), 2);
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);

        for source_rate in [96_000, 192_000] {
            let source = SourcePcm {
                sample_rate: source_rate,
                channels: 2,
                valid_bits: 24,
                sample_format: SourceSampleFormat::Integer,
            };
            let plan = plan_from_usb_formats(&parsed.formats, parsed.warnings.clone(), source);
            assert!(plan.ok, "source rate {source_rate}: {:?}", plan.error);
            assert_eq!(plan.output_sample_rate, Some(48_000));
            assert_eq!(plan.output_valid_bits, Some(24));
            assert_eq!(plan.output_subslot_bytes, Some(3));
            assert_eq!(plan.interface_number, Some(1));
            assert_eq!(plan.alternate_setting, Some(1));
            assert_eq!(plan.endpoint_address, Some(0x02));
            assert!(plan.requires_resampling, "source rate {source_rate}");
            assert!(!plan.requires_bit_depth_conversion, "source rate {source_rate}");
            assert_eq!(plan.rate_authority, Some("descriptor_discrete"));
        }
    }

}
