use jni::objects::{JClass, JString};
use jni::sys::{jlong, jstring};
use jni::{Env, EnvUnowned, errors::ThrowRuntimeExAndDefault};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

const LRCLIB_USER_AGENT: &str = "Flowery/0.1.0 (https://github.com/Waizusora/Flowery)";
static LRCLIB_HTTP_CLIENT: OnceLock<ureq::Agent> = OnceLock::new();

fn lrclib_http_client() -> &'static ureq::Agent {
    LRCLIB_HTTP_CLIENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_recv_body(Some(Duration::from_secs(12)))
            .http_status_as_error(false)
            .build();
        config.into()
    })
}

fn lrclib_request(url: &str) -> Result<String, String> {
    let mut response = lrclib_http_client().get(url).header("User-Agent", LRCLIB_USER_AGENT).call()
        .map_err(|error| format!("LRCLIB request failed: {error}"))?;
    let status = response.status().as_u16();
    let retry_after = response.headers().get("Retry-After")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("not provided")
        .to_owned();
    let body = response.body_mut().read_to_string()
        .map_err(|error| format!("Unable to read LRCLIB response: {error}"))?;
    if !(200..300).contains(&status) {
        return Err(format!("LRCLIB returned HTTP {status} (Retry-After: {retry_after}): {body}"));
    }
    Ok(body)
}

fn throw_error(env: &mut Env<'_>, message: String) -> jstring {
    let _ = crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", message);
    std::ptr::null_mut()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeSearchLyrics<'local>(
    mut unowned_env: EnvUnowned<'local>, _class: JClass<'local>, query: JString<'local>,
) -> jstring {
    let query: String = unowned_env.with_env(|env| -> jni::errors::Result<String> {
        match query.try_to_string(env) {
            Ok(value) => Ok(value),
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string())?;
                Ok(String::new())
            }
        }
    }).resolve::<ThrowRuntimeExAndDefault>();
    let query = query.trim();
    if query.is_empty() { return unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok(throw_error(env, "Lyrics search query cannot be empty".to_string()))
    }).resolve::<ThrowRuntimeExAndDefault>(); }
    let encoded = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("q", query).finish();
    let url = format!("https://lrclib.net/api/search?{encoded}");
    let body = match lrclib_request(&url) {
        Ok(value) => value,
        Err(error) => return unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
            Ok(throw_error(env, error))
        }).resolve::<ThrowRuntimeExAndDefault>(),
    };
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok(env.new_string(body).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut()))
    }).resolve::<ThrowRuntimeExAndDefault>()
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeGetLyrics<'local>(
    mut unowned_env: EnvUnowned<'local>, _class: JClass<'local>, id: jlong,
) -> jstring {
    if id <= 0 {
        return unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
            Ok(throw_error(env, "Invalid LRCLIB track ID".to_string()))
        }).resolve::<ThrowRuntimeExAndDefault>();
    }
    let url = format!("https://lrclib.net/api/get/{id}");
    let body = match lrclib_request(&url) {
        Ok(value) => value,
        Err(error) => return unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
            Ok(throw_error(env, error))
        }).resolve::<ThrowRuntimeExAndDefault>(),
    };
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        Ok(env.new_string(body).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut()))
    }).resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::lrclib_http_client;

    #[test]
    fn reuses_one_configured_http_agent() {
        assert!(std::ptr::eq(lrclib_http_client(), lrclib_http_client()));
    }
}

#[derive(Deserialize)]
struct LyricsFile {
    plain: Option<String>,
    lines: Option<Vec<LyricsFileLine>>,
}

#[derive(Deserialize)]
struct LyricsFileLine {
    text: String,
    #[serde(default)]
    start_ms: i64,
    #[serde(default)]
    words: Vec<LyricsFileWord>,
}

#[derive(Deserialize)]
struct LyricsFileWord {
    text: String,
    #[serde(default)]
    start_ms: i64,
}

#[derive(Serialize)]
struct ParsedWord {
    #[serde(rename = "timeMs")]
    time_ms: i64,
    text: String,
}

#[derive(Serialize)]
struct ParsedLine {
    #[serde(rename = "timeMs")]
    time_ms: i64,
    text: String,
    words: Vec<ParsedWord>,
    synchronized: bool,
}

