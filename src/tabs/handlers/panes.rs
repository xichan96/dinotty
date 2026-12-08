use std::sync::Arc;

use axum::{
    extract::{Path, State},
    response::IntoResponse,
    Json,
};

use crate::platform::shell_probe::ShellProbeService;
use crate::session::{self, SessionManager, SyncMsg};

use super::super::service;
use super::super::types::{
    ClosePaneResponse, ExtractPaneRequest, ExtractPaneResponse, MoveMode, MovePaneRequest,
    MovePaneResponse, SplitPaneRequest, SplitPaneResponse, UpdateLayoutRequest,
};
use super::shell_error_response;
use crate::context::SessionCtx;
use crate::error::AppError;
use crate::session::WireLayout;

pub async fn split_pane(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    State(shell_probe): State<Arc<ShellProbeService>>,
    Path(tab_id): Path<String>,
    Json(req): Json<SplitPaneRequest>,
) -> impl IntoResponse {
    match super::super::service::split_pane(&manager, &settings, &shell_probe, &tab_id, req).await {
        Ok(outcome) => {
            Json(SplitPaneResponse { new_pane_id: outcome.new_pane_id, layout: outcome.layout })
                .into_response()
        }
        Err(err) => match err {
            service::SplitPaneError::TabNotFound => {
                AppError::not_found("tab_not_found", "tab not found").into_response()
            }
            service::SplitPaneError::TabHasNoLayout => {
                AppError::internal("tab_has_no_layout", "tab has no layout").into_response()
            }
            service::SplitPaneError::PaneNotFoundInTab => {
                AppError::not_found("pane_not_found", "pane not found in tab").into_response()
            }
            service::SplitPaneError::ShellResolve(e) => shell_error_response(&e),
            service::SplitPaneError::SessionCreate(e) => {
                AppError::internal("session_create_failed", e).into_response()
            }
            service::SplitPaneError::LayoutUpdateFailed => {
                AppError::internal("layout_update_failed", "failed to update layout")
                    .into_response()
            }
        },
    }
}

#[allow(clippy::unused_async, clippy::too_many_lines)]
pub async fn move_pane(
    State(manager): State<Arc<SessionManager>>,
    Path(dst_tab_id): Path<String>,
    Json(req): Json<MovePaneRequest>,
) -> impl IntoResponse {
    // Reject same-tab moves.
    if req.source_tab_id == dst_tab_id {
        return AppError::bad_request("move_same_tab", "source and destination tab must differ")
            .into_response();
    }

    // Load source tab layout.
    let Some(src_val) = manager.tab_layout_entry(&req.source_tab_id) else {
        return AppError::not_found("source_tab_not_found", "source tab not found").into_response();
    };
    let Some(src_layout) = src_val.layout_json() else {
        return AppError::internal("source_tab_has_no_layout", "source tab has no layout")
            .into_response();
    };

    // Load destination tab layout.
    let Some(dst_val) = manager.tab_layout_entry(&dst_tab_id) else {
        return AppError::not_found("destination_tab_not_found", "destination tab not found")
            .into_response();
    };
    let Some(dst_layout) = dst_val.layout_json() else {
        return AppError::internal(
            "destination_tab_has_no_layout",
            "destination tab has no layout",
        )
        .into_response();
    };

    // Verify target pane exists in destination layout.
    let dst_leaf_ids = session::collect_leaf_pane_ids(&dst_layout);
    if !dst_leaf_ids.contains(&req.target_pane_id) {
        return AppError::not_found(
            "target_pane_not_found",
            "target pane not found in destination tab",
        )
        .into_response();
    }

    match req.source_pane_id {
        // Mode A: move whole source tab as subtree.
        None => {
            let subtree = src_layout.clone();
            let Some(new_dst_layout) = session::insert_subtree_into_layout(
                &dst_layout,
                &req.target_pane_id,
                &req.direction,
                subtree,
            ) else {
                return AppError::internal("insert_subtree_failed", "failed to insert subtree")
                    .into_response();
            };

            let active_pane_id = session::first_leaf_id(&new_dst_layout)
                .unwrap_or_else(|| req.target_pane_id.clone());

            // Remove source tab (PTY sessions are preserved).
            manager.remove_tab(&req.source_tab_id);

            manager.insert_tab(
                dst_tab_id.clone(),
                serde_json::json!({
                    "layout": new_dst_layout.clone(),
                    "active_pane_id": active_pane_id.clone(),
                }),
            );

            // Broadcast: dst layout first, then src tab closed.
            manager.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: dst_tab_id.clone(),
                layout: WireLayout::from_value(new_dst_layout.clone()),
                active_pane_id: active_pane_id.clone(),
            });
            manager.broadcast_sync(&SyncMsg::TabClosed { pane_id: req.source_tab_id.clone() });

            Json(MovePaneResponse {
                source_layout: None,
                layout: new_dst_layout,
                active_pane_id,
                mode: MoveMode::A,
            })
            .into_response()
        }
        // Mode B: move single pane across tabs.
        Some(source_pane_id) => {
            // Source must have at least 2 leaves.
            let src_leaf_ids = session::collect_leaf_pane_ids(&src_layout);
            if src_leaf_ids.len() < 2 {
                return AppError::bad_request(
                    "not_enough_panes",
                    "source tab must have at least 2 panes to move one out",
                )
                .into_response();
            }
            if !src_leaf_ids.contains(&source_pane_id) {
                return AppError::not_found(
                    "source_pane_not_found",
                    "source pane not found in source tab",
                )
                .into_response();
            }

            // Extract the leaf to be moved.
            let Some(moved_leaf) = session::extract_leaf_from_layout(&src_layout, &source_pane_id)
            else {
                return AppError::internal("extract_failed", "failed to extract source leaf")
                    .into_response();
            };

            // Remove from source layout.
            let Some(new_src_layout) =
                session::remove_pane_from_layout(&src_layout, &source_pane_id)
            else {
                return AppError::internal(
                    "source_layout_update_failed",
                    "failed to update source layout",
                )
                .into_response();
            };

            // Insert into destination layout.
            let Some(new_dst_layout) = session::insert_subtree_into_layout(
                &dst_layout,
                &req.target_pane_id,
                &req.direction,
                moved_leaf,
            ) else {
                return AppError::internal(
                    "destination_layout_update_failed",
                    "failed to update destination layout",
                )
                .into_response();
            };

            let active_pane_id = source_pane_id.clone();

            manager.insert_tab(
                req.source_tab_id.clone(),
                serde_json::json!({
                    "layout": new_src_layout.clone(),
                    "active_pane_id": session::first_leaf_id(&new_src_layout)
                        .unwrap_or_else(|| req.target_pane_id.clone()),
                }),
            );
            manager.insert_tab(
                dst_tab_id.clone(),
                serde_json::json!({
                    "layout": new_dst_layout.clone(),
                    "active_pane_id": active_pane_id.clone(),
                }),
            );

            manager.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: req.source_tab_id.clone(),
                layout: WireLayout::from_value(new_src_layout.clone()),
                active_pane_id: session::first_leaf_id(&new_src_layout)
                    .unwrap_or_else(|| req.target_pane_id.clone()),
            });
            manager.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: dst_tab_id.clone(),
                layout: WireLayout::from_value(new_dst_layout.clone()),
                active_pane_id: active_pane_id.clone(),
            });

            Json(MovePaneResponse {
                source_layout: Some(new_src_layout),
                layout: new_dst_layout,
                active_pane_id,
                mode: MoveMode::B,
            })
            .into_response()
        }
    }
}

