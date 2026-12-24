//! Guard for automated input writes.
//!
//! Automated writers (Open API `/input`, `/api/input`, agent `/run` `/send`,
//! MCP tools) must not type into a pane whose visible screen is an approval
//! prompt or the queued-message editor: a stray Enter there could approve a
//! command or mangle the queue. The live screen is classified on every write
//! (not the sampled cache) so the decision is current. Human input paths
//! (`/ws` terminal, the sync client, template application) bypass this guard.

use crate::error::AppError;

use super::screen_classify::{classify_snapshot, ScreenState};
use super::Session;

/// Check the pane's current screen before an automated write.
///
/// # Errors
/// Returns `409 pane_needs_attention` with the matched kind/marker in the
/// message and details when the screen tail needs attention and `force` is
/// false.
pub(crate) fn guard_input(session: &Session, force: bool) -> Result<(), AppError> {
    if force {
        return Ok(());
    }
    let snapshot = {
        let screen = session.screen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        screen.snapshot_plain()
    };
    match classify_snapshot(&snapshot) {
        ScreenState::Clear => Ok(()),
        ScreenState::NeedsAttention { kind, marker } => Err(AppError::conflict(
            "pane_needs_attention",
            format!(
                "pane needs attention ({}) - matched {marker:?}; read the screen before writing or pass force",
                kind.as_str()
            ),
        )
        .with_details(serde_json::json!({ "kind": kind.as_str(), "marker": marker }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::test_support::stub_session;

    #[test]
    fn clear_screen_is_allowed() {
        let session = stub_session();
        session.screen.lock().unwrap().feed(b"$ ls\r\nfile.txt");
        assert!(guard_input(&session, false).is_ok());
    }

    #[test]
    fn approval_prompt_requires_force() {
        let session = stub_session();
        session.screen.lock().unwrap().feed(b"Do you want to proceed?");
        let error = guard_input(&session, false).unwrap_err();
        assert_eq!(error.status(), axum::http::StatusCode::CONFLICT);
        assert_eq!(error.code(), "pane_needs_attention");
        assert!(error.message().contains("approval"));
        assert!(error.message().contains("to proceed?"));
        assert!(guard_input(&session, true).is_ok());
    }

    #[test]
    fn queued_message_editor_requires_force() {
        let session = stub_session();
        session.screen.lock().unwrap().feed(b"Press up to edit queued messages");
        let error = guard_input(&session, false).unwrap_err();
        assert_eq!(error.code(), "pane_needs_attention");
        assert!(error.message().contains("queue"));
    }
}
