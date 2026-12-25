//! Shared workflow route table.
//!
//! Both composition roots mount these routes with `.merge(workflow::router())`.

use std::sync::Arc;

use axum::{
    extract::FromRef,
    routing::{get, post},
    Router,
};

use crate::context::SessionCtx;
use crate::platform::shell_probe::ShellProbeService;
use crate::session::SessionManager;

use super::{
    attach, delete_run, get_run, list_runs, post_signal, run_action, sequence_add, worker_add,
};

/// Workflow run / sequence / worker routes, shared by every host.
pub fn router<S>() -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    Arc<SessionManager>: FromRef<S>,
    SessionCtx: FromRef<S>,
    Arc<ShellProbeService>: FromRef<S>,
{
    Router::new()
        .route("/api/workflows/attach", post(attach))
        .route("/api/workflows/runs", get(list_runs))
        .route("/api/workflows/runs/:id", get(get_run).delete(delete_run))
        .route("/api/workflows/runs/:id/sequence", post(sequence_add))
        .route("/api/workflows/runs/:id/workers", post(worker_add))
        .route("/api/workflows/runs/:id/actions", post(run_action))
        .route("/api/signal", post(post_signal))
}