#[allow(clippy::unused_async, clippy::too_many_lines)]
pub async fn extract_pane(
    State(manager): State<Arc<SessionManager>>,
    Json(req): Json<ExtractPaneRequest>,
) -> impl IntoResponse {
    // Load source tab layout.
    let Some(src_val) = manager.tab_layout_entry(&req.source_tab_id) else {
        return AppError::not_found("source_tab_not_found", "source tab not found").into_response();
    };
    let Some(src_layout) = src_val.layout_json() else {
        return AppError::internal("source_tab_has_no_layout", "source tab has no layout")
            .into_response();
    };

    // Source must have at least 2 leaves.
    let src_leaf_ids = session::collect_leaf_pane_ids(&src_layout);
    if src_leaf_ids.len() < 2 {
        return AppError::bad_request(
            "not_enough_panes",
            "source tab must have at least 2 panes to extract one",
        )
        .into_response();
    }
    if !src_leaf_ids.contains(&req.pane_id) {
        return AppError::not_found("pane_not_in_source", "pane not found in source tab")
            .into_response();
    }

    // Extract the leaf.
    let Some(moved_leaf) = session::extract_leaf_from_layout(&src_layout, &req.pane_id) else {
        return AppError::internal("extract_failed", "failed to extract leaf").into_response();
    };

    // Remove from source layout.
    let Some(new_src_layout) = session::remove_pane_from_layout(&src_layout, &req.pane_id) else {
        return AppError::internal("source_layout_update_failed", "failed to update source layout")
            .into_response();
    };

    // Create new tab with the extracted leaf as root layout.
    let new_tab_id = uuid::Uuid::new_v4().to_string();
    let new_layout = moved_leaf;
    let active_pane_id = req.pane_id.clone();

    manager.insert_tab(
        req.source_tab_id.clone(),
        serde_json::json!({
            "layout": new_src_layout.clone(),
            "active_pane_id": session::first_leaf_id(&new_src_layout)
                .unwrap_or_else(|| req.pane_id.clone()),
        }),
    );
    manager.insert_tab(
        new_tab_id.clone(),
        serde_json::json!({
            "layout": new_layout.clone(),
            "active_pane_id": active_pane_id.clone(),
        }),
    );

    manager.broadcast_sync(&SyncMsg::LayoutUpdated {
        pane_id: req.source_tab_id.clone(),
        layout: WireLayout::from_value(new_src_layout.clone()),
        active_pane_id: session::first_leaf_id(&new_src_layout)
            .unwrap_or_else(|| req.pane_id.clone()),
    });
    // Derive workspace metadata from the extracted pane's live PTY session.
    // The new tab must carry the pane's real cwd/connection/workspace or the
    // frontend drops it into the default workspace (previously broadcast
    // `cwd: None`).
    let cwd = manager.sessions.get(&req.pane_id).and_then(|session| {
        session.cwd_for_workspace().map(|path| path.to_string_lossy().to_string())
    });
    let connection_id = manager
        .sessions
        .get(&req.pane_id)
        .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.profile_id.clone()));
    // An explicit assignment on the source tab wins over SSH-derived
    // attribution, then the pane's SSH params, then nothing.
    let source_explicit_workspace = manager.explicit_tab_workspace(&req.source_tab_id);
    let workspace_id = source_explicit_workspace.clone().or_else(|| {
        manager
            .sessions
            .get(&req.pane_id)
            .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.workspace_id.clone()))
    });
    // Persist a transferred explicit assignment so subsequent `tab_list`
    // round-trips keep the tab in the same workspace.
    if let Some(explicit) = source_explicit_workspace {
        manager.set_tab_workspace(&new_tab_id, Some(explicit));
    }

    manager.broadcast_sync(&SyncMsg::TabCreated {
        tab_id: new_tab_id.clone(),
        pane_id: active_pane_id.clone(),
        layout: Some(WireLayout::from_value(new_layout.clone())),
        cwd: cwd.clone(),
        connection_id: connection_id.clone(),
        workspace_id: workspace_id.clone(),
    });

    Json(ExtractPaneResponse {
        new_tab_id,
        pane_id: active_pane_id,
        source_layout: new_src_layout,
        cwd,
        connection_id,
        workspace_id,
    })
    .into_response()
}

