//! Serializable workflow run model shared by the HTTP API and the sequence plugin.

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn default_version() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagerRef {
    pub pane_id: String,
    pub tab_id: String,
    pub agent: String,
    /// Computed on reads (not persisted): whether the manager tab is still open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_open: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerRef {
    pub id: String,
    pub title: String,
    pub pane_id: String,
    pub tab_id: String,
    pub agent: String,
    #[serde(default)]
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// Background workers run as a headless PTY session without a tab.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    /// Computed on reads (not persisted): whether the worker tab is still open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_open: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceEvent {
    pub seq: u64,
    pub from: String,
    pub to: String,
    pub kind: String,
    pub text: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkflowRun {
    #[serde(default = "default_version")]
    pub version: u32,
    pub run_id: String,
    /// `discussing | running | needs_attention | done | failed`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub manager: ManagerRef,
    #[serde(default)]
    pub workers: Vec<WorkerRef>,
    #[serde(default)]
    pub sequence: Vec<SequenceEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkflowRunSummary {
    pub run_id: String,
    pub title: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub manager_agent: String,
    pub worker_count: usize,
    pub sequence_count: usize,
}

#[derive(Serialize)]
pub struct WorkflowRunsResponse {
    pub runs: Vec<WorkflowRunSummary>,
}

#[derive(Deserialize)]
pub struct AttachRequest {
    pub pane_id: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
}

#[derive(Deserialize)]
pub struct WorkerAddRequest {
    pub title: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub brief: Option<String>,
    /// Optional explicit argv; overrides the built-in agent command lookup.
    #[serde(default)]
    pub argv: Option<Vec<String>>,
    /// Run without opening a tab. Defaults to false (workers open a tab).
    #[serde(default)]
    pub background: Option<bool>,
}

#[derive(Deserialize)]
pub struct SequenceAddRequest {
    pub from: String,
    pub to: String,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub at: Option<String>,
}

#[derive(Deserialize)]
pub struct RunActionRequest {
    #[serde(rename = "type")]
    pub action_type: String,
    #[serde(default)]
    pub pane_id: Option<String>,
}

#[derive(Serialize)]
pub struct AttachResponse {
    pub run: WorkflowRun,
    pub tab_id: String,
    pub plugin_pane_id: String,
}

#[derive(Serialize)]
pub struct WorkerAddResponse {
    pub worker: WorkerRef,
    pub run: WorkflowRun,
}

#[derive(Serialize)]
pub struct SequenceAddResponse {
    pub event: SequenceEvent,
}

/// Serialized plugin options placed on the sequence pane leaf.
#[must_use]
pub fn plugin_options(run_id: &str, manager_pane_id: &str) -> Value {
    serde_json::json!({
        "run_id": run_id,
        "manager_pane_id": manager_pane_id,
    })
}
