use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::{EnvUnowned, errors::ThrowRuntimeExAndDefault};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use crate::library::{is_supported_audio_extension, normalize_playlist_path, normalized_stem};
use crate::playlists::{parse_cue, parse_m3u, parse_pls};

#[derive(Deserialize)]
struct Snapshot { roots: Vec<Root> }
#[derive(Deserialize)]
struct Root { name: String, entries: Vec<Entry> }
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    path: String, name: String, uri: String, mime_type: Option<String>,
    directory: bool, text: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    uri: String, title: String, folder: String, mime_type: Option<String>,
    sidecar_lyrics_uri: Option<String>, cue_start_ms: Option<i64>, cue_end_ms: Option<i64>,
    cue_playlist: Option<String>, playlist_name: Option<String>, playlist_order: Option<usize>,
    artist: Option<String>,
}
#[derive(Serialize)]
struct Catalog { tracks: Vec<Track> }

fn key(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in normalized.split('/') {
        match part.trim() {
            "" | "." => {},
            ".." => { parts.pop()?; },
            value => parts.push(value),
        }
    }
    if parts.is_empty() { None } else { Some(parts.join("/").to_lowercase()) }
}
fn parent(path: &str) -> &str { path.rsplit_once('/').map(|(p, _)| p).unwrap_or("") }
fn folder_for(root: &str, path: &str) -> String {
    let directory = parent(path);
    if directory.is_empty() { root.to_owned() } else { format!("{root}/{directory}") }
}
fn ext(name: &str) -> &str { name.rsplit_once('.').map(|(_, e)| e).unwrap_or("") }
fn lyric_extension_priority(extension: &str) -> Option<usize> {
    match extension.to_ascii_lowercase().as_str() {
        "lrc" => Some(0), "ass" => Some(1), "ssa" => Some(2),
        "vtt" => Some(3), "srt" => Some(4), "ttml" => Some(5),
        "sami" => Some(6), "smi" => Some(7), "txt" => Some(8),
        _ => None,
    }
}
fn lyric_priority(name: &str) -> Option<usize> {
    let extension = ext(name).to_ascii_lowercase();
    if extension == "txt" {
        let stem = normalized_stem(name);
        return lyric_extension_priority(ext(&stem)).or(Some(8));
    }
    lyric_extension_priority(&extension)
}
fn normalized_lyric_stem(name: &str) -> String {
    let stem = normalized_stem(name);
    if ext(name).eq_ignore_ascii_case("txt") && lyric_priority(name).unwrap_or(8) < 8 {
        normalized_stem(&stem)
    } else {
        stem
    }
}

fn cue_start_frame_to_ms(frame: i64) -> i64 {
    let frame = frame.max(0);
    (frame / 75).saturating_mul(1000)
        .saturating_add(((frame % 75) * 1000 + 74) / 75)
}

fn cue_end_frame_to_ms(frame: i64) -> i64 {
    let frame = frame.max(0);
    (frame / 75).saturating_mul(1000)
        .saturating_add((frame % 75) * 1000 / 75)
}

fn resolve<'a>(raw: &str, base: &str, paths: &'a HashMap<String, &'a Entry>,
    uris: &'a HashMap<String, &'a Entry>) -> Option<&'a Entry> {
    let raw = raw.trim().trim_matches('"').replace('\\\\', "/");
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("content://") { return uris.get(&raw).copied(); }
    if lower.starts_with("http://") || lower.starts_with("https://") { return None; }

    if let Some(path) = normalize_playlist_path(&raw) {
        let full = if base.is_empty() { path } else { format!("{base}/{path}") };
        if let Some(item) = key(&full).and_then(|normalized| paths.get(&normalized).copied()) {
            return Some(item);
        }
    }

    // Exported playlists sometimes retain paths from another device or folder
    // layout. Fall back to a basename only when it identifies exactly one
    // indexed audio file; never guess when duplicate filenames are ambiguous.
    let basename = raw.rsplit('/').next()?.trim();
    if basename.is_empty() { return None; }
    let mut matches = paths.values().copied()
        .filter(|entry| entry.name.eq_ignore_ascii_case(basename));
    let item = matches.next()?;
    if matches.next().is_none() { Some(item) } else { None }
}

