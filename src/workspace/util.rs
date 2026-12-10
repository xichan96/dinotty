use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::session::{Session, SessionManager};

use super::types::{DirEntry, SearchMatch};

pub(crate) const MAX_TEXT_PREVIEW: usize = 512 * 1024;
pub(crate) const MAX_DOWNLOAD: u64 = 500 * 1024 * 1024;

macro_rules! try_res {
    ($e:expr) => {
        match $e {
            Ok(v) => v,
            Err(e) => return e,
        }
    };
}
pub(crate) use try_res;

/// One message, one status: the code comes from the status. Prefer
/// [`crate::error::AppError::new`] with a specific code at new call sites.
/// A workspace refusal with a stable code. The code is what lets a client act
/// on the reason instead of the message.
pub(crate) fn ws_err(status: StatusCode, code: &'static str, msg: impl AsRef<str>) -> Response {
    crate::error::AppError::new(status, code, msg.as_ref()).into_response()
}

pub(crate) fn get_session(
    manager: &SessionManager,
    pane_id: &str,
) -> Result<Arc<Session>, Response> {
    manager
        .session(pane_id)
        .ok_or_else(|| ws_err(StatusCode::NOT_FOUND, "pane_not_found", "unknown pane"))
}

pub(crate) fn get_root(manager: &SessionManager, pane_id: &str) -> Result<PathBuf, Response> {
    let session = get_session(manager, pane_id)?;
    let cwd = session.cwd_for_workspace().ok_or_else(|| {
        ws_err(StatusCode::CONFLICT, "cwd_unavailable", "cwd_unavailable_for_backend")
    })?;
    Ok(cwd.canonicalize().unwrap_or(cwd))
}

/// Check if a session is SSH. Returns `Some(session)` if SSH, `None` if local.
pub(crate) fn ssh_session(manager: &SessionManager, pane_id: &str) -> Option<Arc<Session>> {
    let session = manager.session(pane_id)?;
    if session.is_ssh() {
        Some(session)
    } else {
        None
    }
}

pub(crate) fn normalize_join(root: &Path, rel: &str) -> Result<PathBuf, Response> {
    let rel = rel.trim().trim_start_matches('/');
    if rel.split('/').any(|p| p == "..") {
        return Err(ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid path"));
    }
    let mut out = root.to_path_buf();
    for seg in rel.split('/').filter(|s| !s.is_empty() && *s != ".") {
        out.push(seg);
    }
    Ok(out)
}

pub(crate) fn path_must_be_under(root: &Path, candidate: &Path) -> Result<(), Response> {
    let root_canon =
        root.canonicalize().map_err(|_| ws_err(StatusCode::NOT_FOUND, "cwd_unavailable", "cwd"))?;
    let cand_canon = candidate
        .canonicalize()
        .map_err(|_| ws_err(StatusCode::NOT_FOUND, "path_not_found", "path"))?;
    if !cand_canon.starts_with(&root_canon) {
        return Err(ws_err(StatusCode::FORBIDDEN, "outside_workspace", "outside workspace"));
    }
    Ok(())
}

pub(crate) fn rel_from_root(root: &Path, full: &Path) -> Option<String> {
    full.strip_prefix(root).ok().map(|p| p.to_string_lossy().replace('\\', "/"))
}

/// Case-insensitive natural ordering for file names: digit runs compare by
/// numeric value (`file2` < `file10`), every other character by lowercase
/// order.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a: Vec<char> = a.chars().flat_map(char::to_lowercase).collect();
    let b: Vec<char> = b.chars().flat_map(char::to_lowercase).collect();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let a_start = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let a_run = trim_leading_zeros(&a[a_start..i]);
            let b_run = trim_leading_zeros(&b[b_start..j]);
            let ord = a_run.len().cmp(&b_run.len()).then_with(|| a_run.cmp(b_run));
            if ord != Ordering::Equal {
                return ord;
            }
            continue;
        }
        let ord = a[i].cmp(&b[j]);
        if ord != Ordering::Equal {
            return ord;
        }
        i += 1;
        j += 1;
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn trim_leading_zeros(digits: &[char]) -> &[char] {
    let start = digits.iter().position(|c| *c != '0').unwrap_or(digits.len());
    &digits[start..]
}

/// Sort directory entries for display: directories first, then natural,
/// case-insensitive name order.
pub(crate) fn sort_dir_entries(entries: &mut [DirEntry]) {
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| natural_cmp(&a.name, &b.name)));
}

