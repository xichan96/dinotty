//! File-URI conversion.
//!
//! The server (not the browser) is the authority on path flavour: a macOS
//! browser may be driving a Windows or Linux dinotty-server. Using `url`
//! here keeps drive letters, UNC paths, percent-encoding and non-ASCII names
//! correct without a hand-written encoder.

use std::path::{Path, PathBuf};

use url::Url;

/// Absolute path → `file://` URI.
#[must_use]
pub fn path_to_file_uri(path: &Path) -> Option<String> {
    Url::from_file_path(path).ok().map(|url| url.to_string())
}

/// `file://` URI → absolute path. Non-file schemes (e.g. `jdt://`) return
/// `None`; callers decide whether to drop or surface them.
#[must_use]
pub fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let url = Url::parse(uri).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    url.to_file_path().ok()
}
