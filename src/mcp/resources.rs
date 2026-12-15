#![allow(
    clippy::unused_self,
    clippy::missing_errors_doc,
    clippy::unnecessary_wraps,
    clippy::match_same_arms,
    clippy::missing_panics_doc
)]
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

use crate::session::SessionManager;
use crate::token::TokenInfo;

pub struct McpResources {
    manager: Arc<SessionManager>,
}

#[derive(Serialize)]
pub struct ResourceDef {
    pub uri: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

#[derive(Serialize)]
pub struct ResourceTemplate {
    #[serde(rename = "uriTemplate")]
    pub uri_template: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "mimeType")]
    pub mime_type: String,
}

impl McpResources {
    pub fn new(manager: Arc<SessionManager>) -> Self {
        Self { manager }
    }

    #[must_use]
    pub fn list_resources(&self) -> Vec<ResourceDef> {
        vec![ResourceDef {
            uri: "terminal://sessions".into(),
            name: "Active Terminal Sessions".into(),
            description: "List of all active terminal sessions".into(),
            mime_type: "application/json".into(),
        }]
    }

    #[must_use]
    pub fn list_templates(&self) -> Vec<ResourceTemplate> {
        vec![
            ResourceTemplate {
                uri_template: "terminal://{pane_id}/screen".into(),
                name: "Terminal Screen Content".into(),
                description: "Current screen content of a terminal pane".into(),
                mime_type: "text/plain".into(),
            },
            ResourceTemplate {
                uri_template: "terminal://{pane_id}/scrollback".into(),
                name: "Terminal Scrollback History".into(),
                description: "Scrollback buffer of a terminal pane (last 1000 lines)".into(),
                mime_type: "text/plain".into(),
            },
        ]
    }

    pub fn read_resource(&self, uri: &str, token_info: &TokenInfo) -> Result<String, String> {
        if uri == "terminal://sessions" {
            let sessions: Vec<Value> = self
                .manager
                .session_entries()
                .into_iter()
                .filter(|(pane_id, _)| token_info.check_scope("terminal:read", pane_id))
                .map(|(pane_id, session)| {
                    let (cols, rows) =
                        *session.size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    serde_json::json!({
                        "pane_id": pane_id,
                        "shell": session.shell_type,
                        "cols": cols,
                        "rows": rows,
                    })
                })
                .collect();
            return serde_json::to_string_pretty(&sessions).map_err(|e| e.to_string());
        }

        // Match terminal://{pane_id}/screen
        if let Some(rest) = uri.strip_prefix("terminal://") {
            if let Some(pane_id) = rest.strip_suffix("/screen") {
                if !token_info.check_scope("terminal:read", pane_id) {
                    return Err(format!(
                        "Token terminal:read scope does not include pane {pane_id}"
                    ));
                }
                let session = self
                    .manager
                    .session(pane_id)
                    .ok_or_else(|| format!("Pane not found: {pane_id}"))?;
                let screen =
                    session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                return Ok(screen.snapshot_plain());
            }
            if let Some(pane_id) = rest.strip_suffix("/scrollback") {
                if !token_info.check_scope("terminal:read", pane_id) {
                    return Err(format!(
                        "Token terminal:read scope does not include pane {pane_id}"
                    ));
                }
                let session = self
                    .manager
                    .session(pane_id)
                    .ok_or_else(|| format!("Pane not found: {pane_id}"))?;
                let screen =
                    session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let lines = screen.snapshot_scrollback_plain(Some(1000));
                return Ok(lines.join("\n"));
            }
        }

        Err(format!("Unknown resource: {uri}"))
    }
}
