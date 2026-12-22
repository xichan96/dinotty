use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

use crate::session::TabInfo;

/// Response of `GET /api/tabs`: the tab list the sync socket sends as
/// `tab_list`, without the message tag.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TabListResponse {
    pub tabs: Vec<TabInfo>,
    pub active_pane_id: Option<String>,
}

/// Response of `POST /api/tabs`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreateTabResponse {
    pub tab_id: String,
    pub pane_id: String,
    /// Unvalidated layout JSON, like every layout on the wire.
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
    /// Always sent; `null` until the shell reports a working directory.
    pub cwd: Option<String>,
}

/// Response of `POST /api/tabs/:tab_id/pane`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct SplitPaneResponse {
    pub new_pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
}

/// Response of `DELETE /api/tabs/:tab_id/pane/:pane_id`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ClosePaneResponse {
    pub ok: bool,
    /// The pane was the tab's last leaf, so the tab is gone too.
    pub tab_closed: bool,
}

/// Response of `POST /api/tabs/plugin`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreatePluginTabResponse {
    pub tab_id: String,
    pub pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
}

/// Response of creating a non-terminal pane (`POST /api/tabs/:tab_id/pane/{plugin,files,web}`).
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreatePaneResponse {
    pub new_pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
}

/// Which cross-tab move ran: a whole tab into a pane (`a`), or a single
/// pane into another tab (`b`).
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MoveMode {
    A,
    B,
}

/// Response of `POST /api/tabs/:dst_tab_id/pane/move`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct MovePaneResponse {
    /// Only mode B changes the source tab; mode A removes it entirely.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional, type = "unknown"))]
    pub source_layout: Option<serde_json::Value>,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
    pub active_pane_id: String,
    pub mode: MoveMode,
}

/// Response of `POST /api/tabs/extract`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ExtractPaneResponse {
    pub new_tab_id: String,
    pub pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub source_layout: serde_json::Value,
    /// Always sent; `null` when the pane has no live cwd.
    pub cwd: Option<String>,
    pub connection_id: Option<String>,
    pub workspace_id: Option<String>,
}

/// Response of `POST /api/tabs/ssh/quick`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreateSshQuickTabResponse {
    pub tab_id: String,
    pub pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
    /// The profile the tab connected through; `null` for a quick connect
    /// that named a host directly instead of a saved profile.
    pub connection_id: Option<String>,
}

/// Response of `POST /api/tabs/ssh`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreateSshTabResponse {
    pub tab_id: String,
    pub pane_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: serde_json::Value,
    pub connection_id: String,
    /// Always sent; `null` when the tab has no explicit workspace.
    pub workspace_id: Option<String>,
}

#[derive(Deserialize)]
pub struct SplitPaneRequest {
    pub pane_id: String,
    pub direction: String, // "horizontal" or "vertical"
    /// When true, always create a local PTY even if the source pane is SSH.
    #[serde(default)]
    pub force_local: bool,
    /// Optional CWD override for the new pane. Honored for local PTY splits
    /// (including non-`force_local`); falls back to the source pane's CWD when absent.
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateLayoutRequest {
    pub layout: serde_json::Value,
    pub active_pane_id: String,
    /// See `SyncClientMsg::UpdateLayout::activate`: `false` persists and
    /// broadcasts the layout without moving the server-global active pane.
    #[serde(default)]
    pub activate: Option<bool>,
}

#[derive(Deserialize)]
pub struct CreateTabRequest {
    #[serde(default)]
    pub cwd: Option<String>,
    /// Source terminal pane whose current local CWD should be used when `cwd`
    /// is absent. This is resolved server-side so it remains current after `cd`.
    #[serde(default)]
    pub source_pane_id: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_argv")]
    pub argv: Option<Vec<String>>,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub struct CreatePluginPaneRequest {
    pub plugin_id: String,
    pub target_pane_id: String,
    pub direction: String,
    /// Optional plugin-specific leaf options (exposed to the plugin UI).
    #[serde(default)]
    pub plugin_options: Option<serde_json::Value>,
}

#[derive(Deserialize)]
pub struct CreateFilesPaneRequest {
    pub path: String,
    pub target_pane_id: String,
    pub direction: String,
}

#[derive(Deserialize)]
pub struct CreateWebPaneRequest {
    pub url: String,
    pub target_pane_id: String,
    pub direction: String,
}

#[derive(Deserialize)]
pub struct MovePaneRequest {
    pub source_tab_id: String,
    /// When present, Mode B (single pane move). When absent, Mode A (whole tab as subtree).
    #[serde(default)]
    pub source_pane_id: Option<String>,
    pub target_pane_id: String,
    pub direction: String,
}

#[derive(Deserialize)]
pub struct ExtractPaneRequest {
    pub source_tab_id: String,
    pub pane_id: String,
}

#[derive(Deserialize)]
pub struct CreatePluginTabRequest {
    pub plugin_id: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Optional tab ID to reuse (used when migrating frontend-only plugin
    /// tabs so they gain a backend `tab_layouts` entry without changing
    /// paneId). If omitted, a new UUID is generated.
    #[serde(default)]
    pub tab_id: Option<String>,
}

pub(super) fn deserialize_optional_argv<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Vec::<String>::deserialize(deserializer).map(Some)
}

pub(super) fn validate_create_tab_request(
    req: &CreateTabRequest,
) -> Result<Option<PathBuf>, String> {
    if let Some(argv) = req.argv.as_ref() {
        if argv.is_empty() {
            return Err("argv must be a non-empty array".to_string());
        }
        if argv[0].is_empty() {
            return Err("argv[0] must be a non-empty string".to_string());
        }
        if argv.iter().any(|arg| arg.contains('\0')) {
            return Err("argv entries must not contain NUL bytes".to_string());
        }
    }

    req.cwd.as_ref().map(PathBuf::from).map_or(Ok(None), |cwd| {
        if cwd.is_dir() {
            Ok(Some(cwd))
        } else {
            Err("cwd must exist and be a directory".to_string())
        }
    })
}
