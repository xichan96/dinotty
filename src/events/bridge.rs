#![allow(clippy::must_use_candidate, clippy::needless_pass_by_value)]
use super::BusEvent;
use crate::session::SyncMsg;

/// Map a backend `BusEvent` to a generic `SyncMsg::Event` for plugin consumption.
///
/// Returns `None` for variants that already have a dedicated `SyncMsg` channel
/// (`TabCreated`, `TabClosed`) or are not server-native (`Custom` - emitted by
/// plugins themselves).
///
/// `CommandFinished.stdout` is intentionally **not** bridged: it can be large
/// and may contain sensitive output. Plugins subscribing to `command.finished`
/// only receive the command name, exit code, duration, and detection method.
#[allow(clippy::too_many_lines)]
pub fn map_bus_event_to_sync_event(event: &BusEvent) -> Option<SyncMsg> {
    let (event_name, data) = match event {
        BusEvent::CommandFinished { pane_id, command, exit_code, duration_ms, method, .. } => (
            "command.finished",
            serde_json::json!({
                "pane_id": pane_id,
                "command": command,
                "exit_code": exit_code,
                "duration_ms": duration_ms,
                "method": method,
            }),
        ),
        BusEvent::SessionCreated { pane_id, shell_type } => (
            "session.created",
            serde_json::json!({
                "pane_id": pane_id,
                "shell_type": shell_type,
            }),
        ),
        BusEvent::SessionClosed { pane_id, exit_code } => (
            "session.closed",
            serde_json::json!({
                "pane_id": pane_id,
                "exit_code": exit_code,
            }),
        ),
        BusEvent::AuthLoginFailed { ip, reason, attempt_count, locked_until } => (
            "auth.login_failed",
            serde_json::json!({
                "ip": ip,
                "reason": reason,
                "attempt_count": attempt_count,
                "locked_until": locked_until,
            }),
        ),
        BusEvent::VerificationCode { request_id, code, occurred_at } => (
            "auth.verification_code",
            serde_json::json!({
                "request_id": request_id,
                "code": code,
                "occurred_at": occurred_at,
            }),
        ),
        BusEvent::VerificationCodeConsumed { request_id, ip, user_agent, occurred_at } => (
            "auth.verification_code_consumed",
            serde_json::json!({
                "request_id": request_id,
                "ip": ip,
                "user_agent": user_agent,
                "occurred_at": occurred_at,
            }),
        ),
        BusEvent::TabCreated { tab_id, pane_id } => (
            "tab.created",
            serde_json::json!({
                "tab_id": tab_id,
                "pane_id": pane_id,
            }),
        ),
        BusEvent::TabClosed { tab_id } => (
            "tab.closed",
            serde_json::json!({
                "tab_id": tab_id,
            }),
        ),
        BusEvent::FileChanged { path, change_type } => (
            "file.changed",
            serde_json::json!({
                "path": path,
                "change_type": change_type,
            }),
        ),
        BusEvent::Notify { pane_id, title, body, notification_type, severity, occurred_at } => (
            "notification.received",
            serde_json::json!({
                "pane_id": pane_id,
                "title": title,
                "body": body,
                "notification_type": notification_type,
                "severity": severity,
                "occurred_at": occurred_at,
            }),
        ),
        BusEvent::ProcessExited { plugin_id, pid, exit_code } => (
            "process.exited",
            serde_json::json!({
                "plugin_id": plugin_id,
                "pid": pid,
                "exit_code": exit_code,
            }),
        ),
        BusEvent::PluginChanged { plugin_id, change } => (
            "plugin.changed",
            serde_json::json!({
                "plugin_id": plugin_id,
                "change": change,
            }),
        ),
        // Attention/worker signals are agent-facing; they stay on the event bus
        // and /ws/events rather than the plugin sync stream.
        BusEvent::PaneAttention { .. }
        | BusEvent::PaneChanged { .. }
        | BusEvent::WorkerSignal { .. }
        | BusEvent::Custom { .. } => return None,
    };
    Some(SyncMsg::Event {
        source_pane_id: None,
        plugin_id: None,
        target_plugin_id: None,
        event_name: event_name.to_string(),
        data,
    })
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