pub(crate) fn validate_entry_name(name: &str) -> Result<&str, Response> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return Err(ws_err(StatusCode::BAD_REQUEST, "invalid_name", "invalid name"));
    }
    if name.contains('/') || name.contains('\\') {
        return Err(ws_err(StatusCode::BAD_REQUEST, "invalid_name", "invalid name"));
    }
    Ok(name)
}

pub(crate) fn parent_dir_must_be_in_workspace(
    root: &Path,
    file_path: &Path,
) -> Result<(), Response> {
    let root_canon =
        root.canonicalize().map_err(|_| ws_err(StatusCode::NOT_FOUND, "cwd_unavailable", "cwd"))?;
    let parent = file_path
        .parent()
        .ok_or_else(|| ws_err(StatusCode::BAD_REQUEST, "invalid_path", "invalid path"))?;
    if !parent.exists() {
        return Err(ws_err(StatusCode::NOT_FOUND, "path_not_found", "parent not found"));
    }
    let parent_canon = parent
        .canonicalize()
        .map_err(|_| ws_err(StatusCode::NOT_FOUND, "path_not_found", "parent not found"))?;
    if !parent_canon.starts_with(&root_canon) {
        return Err(ws_err(StatusCode::FORBIDDEN, "outside_workspace", "outside workspace"));
    }
    Ok(())
}

/// True when `raw` names a user path (`/abs`, `~`, `~/...`) rather than a
/// workspace-relative path. Used by the resolve handlers so `~/notes.md` is
/// expanded instead of being joined under the workspace root.
pub(crate) fn is_user_path(raw: &str) -> bool {
    let raw = raw.trim();
    Path::new(raw).is_absolute() || raw == "~" || raw.starts_with("~/")
}

pub(crate) fn resolve_user_path(home: Option<PathBuf>, raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let Some(path) = expand_temp_token(raw) {
        return path;
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(h) = home.as_ref() {
            return h.join(rest);
        }
    }
    if raw == "~" {
        return home.unwrap_or_else(|| PathBuf::from("/"));
    }
    PathBuf::from(raw)
}

fn expand_temp_token(raw: &str) -> Option<PathBuf> {
    fn env_path(name: &str) -> PathBuf {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map_or_else(std::env::temp_dir, PathBuf::from)
    }

    fn token_remainder<'a>(raw: &'a str, token: &str, case_insensitive: bool) -> Option<&'a str> {
        let matches = if case_insensitive {
            raw.get(..token.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(token))
        } else {
            raw.starts_with(token)
        };
        if !matches {
            return None;
        }

        let rest = &raw[token.len()..];
        if rest.is_empty() {
            Some(rest)
        } else if rest.starts_with('/') || rest.starts_with('\\') {
            Some(rest.trim_start_matches(['/', '\\']))
        } else {
            None
        }
    }

    #[cfg(windows)]
    let tokens = [("%TEMP%", "TEMP", true), ("%TMP%", "TMP", true)];
    #[cfg(not(windows))]
    let tokens = [("$TMPDIR", "TMPDIR", false), ("${TMPDIR}", "TMPDIR", false)];

    for (token, env_name, case_insensitive) in tokens {
        if let Some(rest) = token_remainder(raw, token, case_insensitive) {
            let base = env_path(env_name);
            return Some(if rest.is_empty() { base } else { base.join(rest) });
        }
    }

    None
}

pub(crate) fn path_contains_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, std::path::Component::ParentDir))
}

pub(crate) fn detect_language(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "rs" => "rust",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" | "tsx" => "typescript",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" | "vue" | "svg" => "xml",
        "html" | "htm" => "html",
        "css" | "scss" | "sass" => "css",
        "md" | "markdown" => "markdown",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        _ => "plaintext",
    }
}

/// Return at most `max` leading bytes of `bytes` without splitting a UTF-8
/// code point. When truncation lands inside a multi-byte sequence, back off to
/// the start of that code point so `from_utf8` does not reject the whole file.
pub(crate) fn truncate_utf8_prefix(bytes: &[u8], max: usize) -> &[u8] {
    if bytes.len() <= max {
        return bytes;
    }
    let mut end = max;
    // Every continuation byte is `0b10xxxxxx`; stop once `end` sits on a lead
    // byte (or at the start of the buffer).
    while end > 0 && (bytes[end] & 0xC0) == 0x80 {
        end -= 1;
    }
    &bytes[..end]
}

pub(crate) enum ByteRangeResult {
    Full,
    Partial { start: u64, end: u64 },
    NotSatisfiable,
}

