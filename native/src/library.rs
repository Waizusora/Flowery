const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "aiff", "aif", "alac", "m4a", "mp4",
    "aac", "ogg", "opus", "oga", "wma", "ape", "wv", "tta", "mka",
    "m4b", "dsf", "dff",
];

pub(crate) fn is_supported_audio_extension(extension: &str) -> bool {
    let normalized = extension.trim().trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_AUDIO_EXTENSIONS.contains(&normalized.as_str())
}

#[cfg(test)]
mod tests {
    use super::is_supported_audio_extension;

    #[test]
    fn recognizes_supported_formats_case_insensitively() {
        for extension in [
            "mp3", "FLAC", ".Wav", "wave", "aiff", "aif", "alac", "m4a",
            "mp4", "aac", "ogg", "opus", "oga", "wma", "ape", "wv",
            "tta", "mka", "m4b", "dsf", "dff",
        ] {
            assert!(is_supported_audio_extension(extension), "{extension}");
        }
    }

    #[test]
    fn rejects_non_audio_and_empty_extensions() {
        for extension in ["", " ", "lrc", "cue", "m3u", "m3u8", "pls", "txt", "flac/"] {
            assert!(!is_supported_audio_extension(extension), "{extension}");
        }
    }

    #[test]
    fn trims_whitespace_and_a_leading_dot() {
        assert!(is_supported_audio_extension(" .FlAc "));
    }
}


pub(crate) fn normalized_stem(name: &str) -> String {
    let name = name.rsplit_once('/').map(|(_, value)| value).unwrap_or(name);
    name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name).trim().to_lowercase()
}

#[cfg(test)]
fn match_sidecar_lyrics(audio_names: &[String], lyric_names: &[String]) -> Vec<i32> {
    use std::collections::HashMap;

    let mut lyric_by_stem = HashMap::<String, usize>::new();
    for (index, name) in lyric_names.iter().enumerate() {
        lyric_by_stem.entry(normalized_stem(name)).or_insert(index);
    }
    audio_names.iter()
        .map(|name| lyric_by_stem.get(&normalized_stem(name)).copied().map(|i| i as i32).unwrap_or(-1))
        .collect()
}

pub(crate) fn normalize_playlist_path(raw: &str) -> Option<String> {
    let path = raw.trim().trim_matches('"').replace('\\', "/");
    let lower = path.to_ascii_lowercase();
    if path.is_empty()
        || path.starts_with('/')
        || path.starts_with("//")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
    {
        return None;
    }
    if lower.starts_with("content://") {
        return Some(path);
    }

    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment.trim() {
            "" | "." => {}
            ".." => segments.push(".."),
            value => segments.push(value),
        }
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::{match_sidecar_lyrics, normalize_playlist_path};

    #[test]
    fn matches_sidecar_lyrics_by_case_insensitive_stem() {
        let audio = vec!["Track.FLAC".to_string(), "live set.mp3".to_string(), "missing.wav".to_string()];
        let lyrics = vec!["track.lrc".to_string(), "LIVE SET.LRC".to_string()];
        assert_eq!(match_sidecar_lyrics(&audio, &lyrics), vec![0, 1, -1]);
    }

    #[test]
    fn keeps_first_duplicate_sidecar_match() {
        let audio = vec!["song.flac".to_string()];
        let lyrics = vec!["song.LRC".to_string(), "SONG.lrc".to_string()];
        assert_eq!(match_sidecar_lyrics(&audio, &lyrics), vec![0]);
    }

    #[test]
    fn normalizes_playlist_paths_without_escaping_root() {
        assert_eq!(normalize_playlist_path(r#"disc\\..\\music\\track.flac"#).as_deref(), Some("disc/../music/track.flac"));
        assert_eq!(normalize_playlist_path("./album/track.flac").as_deref(), Some("album/track.flac"));
        assert_eq!(normalize_playlist_path("../outside.flac").as_deref(), Some("../outside.flac"));
        assert_eq!(normalize_playlist_path("https://example.com/track.flac"), None);
        assert_eq!(normalize_playlist_path("content://media/item/42").as_deref(), Some("content://media/item/42"));
    }
}
