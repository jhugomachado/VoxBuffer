use std::fs;
use std::sync::Arc;

use tauri::http::{header, Request, Response, StatusCode};
use voxbuffer_core::{parse_range_header, read_file_range, validate_session_id, RangeResult};

use crate::AppState;

pub fn extract_session_id(path: &str) -> &str {
    let trimmed = path.trim_matches('/');
    let stripped = trimmed
        .strip_prefix("session/")
        .or_else(|| trimmed.strip_prefix("session%2F"))
        .or_else(|| trimmed.strip_prefix("session%2f"))
        .unwrap_or(trimmed);
    stripped.split('/').next().unwrap_or("")
}

pub fn handle_voxaudio_request(
    state: &Arc<AppState>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    if request.method() == "OPTIONS" {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range")
            .body(Vec::new())
            .unwrap();
    }

    let session_id = extract_session_id(request.uri().path());

    if !validate_session_id(session_id) {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(b"Invalid session id".to_vec())
            .unwrap();
    }

    let output_dir = state.settings.lock().unwrap().output_dir.clone();
    let Ok(wav_path) = voxbuffer_core::resolve_session_audio_path(&output_dir, session_id) else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(b"Audio not found".to_vec())
            .unwrap();
    };

    let content_type = match wav_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp3") => "audio/mpeg",
        _ => "audio/wav",
    };

    let Ok(meta) = fs::metadata(&wav_path) else {
        return Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Vec::new())
            .unwrap();
    };
    let total_len = meta.len();

    let range_header = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());

    match parse_range_header(range_header, total_len) {
        RangeResult::Invalid => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{}", total_len))
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Vec::new())
            .unwrap(),
        RangeResult::Full { start, end } => {
            if request.method() == "HEAD" {
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_LENGTH, total_len.to_string())
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(Vec::new())
                    .unwrap();
            }
            match read_file_range(&wav_path, start, end) {
                Ok(bytes) => Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_LENGTH, bytes.len().to_string())
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(bytes)
                    .unwrap(),
                Err(_) => Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(Vec::new())
                    .unwrap(),
            }
        }
        RangeResult::Partial { start, end } => {
            let chunk_len = end - start + 1;
            if request.method() == "HEAD" {
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {}-{}/{}", start, end, total_len),
                    )
                    .header(header::CONTENT_LENGTH, chunk_len.to_string())
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(Vec::new())
                    .unwrap();
            }
            match read_file_range(&wav_path, start, end) {
                Ok(bytes) => Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {}-{}/{}", start, end, total_len),
                    )
                    .header(header::CONTENT_LENGTH, bytes.len().to_string())
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(bytes)
                    .unwrap(),
                Err(_) => Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(Vec::new())
                    .unwrap(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::extract_session_id;

    #[test]
    fn extracts_session_id_across_encoded_and_bare_paths() {
        assert_eq!(extract_session_id("/20261214_120000_ab12cd"), "20261214_120000_ab12cd");
        assert_eq!(extract_session_id("/session/20261214_120000_ab12cd"), "20261214_120000_ab12cd");
        assert_eq!(extract_session_id("/session%2F20261214_120000_ab12cd"), "20261214_120000_ab12cd");
        assert_eq!(extract_session_id("/session%2f20261214_120000_ab12cd"), "20261214_120000_ab12cd");
    }
}