pub(crate) fn resolve_byte_range(range_header: &str, size: u64) -> ByteRangeResult {
    if size == 0 {
        return ByteRangeResult::Full;
    }
    let Some(spec) = range_header.trim().strip_prefix("bytes=") else {
        return ByteRangeResult::Full;
    };
    let first = spec.split(',').next().unwrap_or("").trim();
    if first.is_empty() {
        return ByteRangeResult::Full;
    }
    if let Some(suffix_len_s) = first.strip_prefix('-') {
        if suffix_len_s.is_empty() {
            return ByteRangeResult::Full;
        }
        let Ok(suffix_len) = suffix_len_s.parse::<u64>() else {
            return ByteRangeResult::Full;
        };
        if suffix_len == 0 {
            return ByteRangeResult::NotSatisfiable;
        }
        let start = size.saturating_sub(suffix_len);
        let end = size - 1;
        return ByteRangeResult::Partial { start, end };
    }
    let Some((from_s, to_s)) = first.split_once('-') else {
        return ByteRangeResult::Full;
    };
    let start = if from_s.is_empty() {
        0u64
    } else {
        let Ok(v) = from_s.parse::<u64>() else {
            return ByteRangeResult::Full;
        };
        v
    };
    let end = if to_s.is_empty() {
        size - 1
    } else {
        let Ok(v) = to_s.parse::<u64>() else {
            return ByteRangeResult::Full;
        };
        v
    };
    if start >= size {
        return ByteRangeResult::NotSatisfiable;
    }
    let end = end.min(size - 1);
    if end < start {
        return ByteRangeResult::NotSatisfiable;
    }
    ByteRangeResult::Partial { start, end }
}

pub(crate) fn media_kind(path: &Path) -> Option<(&'static str, &'static str)> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    Some(match ext.as_str() {
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "gif" => ("image", "image/gif"),
        "webp" => ("image", "image/webp"),
        // SVG is editable text with a preview toggle, not a media kind.
        "mp4" | "m4v" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        "mov" => ("video", "video/quicktime"),
        "ogv" => ("video", "video/ogg"),
        "3gp" | "3gpp" => ("video", "video/3gpp"),
        "mkv" => ("video", "video/x-matroska"),
        "mp3" => ("audio", "audio/mpeg"),
        "wav" => ("audio", "audio/wav"),
        "ogg" | "oga" => ("audio", "audio/ogg"),
        "m4a" => ("audio", "audio/mp4"),
        "flac" => ("audio", "audio/flac"),
        "pdf" => ("pdf", "application/pdf"),
        // html/htm handled as text with preview toggle
        _ => return None,
    })
}

pub(crate) fn skip_text_preview(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    matches!(ext.as_str(), "cube" | "lut" | "3dl" | "dat")
}

pub(crate) fn office_kind(path: &Path) -> Option<(&'static str, &'static str)> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    Some(match ext.as_str() {
        "doc" => ("office", "application/msword"),
        "docx" => {
            ("office", "application/vnd.openxmlformats-officedocument.wordprocessingml.document")
        }
        "xls" => ("spreadsheet", "application/vnd.ms-excel"),
        "xlsx" => {
            ("spreadsheet", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
        }
        _ => return None,
    })
}

