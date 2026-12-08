use std::sync::Arc;

use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};

use crate::context::SessionCtx;
use crate::error::AppError;
use crate::session::WireLayout;
use crate::session::{SessionManager, SshSessionParams, SyncMsg};
use crate::ssh;

// ─── POST /api/tabs/ssh/quick ────────────────────────────────────

pub async fn create_ssh_quick_tab(
    State(manager): State<Arc<SessionManager>>,
    Json(req): Json<ssh::SshConnectRequest>,
) -> impl IntoResponse {
    let tab_id = uuid::Uuid::new_v4().to_string();
    let pane_id = uuid::Uuid::new_v4().to_string();

    let params = req.to_params();

    // 创建 SSH 会话
    let (session, _shell_type) =
        match ssh::create_ssh_session(&manager, &pane_id, params, None).await {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("Failed to create SSH session: {}", e);
                return AppError::internal("ssh_tab_failed", e).into_response();
            }
        };

    // 创建初始布局
    let layout = serde_json::json!({
        "type": "leaf",
        "paneId": pane_id,
        "title": format!("{}@{}", req.username, req.host),
        "shell_type": "ssh",
        "ratio": 1,
        "zoomed": false,
    });

    // 存储 tab
    if !manager.insert_tab_for_session(
        &pane_id,
        &session,
        tab_id.clone(),
        serde_json::json!({
            "layout": layout.clone(),
            "active_pane_id": pane_id.clone(),
        }),
        pane_id.clone(),
    ) {
        return AppError::new(
            StatusCode::GONE,
            "session_died_early",
            "SSH session exited before tab publication",
        )
        .into_response();
    }

    // 广播
    manager.broadcast_sync(&SyncMsg::TabCreated {
        tab_id: tab_id.clone(),
        pane_id: pane_id.clone(),
        layout: Some(WireLayout::from_value(layout.clone())),
        cwd: None,
        connection_id: req.profile_id.clone(),
        workspace_id: None,
    });
    manager.recheck_publish_or_correct(&pane_id, &session);

    Json(super::types::CreateSshQuickTabResponse {
        tab_id,
        pane_id,
        layout,
        connection_id: req.profile_id,
    })
    .into_response()
}

// ─── POST /api/tabs/ssh ──────────────────────────────────────────

pub async fn create_ssh_tab(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    Json(req): Json<ssh::SshProfileConnectRequest>,
) -> impl IntoResponse {
    let tab_id = uuid::Uuid::new_v4().to_string();
    let pane_id = uuid::Uuid::new_v4().to_string();

    // 从 settings 查找 profile
    let params = {
        let settings = settings.read().await;
        let profile = settings.ssh_profiles.iter().find(|p| p.id == req.profile_id);
        match profile {
            Some(profile) => SshSessionParams {
                host: profile.host.clone(),
                port: profile.port,
                username: profile.username.clone(),
                auth_method: profile.auth_method.clone(),
                default_command: profile.default_command.clone(),
                profile_id: Some(profile.id.clone()),
                workspace_id: req.workspace_id.clone(),
                initial_cwd: req.initial_cwd.clone(),
            },
            None => {
                return AppError::not_found("profile_not_found", "profile not found")
                    .into_response();
            }
        }
    };

    let tab_title = format!("{}@{}", params.username, params.host);

    // 创建 SSH 会话
    let (session, _shell_type) =
        match ssh::create_ssh_session(&manager, &pane_id, params, None).await {
            Ok(x) => x,
            Err(e) => {
                tracing::error!("Failed to create SSH session: {}", e);
                return AppError::internal("ssh_tab_failed", e).into_response();
            }
        };

    // 创建初始布局
    let layout = serde_json::json!({
        "type": "leaf",
        "paneId": pane_id,
        "title": tab_title,
        "shell_type": "ssh",
        "ratio": 1,
        "zoomed": false,
    });

    // 存储 tab
    if !manager.insert_tab_for_session(
        &pane_id,
        &session,
        tab_id.clone(),
        serde_json::json!({
            "layout": layout.clone(),
            "active_pane_id": pane_id.clone(),
        }),
        pane_id.clone(),
    ) {
        return AppError::new(
            StatusCode::GONE,
            "session_died_early",
            "SSH session exited before tab publication",
        )
        .into_response();
    }

    // 广播
    manager.broadcast_sync(&SyncMsg::TabCreated {
        tab_id: tab_id.clone(),
        pane_id: pane_id.clone(),
        layout: Some(WireLayout::from_value(layout.clone())),
        cwd: None,
        connection_id: Some(req.profile_id.clone()),
        workspace_id: req.workspace_id.clone(),
    });
    manager.recheck_publish_or_correct(&pane_id, &session);

    Json(super::types::CreateSshTabResponse {
        tab_id,
        pane_id,
        layout,
        connection_id: req.profile_id,
        workspace_id: req.workspace_id,
    })
    .into_response()
}
