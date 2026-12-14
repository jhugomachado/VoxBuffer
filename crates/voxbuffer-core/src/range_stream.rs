use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub const DEFAULT_STREAM_CHUNK_BYTES: u64 = 1024 * 1024; // 1 MiB per open-ended range chunk

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeResult {
    Full { start: u64, end: u64 },
    Partial { start: u64, end: u64 },
    Invalid,
}

/// Parses an HTTP `Range: bytes=...` header against `total_len`.
/// Open-ended requests (`bytes=start-`) are capped at `DEFAULT_STREAM_CHUNK_BYTES`
/// so large WAV recordings stream smoothly without loading the entire file into RAM.
pub fn parse_range_header(header: Option<&str>, total_len: u64) -> RangeResult {
    if total_len == 0 {
        return RangeResult::Invalid;
    }

    let Some(raw) = header else {
        return RangeResult::Full {
            start: 0,
            end: total_len - 1,
        };
    };

    let trimmed = raw.trim();
    let Some(spec) = trimmed.strip_prefix("bytes=") else {
        return RangeResult::Invalid;
    };

    // Multi-range requests are not needed by HTML5 audio; handle first or reject cleanly.
    let first_range = spec.split(',').next().unwrap_or("").trim();
    let Some((start_str, end_str)) = first_range.split_once('-') else {
        return RangeResult::Invalid;
    };

    if start_str.is_empty() {
        // Suffix range: bytes=-N
        let Ok(suffix_len) = end_str.trim().parse::<u64>() else {
            return RangeResult::Invalid;
        };
        if suffix_len == 0 {
            return RangeResult::Invalid;
        }
        let start = total_len.saturating_sub(suffix_len);
        return RangeResult::Partial {
            start,
            end: total_len - 1,
        };
    }

    let Ok(start) = start_str.trim().parse::<u64>() else {
        return RangeResult::Invalid;
    };
    if start >= total_len {
        return RangeResult::Invalid;
    }

    let end = if end_str.trim().is_empty() {
        (start.saturating_add(DEFAULT_STREAM_CHUNK_BYTES) - 1).min(total_len - 1)
    } else {
        let Ok(parsed_end) = end_str.trim().parse::<u64>() else {
            return RangeResult::Invalid;
        };
        if parsed_end < start {
            return RangeResult::Invalid;
        }
        parsed_end
            .min(total_len - 1)
            .min(start.saturating_add(DEFAULT_STREAM_CHUNK_BYTES * 4) - 1)
    };

    RangeResult::Partial { start, end }
}

pub fn read_file_range(path: &Path, start: u64, end_inclusive: u64) -> io::Result<Vec<u8>> {
    if end_inclusive < start {
        return Ok(Vec::new());
    }
    let len = (end_inclusive - start + 1) as usize;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut buf = vec![0_u8; len];
    let mut total_read = 0;
    while total_read < len {
        let n = file.read(&mut buf[total_read..])?;
        if n == 0 {
            buf.truncate(total_read);
            break;
        }
        total_read += n;
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn parses_open_closed_and_suffix_ranges() {
        assert_eq!(
            parse_range_header(Some("bytes=0-99"), 1000),
            RangeResult::Partial { start: 0, end: 99 }
        );
        assert_eq!(
            parse_range_header(Some("bytes=500-"), 1000),
            RangeResult::Partial {
                start: 500,
                end: 999
            }
        );
        assert_eq!(
            parse_range_header(Some("bytes=-200"), 1000),
            RangeResult::Partial {
                start: 800,
                end: 999
            }
        );
        assert_eq!(
            parse_range_header(Some("bytes=1000-"), 1000),
            RangeResult::Invalid
        );
    }

    #[test]
    fn caps_open_ended_range_chunk_size() {
        let total = 50 * 1024 * 1024;
        assert_eq!(
            parse_range_header(Some("bytes=0-"), total),
            RangeResult::Partial {
                start: 0,
                end: DEFAULT_STREAM_CHUNK_BYTES - 1
            }
        );
    }

    #[test]
    fn reads_exact_byte_slice_from_file() {
        let mut f = NamedTempFile::new().unwrap();
        f.write_all(b"0123456789abcdef").unwrap();
        let data = read_file_range(f.path(), 4, 9).unwrap();
        assert_eq!(&data, b"456789");
    }
}