#[allow(clippy::unused_async)]
pub async fn close_pane(
    State(manager): State<Arc<SessionManager>>,
    Path((tab_id, pane_id)): Path<(String, String)>,
) -> impl IntoResponse {
    // Verify tab exists
    let Some(tab_val) = manager.tab_layout_entry(&tab_id) else {
        return AppError::not_found("tab_not_found", "tab not found").into_response();
    };

    let Some(layout) = tab_val.layout_json() else {
        return AppError::internal("tab_has_no_layout", "tab has no layout").into_response();
    };

    // Verify pane exists in layout
    let leaf_ids = session::collect_leaf_pane_ids(&layout);
    if !leaf_ids.contains(&pane_id) {
        return AppError::not_found("pane_not_found", "pane not found in tab").into_response();
    }

    // Unified pane close also handles non-terminal leaves that own no session.
    manager.close_pane(&pane_id);
    Json(ClosePaneResponse { ok: true, tab_closed: leaf_ids.len() <= 1 }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn activate_pane(
    State(manager): State<Arc<SessionManager>>,
    Path((tab_id, pane_id)): Path<(String, String)>,
) -> impl IntoResponse {
    // Verify tab exists
    let Some(tab_val) = manager.tab_layout_entry(&tab_id) else {
        return AppError::not_found("tab_not_found", "tab not found").into_response();
    };

    // Verify pane exists in layout
    let layout = tab_val.layout_json().unwrap_or(serde_json::Value::Null);
    let leaf_ids = session::collect_leaf_pane_ids(&layout);
    if !leaf_ids.contains(&pane_id) {
        return AppError::not_found("pane_not_found", "pane not found in tab").into_response();
    }

    // Update active pane
    manager.update_layout(
        tab_id.clone(),
        serde_json::json!({
            "layout": layout,
            "active_pane_id": pane_id.clone(),
        }),
        Some(pane_id.clone()),
    );

    // Broadcast to all sync clients
    manager.broadcast_sync(&SyncMsg::TabActivated { pane_id });

    Json(crate::api::types::OkResponse { ok: true }).into_response()
}

#[allow(clippy::unused_async)]
pub async fn update_layout(
    State(manager): State<Arc<SessionManager>>,
    Path(tab_id): Path<String>,
    Json(req): Json<UpdateLayoutRequest>,
) -> impl IntoResponse {
    // Verify tab exists
    if !manager.has_tab(&tab_id) {
        return AppError::not_found("tab_not_found", "tab not found").into_response();
    }

    // Reject a layout the typed parser cannot read. The tab keeps its last
    // valid layout instead of being overwritten with something the server
    // would have to treat as opaque.
    if let Err(error) = session::PaneLayout::validate_input(&req.layout) {
        return AppError::bad_request("invalid_layout", error.to_string()).into_response();
    }

    // Store updated layout. Detached windows pass `activate: false` so their
    // focus changes do not move the server-global active pane.
    manager.update_layout(
        tab_id.clone(),
        serde_json::json!({
            "layout": req.layout.clone(),
            "active_pane_id": req.active_pane_id.clone(),
        }),
        req.activate.unwrap_or(true).then(|| req.active_pane_id.clone()),
    );

    // Broadcast to all sync clients
    manager.broadcast_sync(&SyncMsg::LayoutUpdated {
        pane_id: tab_id,
        layout: WireLayout::from_value(req.layout),
        active_pane_id: req.active_pane_id,
    });

    Json(crate::api::types::OkResponse { ok: true }).into_response()
}