fn build_root(root: &Root, tracks: &mut Vec<Track>, seen: &mut HashSet<String>) {
    let mut paths = HashMap::new();
    let mut uris = HashMap::new();
    for entry in &root.entries {
        if entry.directory { continue; }
        if let Some(k) = key(&entry.path) { paths.entry(k).or_insert(entry); }
        uris.entry(entry.uri.clone()).or_insert(entry);
    }
    let mut audio: Vec<&Entry> = root.entries.iter()
        .filter(|e| !e.directory && is_supported_audio_extension(ext(&e.name))).collect();
    audio.sort_by_key(|e| e.path.to_lowercase());
    let lyrics: Vec<&Entry> = root.entries.iter()
        .filter(|e| !e.directory && lyric_priority(&e.name).is_some()).collect();
    let mut sidecars = HashMap::new();
    for item in &audio {
        if let Some(lyric) = lyrics.iter()
            .filter(|l| parent(&l.path).eq_ignore_ascii_case(parent(&item.path))
                && normalized_lyric_stem(&l.name) == normalized_stem(&item.name))
            .min_by_key(|l| lyric_priority(&l.name).unwrap_or(usize::MAX)) {
            sidecars.insert(item.uri.clone(), lyric.uri.clone());
        }
    }
    for item in &audio {
        if seen.insert(item.uri.clone()) {
            tracks.push(Track {
                uri: item.uri.clone(),
                title: item.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&item.name).to_owned(),
                folder: folder_for(&root.name, &item.path), mime_type: item.mime_type.clone(),
                sidecar_lyrics_uri: sidecars.get(&item.uri).cloned(),
                cue_start_ms: None, cue_end_ms: None, cue_playlist: None,
                playlist_name: None, playlist_order: None, artist: None,
            });
        }
    }
    let mut sources: Vec<&Entry> = root.entries.iter()
        .filter(|e| !e.directory && e.text.is_some()).collect();
    sources.sort_by_key(|e| e.path.to_lowercase());
    for source in sources {
        let extension = ext(&source.name).to_ascii_lowercase();
        let label = format!("{}/{}", root.name, source.path);
        let base = parent(&source.path);
        if extension == "cue" {
            for cue in parse_cue(source.text.as_deref().unwrap_or_default()).tracks {
                let Some(item) = resolve(&cue.file_name, base, &paths, &uris) else { continue };
                if item.directory || !is_supported_audio_extension(ext(&item.name)) { continue; }
                let identity = format!("{}#cue:{}:{}", item.uri, label, cue.number);
                if !seen.insert(identity) { continue; }
                tracks.push(Track {
                    uri: item.uri.clone(), title: cue.title, folder: folder_for(&root.name, &item.path),
                    mime_type: item.mime_type.clone(), sidecar_lyrics_uri: sidecars.get(&item.uri).cloned(),
                    cue_start_ms: Some(cue_start_frame_to_ms(cue.start_frame)),
                    cue_end_ms: cue.end_frame.map(cue_end_frame_to_ms),
                    cue_playlist: Some(label.clone()), playlist_name: None, playlist_order: None,
                    artist: cue.performer.clone(),
                });
            }
        } else if ["m3u", "m3u8", "pls"].contains(&extension.as_str()) {
            let entries = if extension == "pls" { parse_pls(source.text.as_deref().unwrap_or_default()) }
                else { parse_m3u(source.text.as_deref().unwrap_or_default()) };
            for (index, entry) in entries.into_iter().enumerate() {
                let Some(item) = resolve(&entry.path, base, &paths, &uris) else { continue };
                if item.directory || !is_supported_audio_extension(ext(&item.name)) { continue; }
                let identity = format!("{}#playlist:{}:{}", item.uri, label, index);
                if !seen.insert(identity) { continue; }
                tracks.push(Track {
                    uri: item.uri.clone(),
                    title: entry.title.filter(|v| !v.trim().is_empty()).unwrap_or_else(||
                        item.name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&item.name).to_owned()),
                    folder: folder_for(&root.name, &item.path), mime_type: item.mime_type.clone(),
                    sidecar_lyrics_uri: sidecars.get(&item.uri).cloned(), cue_start_ms: None,
                    cue_end_ms: None, cue_playlist: None, playlist_name: Some(label.clone()),
                    playlist_order: Some(index), artist: None,
                });
            }
        }
    }
}

