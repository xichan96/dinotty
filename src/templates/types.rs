//! Layout template data types.
//!
//! A template is a frozen snapshot of a tab's layout tree (with terminal
//! `cwd` / `startup_command`, plugin `plugin_options`, etc.) that can be
//! re-applied later to create a new tab with the same structure.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Template scope: `workspace`-scoped templates are only visible when that
/// workspace is active; `global` templates are visible from any context.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateScope {
    Workspace,
    Global,
}

/// A saved layout template. The `layout` field holds the layout tree (same
/// schema as `SessionManager.tab_layouts`) with runtime-only fields stripped.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub scope: TemplateScope,
    /// Present when `scope == Workspace`. Absent for global templates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// ISO 8601 timestamp from `util::chrono_now()`.
    pub created_at: String,
    pub updated_at: String,
    /// Unvalidated layout JSON, like every layout on the wire.
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: Value,
}

/// Metadata stored in `index.json` alongside each scope's template directory.
/// Keeps list operations cheap without scanning every template file.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TemplateIndexEntry {
    pub id: String,
    pub name: String,
    pub scope: TemplateScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    pub updated_at: String,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TemplateIndex {
    pub templates: Vec<TemplateIndexEntry>,
}

/// `POST /api/templates` body.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Deserialize)]
pub struct CreateTemplateBody {
    pub name: String,
    pub scope: TemplateScope,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub workspace_id: Option<String>,
    /// Source tab to clone the layout from.
    pub source_tab_id: String,
    /// Per-pane overrides keyed by the source tab's paneId.
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub pane_overrides: Option<std::collections::HashMap<String, PaneOverride>>,
}

/// `PUT /api/templates/{id}` body. All fields optional; absent fields keep
/// the existing template value.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Deserialize)]
pub struct UpdateTemplateBody {
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub name: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub source_tab_id: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub pane_overrides: Option<std::collections::HashMap<String, PaneOverride>>,
}

/// Per-pane override applied when cloning a tab's layout into a template.
/// Only fields present in the override are replaced; other leaf fields keep
/// their source-tab value.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Deserialize, Default)]
pub struct PaneOverride {
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub cwd: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub startup_command: Option<String>,
    /// Override the leaf's `title` field.
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub title: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub path: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub url: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional, type = "unknown"))]
    pub plugin_options: Option<Value>,
}

/// `GET /api/templates?scope=...&workspace_id=...` query.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Deserialize)]
pub struct ListTemplatesQuery {
    pub scope: TemplateScope,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub workspace_id: Option<String>,
}

/// `POST /api/templates/apply` body. Phase 2 will implement the apply logic;
/// Phase 1 only stubs the route.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Deserialize)]
pub struct ApplyTemplateBody {
    pub template_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub workspace_id: Option<String>,
}

/// Response of `POST /api/templates`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct CreateTemplateResponse {
    pub template_id: String,
}

/// Response of `GET /api/templates`: the matching templates in full, so the
/// picker can preview a layout without a second request.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TemplateListResponse {
    pub templates: Vec<Template>,
}

/// Response of `PUT` and `DELETE /api/templates/{id}`.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct TemplateActionResponse {
    pub ok: bool,
}

/// Response of `POST /api/templates/apply`: the tab the template produced.
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Serialize)]
pub struct ApplyTemplateResult {
    pub tab_id: String,
    #[cfg_attr(feature = "typegen", ts(type = "unknown"))]
    pub layout: Value,
    pub warnings: Vec<String>,
    /// Always sent; `null` when the template did not pin one.
    pub cwd: Option<String>,
    pub connection_id: Option<String>,
    pub workspace_id: Option<String>,
}
