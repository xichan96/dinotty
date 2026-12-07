use axum::{
    extract::{rejection::JsonRejection, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

use crate::attention::ProducerOutcome;
use crate::error::AppError;

use super::types::{
    NotifyAcceptedNotifResponse, NotifyAcceptedPaneResponse, NotifyRequest, NotifyStatusResponse,
    ProducerProcessResult,
};
use crate::context::NotificationCtx;

pub async fn post_notify(
    State(NotificationCtx { notifier, manager }): State<NotificationCtx>,
    payload: Result<Json<NotifyRequest>, JsonRejection>,
) -> Response {
    let Ok(Json(req)) = payload else {
        return AppError::bad_request("malformed_notification", "malformed").into_response();
    };
    match notifier.process_notify(req, |pane_id| {
        manager.is_pane_in_any_tab(pane_id) && manager.sessions.contains_key(pane_id)
    }) {
        ProducerProcessResult::Outcome(outcome) => producer_response(outcome),
        ProducerProcessResult::Conflict => {
            (StatusCode::CONFLICT, Json(NotifyStatusResponse::Conflict)).into_response()
        }
        ProducerProcessResult::Retry => {
            (StatusCode::SERVICE_UNAVAILABLE, Json(NotifyStatusResponse::Retry)).into_response()
        }
        ProducerProcessResult::Malformed(error) => {
            AppError::bad_request("malformed_notification", error).into_response()
        }
    }
}

pub(crate) fn producer_response(outcome: ProducerOutcome) -> Response {
    match outcome {
        ProducerOutcome::AcceptedPane { pane_id, event_seq, revision } => (
            StatusCode::OK,
            Json(NotifyAcceptedPaneResponse {
                pane_id,
                event_seq: event_seq.to_string(),
                revision: revision.to_string(),
            }),
        )
            .into_response(),
        ProducerOutcome::AcceptedNotif { notif_id, event_seq, revision } => (
            StatusCode::OK,
            Json(NotifyAcceptedNotifResponse {
                notif_id,
                event_seq: event_seq.to_string(),
                revision: revision.to_string(),
            }),
        )
            .into_response(),
        ProducerOutcome::Suppressed { reason } => {
            (StatusCode::OK, Json(NotifyStatusResponse::Suppressed { reason })).into_response()
        }
        ProducerOutcome::NotFound => {
            (StatusCode::NOT_FOUND, Json(NotifyStatusResponse::NotFound)).into_response()
        }
    }
}
