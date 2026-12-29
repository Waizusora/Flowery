//! ReplayGain metadata parsing and gain planning.
//!
//! This module provides deterministic ReplayGain parsing and planning for Android's
//! AAudio PCM path. USB Direct bypasses this gain stage; bit-perfect eligibility is determined by the separate output compatibility and transport checks.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayGainMode {
    Off,
    Track,
    Album,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ReplayGainMetadata {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReplayGainSettings {
    pub mode: ReplayGainMode,
    pub track_preamp_db: f32,
    pub album_preamp_db: f32,
    pub non_replaygain_preamp_db: f32,
    pub prevent_clipping: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReplayGainPlan {
    pub gain_db: f32,
    pub linear_gain: f32,
    pub peak_limit_applied: bool,
}

impl Default for ReplayGainSettings {
    fn default() -> Self {
        Self {
            mode: ReplayGainMode::Off,
            track_preamp_db: 0.0,
            album_preamp_db: 0.0,
            non_replaygain_preamp_db: 0.0,
            prevent_clipping: true,
        }
    }
}

fn parse_db(value: &str) -> Option<f32> {
    let normalized = value.trim().trim_end_matches("dB").trim();
    let parsed = normalized.parse::<f32>().ok()?;
    (parsed.is_finite() && (-60.0..=24.0).contains(&parsed)).then_some(parsed)
}

fn parse_peak(value: &str) -> Option<f32> {
    let parsed = value.trim().parse::<f32>().ok()?;
    (parsed.is_finite() && parsed > 0.0 && parsed <= 16.0).then_some(parsed)
}

impl ReplayGainMetadata {
    /// Parse the canonical ReplayGain text values (for example ID3 TXXX,
    /// Vorbis comments, or MP4 freeform atoms) after container-specific
    /// metadata extraction has normalized their keys.
    pub fn from_values(
        track_gain: Option<&str>,
        track_peak: Option<&str>,
        album_gain: Option<&str>,
        album_peak: Option<&str>,
    ) -> Self {
        Self {
            track_gain_db: track_gain.and_then(parse_db),
            track_peak: track_peak.and_then(parse_peak),
            album_gain_db: album_gain.and_then(parse_db),
            album_peak: album_peak.and_then(parse_peak),
        }
    }

    pub fn plan(&self, settings: ReplayGainSettings) -> ReplayGainPlan {
        if settings.mode == ReplayGainMode::Off {
            return ReplayGainPlan {
                gain_db: 0.0,
                linear_gain: 1.0,
                peak_limit_applied: false,
            };
        }

        let (tag_gain, tag_peak, replaygain_preamp) = match settings.mode {
            ReplayGainMode::Off => unreachable!(),
            ReplayGainMode::Track => (
                self.track_gain_db,
                self.track_peak,
                settings.track_preamp_db,
            ),
            ReplayGainMode::Album => (
                self.album_gain_db.or(self.track_gain_db),
                self.album_peak.or(self.track_peak),
                settings.album_preamp_db,
            ),
        };

        // ReplayGain preamps only modify files with a usable gain tag. Files without
        // a gain tag use their independent fallback preamp instead.
        let (gain_source, preamp) = match tag_gain {
            Some(_) => ("metadata", replaygain_preamp),
            None => ("fallback", settings.non_replaygain_preamp_db),
        };
        let mut gain_db = tag_gain.unwrap_or(0.0) + finite_preamp(preamp);
        let mut peak_limit_applied = false;
        if settings.prevent_clipping {
            if let Some(peak) = tag_peak {
                // A peak below 1.0 still permits positive gain; a peak above
                // 1.0 reduces the available headroom accordingly.
                let maximum_gain_db = -20.0 * peak.log10();
                if gain_db > maximum_gain_db {
                    gain_db = maximum_gain_db;
                    peak_limit_applied = true;
                }
            }
        }

        let linear_gain = 10.0_f32.powf(gain_db / 20.0);
        let _ = gain_source; // Kept explicit to make the selected path auditable while planning.
        ReplayGainPlan {
            gain_db,
            linear_gain,
            peak_limit_applied,
        }
    }
}

fn finite_preamp(value: f32) -> f32 {
    if value.is_finite() { value.clamp(-24.0, 24.0) } else { 0.0 }
}

/// Convert the Android preference boundary into validated native settings.
/// The UI currently limits preamp to +/-12 dB; enforce the same contract here.
#[cfg(any(target_os = "android", test))]
pub fn settings_from_native_values(
    mode: i32,
    track_preamp_db: f32,
    album_preamp_db: f32,
    non_replaygain_preamp_db: f32,
    prevent_clipping: bool,
) -> Result<ReplayGainSettings, &'static str> {
    let mode = match mode {
        0 => ReplayGainMode::Off,
        1 => ReplayGainMode::Track,
        2 => ReplayGainMode::Album,
        _ => return Err("ReplayGain mode must be 0 (off), 1 (track), or 2 (album)"),
    };
    if !track_preamp_db.is_finite() || !album_preamp_db.is_finite() || !non_replaygain_preamp_db.is_finite() {
        return Err("ReplayGain preamp values must be finite");
    }
    Ok(ReplayGainSettings {
        mode,
        track_preamp_db: track_preamp_db.clamp(-12.0, 12.0),
        album_preamp_db: album_preamp_db.clamp(-12.0, 12.0),
        non_replaygain_preamp_db: non_replaygain_preamp_db.clamp(-12.0, 12.0),
        prevent_clipping,
    })
}

/// Process-wide playback preference. USB Direct deliberately never reads this setting.
#[cfg(any(target_os = "android", test))]
static SETTINGS: std::sync::OnceLock<std::sync::RwLock<ReplayGainSettings>> = std::sync::OnceLock::new();

#[cfg(any(target_os = "android", test))]
pub fn settings() -> ReplayGainSettings {
    *SETTINGS.get_or_init(|| std::sync::RwLock::new(ReplayGainSettings::default()))
        .read().unwrap_or_else(|error| error.into_inner())
}

#[cfg(any(target_os = "android", test))]
pub fn set_settings(value: ReplayGainSettings) {
    *SETTINGS.get_or_init(|| std::sync::RwLock::new(ReplayGainSettings::default()))
        .write().unwrap_or_else(|error| error.into_inner()) = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(mode: ReplayGainMode) -> ReplayGainSettings {
        ReplayGainSettings {
            mode,
            ..ReplayGainSettings::default()
        }
    }

    #[test]
    fn parses_standard_replaygain_values() {
        let metadata = ReplayGainMetadata::from_values(
            Some("-7.25 dB"),
            Some("0.891251"),
            Some("-6.00 dB"),
            Some("0.95"),
        );
        assert_eq!(metadata.track_gain_db, Some(-7.25));
        assert_eq!(metadata.track_peak, Some(0.891251));
        assert_eq!(metadata.album_gain_db, Some(-6.0));
        assert_eq!(metadata.album_peak, Some(0.95));
    }

    #[test]
    fn rejects_non_finite_and_out_of_range_values() {
        let metadata = ReplayGainMetadata::from_values(
            Some("NaN"),
            Some("inf"),
            Some("99 dB"),
            Some("-0.1"),
        );
        assert_eq!(metadata, ReplayGainMetadata::default());
    }

    #[test]
    fn off_mode_is_unity_gain() {
        let metadata = ReplayGainMetadata::from_values(Some("-8 dB"), Some("0.8"), None, None);
        let plan = metadata.plan(settings(ReplayGainMode::Off));
        assert_eq!(plan.gain_db, 0.0);
        assert_eq!(plan.linear_gain, 1.0);
        assert!(!plan.peak_limit_applied);
    }

    #[test]
    fn track_mode_uses_track_gain_and_preamp() {
        let metadata = ReplayGainMetadata::from_values(Some("-8 dB"), Some("0.5"), None, None);
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Track,
            track_preamp_db: 2.0,
            ..ReplayGainSettings::default()
        });
        assert!((plan.gain_db - -6.0).abs() < 0.0001);
        assert!((plan.linear_gain - 10.0_f32.powf(-6.0 / 20.0)).abs() < 0.0001);
    }

    #[test]
    fn album_mode_falls_back_to_track_tags_when_album_tags_are_missing() {
        let metadata = ReplayGainMetadata::from_values(Some("-5 dB"), Some("0.9"), None, None);
        let plan = metadata.plan(settings(ReplayGainMode::Album));
        assert!((plan.gain_db - -5.0).abs() < 0.0001);
    }

    #[test]
    fn peak_prevention_limits_positive_gain() {
        let metadata = ReplayGainMetadata::from_values(Some("6 dB"), Some("1.2"), None, None);
        let plan = metadata.plan(settings(ReplayGainMode::Track));
        let expected = -20.0 * 1.2_f32.log10();
        assert!(plan.peak_limit_applied);
        assert!((plan.gain_db - expected).abs() < 0.0001);
        assert!(plan.linear_gain * 1.2 <= 1.0001);
    }

    #[test]
    fn album_mode_prefers_album_values_and_applies_album_preamp() {
        let metadata = ReplayGainMetadata::from_values(
            Some("-8 dB"), Some("0.9"), Some("-5 dB"), Some("1.1"),
        );
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Album,
            album_preamp_db: 1.0,
            prevent_clipping: false,
            ..ReplayGainSettings::default()
        });
        assert!((plan.gain_db - -4.0).abs() < 0.0001);
        assert!((plan.linear_gain - 10.0_f32.powf(-4.0 / 20.0)).abs() < 0.0001);
        assert!(!plan.peak_limit_applied);
    }

    #[test]
    fn album_mode_falls_back_to_track_peak_for_clipping_protection() {
        let metadata = ReplayGainMetadata::from_values(
            Some("6 dB"), Some("1.2"), None, None,
        );
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Album,
            prevent_clipping: true,
            ..ReplayGainSettings::default()
        });
        let expected = -20.0 * 1.2_f32.log10();
        assert!(plan.peak_limit_applied);
        assert!((plan.gain_db - expected).abs() < 0.0001);
        assert!(plan.linear_gain * 1.2 <= 1.0001);
    }

    #[test]
    fn process_settings_round_trip_preserves_validated_preferences() {
        let settings = super::settings_from_native_values(1, 3.5, -2.0, 0.0, false).unwrap();
        super::set_settings(settings);
        assert_eq!(super::settings(), settings);
    }

    #[test]
    fn native_settings_validate_mode_finiteness_and_ui_preamp_bounds() {
        let settings = super::settings_from_native_values(2, 18.0, -18.0, 0.0, false).unwrap();
        assert_eq!(settings.mode, ReplayGainMode::Album);
        assert_eq!(settings.track_preamp_db, 12.0);
        assert_eq!(settings.album_preamp_db, -12.0);
        assert_eq!(settings.non_replaygain_preamp_db, 0.0);
        assert!(!settings.prevent_clipping);
        assert!(super::settings_from_native_values(3, 0.0, 0.0, true).is_err());
        assert!(super::settings_from_native_values(1, f32::NAN, 0.0, 0.0, true).is_err());
        assert!(super::settings_from_native_values(1, 0.0, f32::INFINITY, 0.0, true).is_err());
    }

    #[test]
    fn files_without_gain_metadata_use_only_non_replaygain_preamp() {
        let metadata = ReplayGainMetadata::default();
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Track,
            track_preamp_db: 12.0,
            album_preamp_db: 12.0,
            non_replaygain_preamp_db: 0.0,
            ..ReplayGainSettings::default()
        });
        assert_eq!(plan.gain_db, 0.0);
        assert_eq!(plan.linear_gain, 1.0);
    }

    #[test]
    fn non_replaygain_preamp_is_used_when_gain_tag_is_missing() {
        let metadata = ReplayGainMetadata::default();
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Album,
            track_preamp_db: 12.0,
            album_preamp_db: 12.0,
            non_replaygain_preamp_db: 3.0,
            prevent_clipping: false,
        });
        assert_eq!(plan.gain_db, 3.0);
    }

    #[test]
    fn replaygain_preamp_is_used_when_gain_metadata_exists() {
        let metadata = ReplayGainMetadata::from_values(Some("-5 dB"), None, None, None);
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Track,
            track_preamp_db: 2.0,
            non_replaygain_preamp_db: 9.0,
            prevent_clipping: false,
            ..ReplayGainSettings::default()
        });
        assert_eq!(plan.gain_db, -3.0);
    }

    #[test]
    fn preamp_is_bounded_and_non_finite_values_are_ignored() {
        let metadata = ReplayGainMetadata::from_values(None, None, None, None);
        let plan = metadata.plan(ReplayGainSettings {
            mode: ReplayGainMode::Track,
            track_preamp_db: f32::INFINITY,
            ..ReplayGainSettings::default()
        });
        assert_eq!(plan.gain_db, 0.0);
    }
}