fn build(snapshot: Snapshot) -> Catalog {
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    for root in &snapshot.roots { build_root(root, &mut tracks, &mut seen); }
    Catalog { tracks }
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeBuildLibraryCatalog<'local>(
    mut unowned_env: EnvUnowned<'local>, _class: JClass<'local>, input: JString<'local>,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        let input: String = match input.try_to_string(env) {
            Ok(value) => value,
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error.to_string())?;
                return Ok(std::ptr::null_mut());
            }
        };
        let result = match serde_json::from_str::<Snapshot>(&input) {
            Ok(snapshot) => serde_json::to_string(&build(snapshot)).map_err(|error| error.to_string()),
            Err(error) => Err(error.to_string()),
        };
        match result {
            Ok(value) => Ok(env.new_string(value).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut())),
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalArgumentException", error)?;
                Ok(std::ptr::null_mut())
            }
        }
    }).resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::{build, cue_end_frame_to_ms, cue_start_frame_to_ms, Snapshot};

    #[test]
    fn cue_frame_conversion_rounds_starts_up_and_ends_down() {
        assert_eq!(cue_start_frame_to_ms(0), 0);
        assert_eq!(cue_start_frame_to_ms(1), 14);
        assert_eq!(cue_start_frame_to_ms(2), 27);
        assert_eq!(cue_start_frame_to_ms(74), 987);
        assert_eq!(cue_start_frame_to_ms(75), 1_000);

        assert_eq!(cue_end_frame_to_ms(0), 0);
        assert_eq!(cue_end_frame_to_ms(1), 13);
        assert_eq!(cue_end_frame_to_ms(2), 26);
        assert_eq!(cue_end_frame_to_ms(74), 986);
        assert_eq!(cue_end_frame_to_ms(75), 1_000);
    }

    #[test]
    fn cue_frame_conversion_is_non_negative_and_safe_for_large_values() {
        assert_eq!(cue_start_frame_to_ms(-1), 0);
        assert_eq!(cue_end_frame_to_ms(-1), 0);
        assert!(cue_start_frame_to_ms(i64::MAX) >= cue_end_frame_to_ms(i64::MAX));
    }

    #[test]
    fn matches_supported_subtitle_sidecar_when_no_lrc_exists() {
        let input = r#"{"roots":[{"name":"Music","entries":[
            {"path":"Album/song.flac","name":"song.flac","uri":"content://song","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/SONG.vtt","name":"SONG.vtt","uri":"content://vtt","mimeType":"text/vtt","directory":false,"text":null}
        ]}]}"#;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());
        assert_eq!(catalog.tracks.len(), 1);
        assert_eq!(catalog.tracks[0].sidecar_lyrics_uri.as_deref(), Some("content://vtt"));
    }

    #[test]
    fn matches_legacy_appended_txt_sidecar_and_preserves_its_priority() {
        let input = r#"{"roots":[{"name":"Music","entries":[
            {"path":"Album/song.flac","name":"song.flac","uri":"content://song","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/song.vtt.txt","name":"song.vtt.txt","uri":"content://vtt-legacy","mimeType":"text/plain","directory":false,"text":null}
        ]}]}"#;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());
        assert_eq!(catalog.tracks.len(), 1);
        assert_eq!(catalog.tracks[0].sidecar_lyrics_uri.as_deref(), Some("content://vtt-legacy"));
    }

    #[test]
    fn matches_sidecars_by_directory_and_builds_playlist_and_cue_tracks() {
        let input = r##"{"roots":[{"name":"Music","entries":[
            {"path":"Album/list.m3u","name":"list.m3u","uri":"content://list","mimeType":null,"directory":false,"text":"#EXTM3U\n#EXTINF:1,First\nsong.flac\n"},
            {"path":"Album/disc.cue","name":"disc.cue","uri":"content://cue","mimeType":null,"directory":false,"text":"FILE \"disc.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"Intro\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 01:00:00\n"},
            {"path":"Album/song.flac","name":"song.flac","uri":"content://song","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/SONG.lrc","name":"SONG.lrc","uri":"content://lyric","mimeType":"text/plain","directory":false,"text":null},
            {"path":"Album/song.vtt","name":"song.vtt","uri":"content://lyric-vtt","mimeType":"text/vtt","directory":false,"text":null},
            {"path":"Album/disc.flac","name":"disc.flac","uri":"content://disc","mimeType":"audio/flac","directory":false,"text":null}
        ]}]}"##;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());
        assert_eq!(catalog.tracks.len(), 5);
        assert_eq!(catalog.tracks[0].folder, "Music/Album");
        assert_eq!(catalog.tracks[1].folder, "Music/Album");
        assert_eq!(catalog.tracks[1].sidecar_lyrics_uri.as_deref(), Some("content://lyric"));
        assert_eq!(catalog.tracks[2].title, "Intro");
        assert_eq!(catalog.tracks[2].cue_end_ms, Some(60_000));
        assert_eq!(catalog.tracks[3].cue_start_ms, Some(60_000));
        assert_eq!(catalog.tracks[4].title, "First");
    }

    #[test]
    fn expands_all_m3u_and_pls_entries_in_original_order() {
        let input = r##"{"roots":[{"name":"Music","entries":[
            {"path":"Album/list.m3u","name":"list.m3u","uri":"content://m3u","mimeType":null,"directory":false,"text":"#EXTM3U\n#EXTINF:235,First title\n01.flac\n#EXTINF:281,Second title\n02.flac\n#EXTINF:250,Third title\n03.flac\n#EXTINF:234,Fourth title\n04.flac\n"},
            {"path":"Album/list.pls","name":"list.pls","uri":"content://pls","mimeType":null,"directory":false,"text":"[playlist]\nFile1=01.flac\nTitle1=First title\nLength1=235\nFile2=02.flac\nTitle2=Second title\nLength2=281\nFile3=03.flac\nTitle3=Third title\nLength3=250\nFile4=04.flac\nTitle4=Fourth title\nLength4=234\nNumberOfEntries=4\nVersion=2\n"},
            {"path":"Album/01.flac","name":"01.flac","uri":"content://track/1","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/02.flac","name":"02.flac","uri":"content://track/2","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/03.flac","name":"03.flac","uri":"content://track/3","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/04.flac","name":"04.flac","uri":"content://track/4","mimeType":"audio/flac","directory":false,"text":null}
        ]}]}"##;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());

        let m3u_tracks: Vec<_> = catalog.tracks.iter()
            .filter(|track| track.playlist_name.as_deref().is_some_and(|name| name.ends_with(".m3u")))
            .collect();
        let pls_tracks: Vec<_> = catalog.tracks.iter()
            .filter(|track| track.playlist_name.as_deref().is_some_and(|name| name.ends_with(".pls")))
            .collect();

        assert_eq!(m3u_tracks.len(), 4);
        assert_eq!(pls_tracks.len(), 4);
        for (index, expected_title) in ["First title", "Second title", "Third title", "Fourth title"].iter().enumerate() {
            assert_eq!(m3u_tracks[index].title, *expected_title);
            assert_eq!(m3u_tracks[index].playlist_order, Some(index));
            assert_eq!(pls_tracks[index].title, *expected_title);
            assert_eq!(pls_tracks[index].playlist_order, Some(index));
        }
    }

    #[test]
    fn resolves_m3u_and_pls_entries_by_unique_filename_when_export_paths_differ() {
        let input = r##"{"roots":[{"name":"Music","entries":[
            {"path":"Album/list.m3u","name":"list.m3u","uri":"content://m3u","mimeType":null,"directory":false,"text":"#EXTM3U\nold-device/01.flac\nold-device/02.flac\n"},
            {"path":"Album/list.pls","name":"list.pls","uri":"content://pls","mimeType":null,"directory":false,"text":"[playlist]\nFile1=/storage/old/03.flac\nTitle1=Third\nFile2=C:/Music/old/04.flac\nTitle2=Fourth\n"},
            {"path":"Album/01.flac","name":"01.flac","uri":"content://track/1","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/02.flac","name":"02.flac","uri":"content://track/2","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/03.flac","name":"03.flac","uri":"content://track/3","mimeType":"audio/flac","directory":false,"text":null},
            {"path":"Album/04.flac","name":"04.flac","uri":"content://track/4","mimeType":"audio/flac","directory":false,"text":null}
        ]}]}"##;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());

        let m3u_tracks: Vec<_> = catalog.tracks.iter()
            .filter(|track| track.playlist_name.as_deref().is_some_and(|name| name.ends_with(".m3u")))
            .collect();
        let pls_tracks: Vec<_> = catalog.tracks.iter()
            .filter(|track| track.playlist_name.as_deref().is_some_and(|name| name.ends_with(".pls")))
            .collect();

        assert_eq!(m3u_tracks.len(), 2);
        assert_eq!(pls_tracks.len(), 2);
        assert_eq!(m3u_tracks[0].uri, "content://track/1");
        assert_eq!(m3u_tracks[1].uri, "content://track/2");
        assert_eq!(pls_tracks[0].uri, "content://track/3");
        assert_eq!(pls_tracks[1].uri, "content://track/4");
    }

    #[test]
    fn preserves_cue_performer_on_virtual_catalog_tracks() {
        let input = r#"{"roots":[{"name":"Music","entries":[
            {"path":"Album/disc.cue","name":"disc.cue","uri":"content://cue","mimeType":null,"directory":false,"text":"PERFORMER \"Aiyo\"\nTITLE \"Yeah\"\nFILE \"disc.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"Day\"\nINDEX 01 00:00:00\n"},
            {"path":"Album/disc.flac","name":"disc.flac","uri":"content://disc","mimeType":"audio/flac","directory":false,"text":null}
        ]}]}"#;
        let catalog = build(serde_json::from_str::<Snapshot>(input).unwrap());
        let cue_track = catalog.tracks.iter().find(|track| track.cue_playlist.is_some()).unwrap();
        assert_eq!(cue_track.title, "Day");
        assert_eq!(cue_track.artist.as_deref(), Some("Aiyo"));
        assert_eq!(cue_track.uri, "content://disc");
    }
}
