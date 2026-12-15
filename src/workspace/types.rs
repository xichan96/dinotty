use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Deserialize)]
pub struct PaneQuery {
    pub pane_id: String,
}

#[derive(Deserialize, Clone)]
pub struct PanePathQuery {
    pub pane_id: String,
    #[serde(default)]
    pub path: String,
    pub cwd: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct WorkspaceListQuery {
    #[serde(default)]
    pub pane_id: String,
    #[serde(default)]
    pub path: String,
    pub root: Option<String>,
    #[serde(default)]
    pub free: bool,
}

#[derive(Deserialize, Clone)]
pub struct ResolveQuery {
    pub pane_id: String,
    pub path: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ResolveResponse {
    pub rel: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ResolveAbsResponse {
    pub abs: String,
}

/// Which HTML file the preview wants to read workspace assets for.
#[derive(Deserialize)]
pub struct PreviewTokenBody {
    pub pane_id: String,
    pub path: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct PreviewTokenResponse {
    pub token: String,
    /// Directory holding the file, relative to the token's scope, in
    /// forward-slash form. The client puts it into the `<base href>` path so a
    /// `../assets/x.css` reference stays under the token instead of dropping it
    /// from the URL.
    pub base_path: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub(crate) struct UploadDirStatus {
    pub(crate) managed: bool,
    pub(crate) foreign: bool,
    pub(crate) empty: bool,
}

pub(crate) struct UploadBase {
    pub(crate) path: PathBuf,
    pub(crate) managed: bool,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct UploadOpResponse {
    pub(crate) ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub(crate) saved: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub(crate) deleted: Option<usize>,
    pub(crate) managed: bool,
    pub(crate) foreign: bool,
    pub(crate) empty: bool,
}

/// Response of `POST /api/workspace/upload`, shared by the local and the SSH
/// backends: the workspace-relative paths that were written, plus any
/// per-file failures. `errors` is omitted entirely when every file succeeded,
/// so a fully successful upload carries only `saved` (this optionality is part
/// of the wire shape, not an implementation detail).
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub(crate) struct WorkspaceUploadResponse {
    pub(crate) saved: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub(crate) errors: Option<Vec<String>>,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub(crate) struct UploadDefaultDirResponse {
    pub(crate) default_dir: String,
}

pub(crate) struct UploadFileEntry {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) modified: SystemTime,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    /// Byte count; `number` in TS because it never approaches 2^53.
    #[cfg_attr(feature = "typegen", ts(type = "number"))]
    pub size: u64,
    /// The entry itself is a symlink. `is_dir`/`size` still describe the link
    /// target, matching what opening the entry would show.
    #[serde(default)]
    pub is_symlink: bool,
    /// The symlink resolves to the listed directory itself or one of its
    /// ancestors, so expanding it would re-list a directory already on the
    /// path. Always false for non-symlinks.
    #[serde(default)]
    pub is_cycle: bool,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ListResponse {
    pub cwd: String,
    pub path: String,
    pub entries: Vec<DirEntry>,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct MetaResponse {
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub language: Option<String>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub message: Option<String>,
    /// Canonical `file://` URI of the document, so Monaco can give the model a
    /// real file identity without the browser having to decode server paths.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub uri: Option<String>,
}

impl MetaResponse {
    pub(crate) fn media(kind: &'static str, mime: &'static str) -> Self {
        Self {
            kind,
            content: None,
            language: None,
            truncated: false,
            mime: Some(mime.to_string()),
            message: None,
            uri: None,
        }
    }

    pub(crate) fn unsupported() -> Self {
        Self {
            kind: "unsupported",
            content: None,
            language: None,
            truncated: false,
            mime: None,
            message: Some("binary file".into()),
            uri: None,
        }
    }
}

#[derive(Deserialize)]
pub struct WorkspaceSearchBody {
    pub pane_id: String,
    pub path: String,
    pub query: String,
    #[serde(default)]
    pub file_pattern: Option<String>,
    #[serde(default)]
    pub max_results: Option<usize>,
    /// Treat `query` as a regular expression instead of a literal string.
    #[serde(default)]
    pub regex: Option<bool>,
    /// Match whole words. Defaults to true for the legacy exact-word caller.
    #[serde(default)]
    pub word: Option<bool>,
    /// Case-sensitive search. Defaults to true (ripgrep's default).
    #[serde(default)]
    pub case_sensitive: Option<bool>,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct SearchMatch {
    pub file_path: String,
    pub line: u32,
    pub column: u32,
    pub line_text: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct SearchResponse {
    pub matches: Vec<SearchMatch>,
    /// True when the result list was cut at `max_results`.
    pub truncated: bool,
}

#[derive(Deserialize)]
pub struct UploadQuery {
    pub pane_id: String,
    #[serde(default)]
    pub dir: String,
    pub cwd: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateEntryQuery {
    pub pane_id: String,
    #[serde(default)]
    pub parent: String,
    pub cwd: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateEntryBody {
    pub kind: String,
    pub name: String,
}

#[derive(Deserialize)]
pub struct PutFileBody {
    pub content: String,
}

#[derive(Deserialize)]
pub struct RenameBody {
    pub new_name: String,
}

#[derive(Deserialize)]
pub struct MoveBody {
    pub dest: String,
}

/// Response of a route that answers with a workspace-relative path.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct RelResponse {
    pub rel: String,
}

/// Response of a mutation that succeeded and names the resulting path.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct OkRelResponse {
    pub ok: bool,
    pub rel: String,
}

/// Response of `GET /api/workspace/cwd`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct WorkspaceCwdResponse {
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub uri: Option<String>,
}
