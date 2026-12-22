use std::sync::Arc;

use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};

use crate::error::AppError;
use crate::session::{self, SessionManager, SyncMsg};

use super::super::types::{
    CreateFilesPaneRequest, CreatePluginPaneRequest, CreatePluginTabRequest,
    CreatePluginTabResponse, CreateWebPaneRequest,
};
use crate::session::WireLayout;

/// Shared helper: insert a non-terminal leaf (plugin/files/web) into the
/// layout by splitting the target pane. Does NOT create a PTY session.
fn insert_non_terminal_pane(
    manager: &SessionManager,
    tab_id: &str,
    target_pane_id: &str,
    direction: &str,
    new_leaf: serde_json::Value,
    new_pane_id: &str,
) -> Result<Json<super::super::types::CreatePaneResponse>, AppError> {
    // The entry is copied out, so no map guard is held when
    // `manager.insert_tab` writes back below. Holding one would block the
    // write and deadlock the handler.
    let Some(tab_val) = manager.tab_layout_entry(tab_id) else {
        return Err(AppError::not_found("tab_not_found", "tab not found"));
    };

    let Some(layout) = tab_val.layout_json() else {
        return Err(AppError::internal("tab_has_no_layout", "tab has no layout"));
    };

    let leaf_ids = session::collect_leaf_pane_ids(&layout);
    if !leaf_ids.contains(&target_pane_id.to_string()) {
        return Err(AppError::not_found("pane_not_found", "pane not found in tab"));
    }

    let Some(new_layout) =
        session::insert_subtree_into_layout(&layout, target_pane_id, direction, new_leaf)
    else {
        return Err(AppError::internal("layout_update_failed", "failed to update layout"));
    };

    let active_pane_id = new_pane_id.to_string();
    manager.insert_tab(
        tab_id.to_string(),
        serde_json::json!({
            "layout": new_layout.clone(),
            "active_pane_id": active_pane_id.clone(),
        }),
    );

    manager.broadcast_sync(&SyncMsg::LayoutUpdated {
        pane_id: tab_id.to_string(),
        layout: WireLayout::from_value(new_layout.clone()),
        active_pane_id,
    });

    Ok(Json(super::super::types::CreatePaneResponse {
        new_pane_id: new_pane_id.to_string(),
        layout: new_layout,
    }))
}

#[allow(clippy::unused_async)]
pub async fn create_plugin_pane(
    State(manager): State<Arc<SessionManager>>,
    Path(tab_id): Path<String>,
    Json(req): Json<CreatePluginPaneRequest>,
) -> impl IntoResponse {
    let new_pane_id = uuid::Uuid::new_v4().to_string();
    let mut new_leaf = serde_json::json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": new_pane_id,
        "title": req.plugin_id.clone(),
        "ratio": 1,
        "zoomed": false,
        "pluginId": req.plugin_id.clone(),
    });
    if let Some(options) = req.plugin_options {
        new_leaf["plugin_options"] = options;
    }

    match insert_non_terminal_pane(
        &manager,
        &tab_id,
        &req.target_pane_id,
        &req.direction,
        new_leaf,
        &new_pane_id,
    ) {
        Ok(resp) => resp.into_response(),
        Err(err) => err.into_response(),
    }
}

/// Create a new tab whose root layout is a single plugin leaf (no PTY).
/// Used so plugin tabs gain a backend `tab_layouts` entry, enabling Mode A
/// drag-and-drop merge with other tabs.
#[allow(clippy::unused_async)]
pub async fn create_plugin_tab(
    State(manager): State<Arc<SessionManager>>,
    Json(req): Json<CreatePluginTabRequest>,
) -> impl IntoResponse {
    let tab_id = req.tab_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    // Frontend convention: plugin tab uses the same ID for the tab and its
    // single leaf pane, so existing paneId-based lookups keep working.
    let pane_id = tab_id.clone();
    let title = req.title.unwrap_or_else(|| req.plugin_id.clone());

    let layout = serde_json::json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": pane_id,
        "title": title,
        "ratio": 1,
        "zoomed": false,
        "pluginId": req.plugin_id,
    });

    manager.update_layout(
        tab_id.clone(),
        serde_json::json!({
            "layout": layout.clone(),
            "active_pane_id": pane_id.clone(),
        }),
        Some(pane_id.clone()),
    );

    manager.broadcast_sync(&SyncMsg::TabCreated {
        tab_id: tab_id.clone(),
        pane_id: pane_id.clone(),
        layout: Some(WireLayout::from_value(layout.clone())),
        cwd: None,
        connection_id: None,
        workspace_id: None,
    });

    Json(CreatePluginTabResponse { tab_id, pane_id, layout }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn create_files_pane(
    State(manager): State<Arc<SessionManager>>,
    Path(tab_id): Path<String>,
    Json(req): Json<CreateFilesPaneRequest>,
) -> impl IntoResponse {
    let new_pane_id = uuid::Uuid::new_v4().to_string();
    let new_leaf = serde_json::json!({
        "type": "leaf",
        "kind": "files",
        "paneId": new_pane_id,
        "title": req.path.clone(),
        "ratio": 1,
        "zoomed": false,
        "path": req.path.clone(),
        "sourcePaneId": req.target_pane_id.clone(),
    });

    match insert_non_terminal_pane(
        &manager,
        &tab_id,
        &req.target_pane_id,
        &req.direction,
        new_leaf,
        &new_pane_id,
    ) {
        Ok(resp) => resp.into_response(),
        Err(err) => err.into_response(),
    }
}

#[allow(clippy::unused_async)]
pub async fn create_web_pane(
    State(manager): State<Arc<SessionManager>>,
    Path(tab_id): Path<String>,
    Json(req): Json<CreateWebPaneRequest>,
) -> impl IntoResponse {
    let new_pane_id = uuid::Uuid::new_v4().to_string();
    let new_leaf = serde_json::json!({
        "type": "leaf",
        "kind": "web",
        "paneId": new_pane_id,
        "title": req.url.clone(),
        "ratio": 1,
        "zoomed": false,
        "url": req.url.clone(),
        "sourcePaneId": req.target_pane_id.clone(),
    });

    match insert_non_terminal_pane(
        &manager,
        &tab_id,
        &req.target_pane_id,
        &req.direction,
        new_leaf,
        &new_pane_id,
    ) {
        Ok(resp) => resp.into_response(),
        Err(err) => err.into_response(),
    }
}
