//! Workspace handler tests, grouped by the endpoint or helper under test.

use axum::body::to_bytes;
use std::path::PathBuf;
use std::sync::Arc;

use crate::session::{CwdState, Session, SessionBackend, SessionStatus, SyncState};
use crate::vt_screen::VirtualScreen;

mod listing;
mod meta;
mod misc;
mod mutations;
mod path;
mod raw;
mod resolve;
mod search;
mod upload;

async fn response_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn workspace_session(root: PathBuf) -> Arc<Session> {
    let (resize_tx, _resize_rx) = tokio::sync::watch::channel(None);
    let (output_tx, output_rx) = tokio::sync::mpsc::unbounded_channel();
    Arc::new(Session {
        backend: tokio::sync::Mutex::new(SessionBackend::Exited),
        ssh_params: None,
        screen: std::sync::Mutex::new(VirtualScreen::new(80, 24)),
        clients: std::sync::Mutex::new(Vec::new()),
        next_client_id: std::sync::atomic::AtomicU64::new(1),
        tauri_client_id: std::sync::Mutex::new(None),
        input_tx: std::sync::Mutex::new(None),
        status: std::sync::Mutex::new(SessionStatus::Connected),
        is_connected: std::sync::atomic::AtomicBool::new(true),
        size: std::sync::Mutex::new((80, 24)),
        size_owner: std::sync::Mutex::new(None),
        resize_gate: tokio::sync::Mutex::new(()),
        exited: std::sync::Mutex::new(false),
        shell_type: "sh".to_string(),
        shell_launch_kind: crate::platform::shell::ShellLaunchKind::Native,
        tauri_on_exit: std::sync::Mutex::new(None),
        cwd_state: std::sync::Mutex::new(CwdState {
            cwd: root.clone(),
            host_cwd: Some(root),
            sniff_buf: Vec::new(),
        }),
        sync: std::sync::Mutex::new(SyncState::default()),
        #[cfg(test)]
        sync_disable_hook: std::sync::Mutex::new(None),
        resize_tx,
        ssh_cmd_tx: std::sync::Mutex::new(None),
        ssh_handle: tokio::sync::Mutex::new(None),
        sftp_session: std::sync::Mutex::new(None),
        remote_home: std::sync::Mutex::new(None),
        remote_user: std::sync::Mutex::new(None),
        output_tx,
        output_rx: std::sync::Mutex::new(Some(output_rx)),
        pending_results: std::sync::Mutex::new(Vec::new()),
    })
}