fn parse_lyrics_file(content: &str) -> Result<Vec<ParsedLine>, yaml_serde::Error> {
    let document: LyricsFile = yaml_serde::from_str(content)?;
    let mut lines = document.lines.unwrap_or_default().into_iter().map(|line| ParsedLine {
        time_ms: line.start_ms.max(0),
        text: line.text,
        words: line.words.into_iter().map(|word| ParsedWord {
            time_ms: word.start_ms.max(0),
            text: word.text,
        }).collect(),
        synchronized: true,
    }).collect::<Vec<_>>();
    if lines.is_empty() {
        lines = document.plain.unwrap_or_default().lines().map(|line| ParsedLine {
            time_ms: 0,
            text: line.trim_end_matches('\r').to_owned(),
            words: Vec::new(),
            synchronized: false,
        }).collect();
    } else {
        lines.sort_by_key(|line| line.time_ms);
        for line in &mut lines {
            line.words.sort_by_key(|word| word.time_ms);
        }
    }
    Ok(lines)
}

#[no_mangle]
pub extern "system" fn Java_com_waizusora_flowery_NativeAudio_nativeParseLyricsFile<'local>(
    mut unowned_env: EnvUnowned<'local>, _class: JClass<'local>, content: JString<'local>,
) -> jstring {
    unowned_env.with_env(|env| -> jni::errors::Result<jstring> {
        let content: String = match content.try_to_string(env) {
            Ok(value) => value,
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string())?;
                return Ok(std::ptr::null_mut());
            }
        };
        let lines = match parse_lyrics_file(&content) {
            Ok(value) => value,
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", format!("Invalid LRCLIB Lyricsfile YAML: {error}"))?;
                return Ok(std::ptr::null_mut());
            }
        };
        let encoded = match serde_json::to_string(&lines) {
            Ok(value) => value,
            Err(error) => {
                crate::jni_helpers::throw_new(env, "java/lang/IllegalStateException", error.to_string())?;
                return Ok(std::ptr::null_mut());
            }
        };
        Ok(env.new_string(encoded).map(|value| value.into_raw()).unwrap_or(std::ptr::null_mut()))
    }).resolve::<ThrowRuntimeExAndDefault>()
}

#[cfg(test)]
mod tests {
    use super::parse_lyrics_file;

    #[test]
    fn yaml_serde_parses_timed_lyrics_and_sorts_lines_and_words() {
        let input = r#"
lines:
  - text: second
    start_ms: 2000
    words:
      - text: later
        start_ms: 2500
      - text: earlier
        start_ms: 2100
  - text: first
    start_ms: 1000
"#;
        let lines = parse_lyrics_file(input).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "first");
        assert_eq!(lines[1].text, "second");
        assert_eq!(lines[1].words[0].text, "earlier");
        assert_eq!(lines[1].words[1].text, "later");
        assert!(lines.iter().all(|line| line.synchronized));
    }

    #[test]
    fn accepts_lrclib_lyricsfile_metadata_and_word_end_times() {
        let input = r#"
version: '1.0'
metadata:
  title: Still Alive
  artist: Aperture Science Psychoacoustics Laboratories
  duration_ms: 176457
lines:
  - text: This was a triumph.
    start_ms: 290
    end_ms: 3840
    words:
      - text: "This "
        start_ms: 290
        end_ms: 536
      - text: "was "
        start_ms: 536
        end_ms: 784
plain: |
  This was a triumph.
"#;
        let lines = parse_lyrics_file(input).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].time_ms, 290);
        assert_eq!(lines[0].text, "This was a triumph.");
        assert_eq!(lines[0].words[0].text, "This ");
        assert_eq!(lines[0].words[1].time_ms, 536);
        assert!(lines[0].synchronized);
    }

    #[test]
    fn yaml_serde_preserves_plain_lyrics_fallback_and_clamps_negative_time() {
        let input = "plain: |\n  First line\n  Second line\n";
        let lines = parse_lyrics_file(input).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[1].text, "Second line");
        assert!(lines.iter().all(|line| !line.synchronized));

        let timed = parse_lyrics_file("lines:\n  - text: negative\n    start_ms: -50\n").unwrap();
        assert_eq!(timed[0].time_ms, 0);
        assert!(timed[0].synchronized);
    }
}