// Line numbers and byte offsets from ripgrep are always small (file-size bounded);
// narrowing to u32/usize is safe in practice.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn parse_rg_json(stdout: &str, max: usize) -> Vec<SearchMatch> {
    let mut results = Vec::with_capacity(max.min(256));
    for line in stdout.lines() {
        if results.len() >= max {
            break;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v.get("type").and_then(serde_json::Value::as_str) != Some("match") {
            continue;
        }
        let Some(data) = v.get("data") else { continue };
        let file_path = data
            .pointer("/path/text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim_start_matches("./")
            .to_string();
        let line_number =
            data.get("line_number").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
        let line_text = data
            .pointer("/lines/text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim_end_matches('\n')
            .to_string();
        let byte_offset_in_line =
            data.pointer("/submatches/0/start").and_then(serde_json::Value::as_u64).unwrap_or(0)
                as usize;
        let column = byte_offset_to_column(line_text.as_bytes(), byte_offset_in_line);

        results.push(SearchMatch { file_path, line: line_number, column, line_text });
    }
    results
}

/// Convert a UTF-8 byte offset (relative to line start) into a 1-based column
/// measured in UTF-16 code units (Monaco's coordinate system).
/// Falls back to byte index + 1 when input is pure ASCII.
pub(crate) fn byte_offset_to_column(line_bytes: &[u8], byte_offset: usize) -> u32 {
    let offset = byte_offset.min(line_bytes.len());
    let mut col: u32 = 1;
    let mut i = 0;
    while i < offset {
        // UTF-8 continuation byte: 0b10xxxxxx
        if line_bytes[i] & 0xC0 != 0x80 {
            col += 1;
        }
        i += 1;
    }
    col
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, is_dir: bool) -> DirEntry {
        DirEntry { name: name.to_string(), is_dir, size: 0, is_symlink: false, is_cycle: false }
    }

    #[test]
    fn natural_cmp_orders_digit_runs_numerically() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("file10", "file2"), Ordering::Greater);
        assert_eq!(natural_cmp("file2", "file2"), Ordering::Equal);
    }

    #[test]
    fn natural_cmp_is_case_insensitive() {
        assert_eq!(natural_cmp("README.md", "readme.md"), Ordering::Equal);
        assert_eq!(natural_cmp("Alpha", "beta"), Ordering::Less);
    }

    #[test]
    fn natural_cmp_handles_leading_zeros_and_unicode() {
        assert_eq!(natural_cmp("file02", "file2"), Ordering::Equal);
        assert_eq!(natural_cmp("file002", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("第2章", "第10章"), Ordering::Less);
    }

    #[test]
    fn natural_cmp_short_prefix_sorts_first() {
        assert_eq!(natural_cmp("a", "a.txt"), Ordering::Less);
        assert_eq!(natural_cmp("a.txt", "a"), Ordering::Greater);
    }

    #[test]
    fn sort_dir_entries_puts_directories_first_then_natural() {
        let mut entries = vec![
            entry("file10.txt", false),
            entry("src", true),
            entry("file2.txt", false),
            entry("Assets", true),
        ];
        sort_dir_entries(&mut entries);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Assets", "src", "file2.txt", "file10.txt"]);
    }

    #[test]
    fn svg_is_editable_xml_not_media() {
        // SVG must not be routed to the media (image) preview.
        assert_eq!(media_kind(Path::new("icon.svg")), None);
        assert_eq!(media_kind(Path::new("ICON.SVG")), None);
        // SVG is editable text; Monaco renders it as XML.
        assert_eq!(detect_language(Path::new("icon.svg")), "xml");
        assert_eq!(detect_language(Path::new("ICON.SVG")), "xml");
    }

    #[test]
    fn office_kind_splits_spreadsheets_from_documents() {
        assert_eq!(office_kind(Path::new("letters.doc")).map(|(k, _)| k), Some("office"));
        assert_eq!(office_kind(Path::new("letters.docx")).map(|(k, _)| k), Some("office"));
        assert_eq!(office_kind(Path::new("book.xls")).map(|(k, _)| k), Some("spreadsheet"));
        assert_eq!(office_kind(Path::new("book.xlsx")).map(|(k, _)| k), Some("spreadsheet"));
        assert_eq!(office_kind(Path::new("BOOK.XLSX")).map(|(k, _)| k), Some("spreadsheet"));
    }

    #[test]
    fn validate_entry_name_trims_and_rejects_separators() {
        assert_eq!(validate_entry_name("  notes.txt  ").unwrap(), "notes.txt");
        for name in ["", "   ", ".", "..", "a/b", "a\\b"] {
            let response = validate_entry_name(name).expect_err(name);
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{name:?}");
        }
    }

    #[test]
    fn normalize_join_trims_whitespace_and_repeated_slashes() {
        let root = Path::new("/workspace");
        assert_eq!(normalize_join(root, "  sub/file.txt  ").unwrap(), root.join("sub/file.txt"));
        assert_eq!(normalize_join(root, "///sub//file.txt").unwrap(), root.join("sub/file.txt"));
        assert_eq!(normalize_join(root, "./sub/./file.txt").unwrap(), root.join("sub/file.txt"));
    }

    #[test]
    fn parent_dir_must_be_in_workspace_checks_the_parent_not_the_target() {
        let tmp = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        let root = tmp.path();

        assert!(parent_dir_must_be_in_workspace(root, &root.join("new.txt")).is_ok());
        assert!(parent_dir_must_be_in_workspace(root, &root.join("sub/new.txt")).is_err());

        let escaped = outside.path().join("file.txt");
        let response = parent_dir_must_be_in_workspace(root, &escaped).expect_err("outside");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn resolve_byte_range_covers_the_spec_matrix() {
        assert!(matches!(resolve_byte_range("bytes=0-1", 0), ByteRangeResult::Full));
        assert!(matches!(resolve_byte_range("items=0-1", 10), ByteRangeResult::Full));
        assert!(matches!(resolve_byte_range("bytes=", 10), ByteRangeResult::Full));
        assert!(matches!(resolve_byte_range("bytes=x-y", 10), ByteRangeResult::Full));
        assert!(matches!(resolve_byte_range("bytes=-", 10), ByteRangeResult::Full));

        assert!(matches!(
            resolve_byte_range("bytes=2-5", 10),
            ByteRangeResult::Partial { start: 2, end: 5 }
        ));
        assert!(matches!(
            resolve_byte_range("bytes=7-", 10),
            ByteRangeResult::Partial { start: 7, end: 9 }
        ));
        assert!(matches!(
            resolve_byte_range("bytes=-3", 10),
            ByteRangeResult::Partial { start: 7, end: 9 }
        ));
        // A range end past EOF is clamped instead of rejected.
        assert!(matches!(
            resolve_byte_range("bytes=8-99", 10),
            ByteRangeResult::Partial { start: 8, end: 9 }
        ));
        // A suffix longer than the file starts at zero.
        assert!(matches!(
            resolve_byte_range("bytes=-99", 10),
            ByteRangeResult::Partial { start: 0, end: 9 }
        ));

        assert!(matches!(resolve_byte_range("bytes=10-", 10), ByteRangeResult::NotSatisfiable));
        assert!(matches!(resolve_byte_range("bytes=5-2", 10), ByteRangeResult::NotSatisfiable));
        assert!(matches!(resolve_byte_range("bytes=-0", 10), ByteRangeResult::NotSatisfiable));
    }

    #[test]
    fn rel_from_root_and_parent_dir_detection() {
        let root = Path::new("/workspace");
        assert_eq!(rel_from_root(root, &root.join("a/b")).as_deref(), Some("a/b"));
        assert_eq!(rel_from_root(root, Path::new("/elsewhere/a")).as_deref(), None);

        assert!(path_contains_parent_dir(Path::new("a/../b")));
        assert!(!path_contains_parent_dir(Path::new("a/b")));
    }

    #[test]
    fn language_and_file_kind_detection() {
        assert_eq!(detect_language(Path::new("main.RS")), "rust");
        assert_eq!(detect_language(Path::new("main.tsx")), "typescript");
        assert_eq!(detect_language(Path::new("Makefile")), "plaintext");

        assert_eq!(media_kind(Path::new("clip.mp4")).map(|(k, _)| k), Some("video"));
        assert_eq!(media_kind(Path::new("sound.flac")).map(|(k, _)| k), Some("audio"));
        assert_eq!(media_kind(Path::new("doc.pdf")).map(|(k, _)| k), Some("pdf"));
        assert_eq!(media_kind(Path::new("note.md")), None);
        assert!(skip_text_preview(Path::new("grade.LUT")));
        assert!(!skip_text_preview(Path::new("note.md")));
    }

    #[test]
    fn truncate_utf8_never_splits_a_code_point() {
        // "a中b": 中 is three bytes (E4 B8 AD).
        let bytes = "a中b".as_bytes();
        assert_eq!(truncate_utf8_prefix(bytes, bytes.len()), bytes);
        assert_eq!(truncate_utf8_prefix(bytes, bytes.len() + 10), bytes);

        for max in 0..=bytes.len() {
            let prefix = truncate_utf8_prefix(bytes, max);
            assert!(prefix.len() <= max);
            // The prefix must still be valid UTF-8 for every cut point.
            std::str::from_utf8(prefix).expect("prefix stays a valid UTF-8 string");
        }

        // Cutting inside the multi-byte character backs off to the lead byte.
        assert_eq!(truncate_utf8_prefix(bytes, 1), b"a");
        assert_eq!(truncate_utf8_prefix(bytes, 2), b"a");
        assert_eq!(truncate_utf8_prefix(bytes, 3), b"a");
        assert_eq!(truncate_utf8_prefix(bytes, 4), "a中".as_bytes());

        // Four-byte emoji are handled the same way.
        let emoji = "x🦀y".as_bytes();
        for max in 0..=emoji.len() {
            std::str::from_utf8(truncate_utf8_prefix(emoji, max))
                .expect("emoji prefix stays valid UTF-8");
        }
    }
}
