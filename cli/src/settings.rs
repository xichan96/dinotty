//! `dinotty settings` and `dinotty notify` helpers.

use serde_json::Value;

use crate::api::HttpClient;
use crate::error::CliError;

/// `GET /api/settings`.
///
/// # Errors
/// Returns API/connection errors.
pub fn get_settings(http: &HttpClient) -> Result<Value, CliError> {
    http.get("/api/settings")
}

/// `PUT /api/settings` with the whole settings object.
///
/// # Errors
/// Returns API/connection errors.
pub fn put_settings(http: &HttpClient, settings: &Value) -> Result<Value, CliError> {
    http.put("/api/settings", settings)
}

/// `POST /api/notify`.
///
/// # Errors
/// Returns API/connection errors.
pub fn post_notify(http: &HttpClient, payload: &Value) -> Result<Value, CliError> {
    http.post("/api/notify", payload)
}

/// Resolve a dot-separated path in a settings object. Numeric segments index
/// arrays. An empty path returns the whole value.
#[must_use]
pub fn settings_value<'a>(settings: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(settings);
    }
    let mut current = settings;
    for segment in path.split('.') {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// Replace the value at a dot-separated settings path.
///
/// # Errors
/// Returns `PATH_NOT_FOUND` when a segment is missing or an array index is out
/// of range.
pub fn settings_set_value(settings: &mut Value, path: &str, value: Value) -> Result<(), CliError> {
    let parts: Vec<&str> = path.split('.').collect();
    set_at(settings, &parts, value).map_err(|message| {
        CliError::runtime("PATH_NOT_FOUND", message)
            .with_hint("run `dinotty settings get` to inspect the current settings")
    })
}

fn set_at(current: &mut Value, parts: &[&str], value: Value) -> Result<(), String> {
    let Some((head, rest)) = parts.split_first() else {
        *current = value;
        return Ok(());
    };
    match current {
        Value::Object(map) => {
            let entry =
                map.get_mut(*head).ok_or_else(|| format!("settings path not found: {head}"))?;
            set_at(entry, rest, value)
        }
        Value::Array(items) => {
            let index = head
                .parse::<usize>()
                .map_err(|_| format!("expected an array index at {head:?}"))?;
            let entry = items
                .get_mut(index)
                .ok_or_else(|| format!("array index {index} is out of range"))?;
            set_at(entry, rest, value)
        }
        _ => Err(format!("cannot descend into {head:?}: it is not an object or array")),
    }
}

/// Apply an RFC 7386 merge patch: objects merge recursively, null deletes a
/// key, and everything else replaces the target.
pub fn merge_settings_patch(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                if value.is_null() {
                    target.remove(key);
                } else {
                    merge_settings_patch(target.entry(key.clone()).or_insert(Value::Null), value);
                }
            }
        }
        (target, patch) => *target = patch.clone(),
    }
}

/// Mark a fetched settings object as written by a current-schema client so the
/// server does not apply legacy-field preservation on PUT.
pub fn prepare_settings_put(settings: &mut Value) {
    if let Some(version) = settings.get("settings_version").cloned() {
        settings["client_settings_version"] = version;
    }
}

/// Replace password/passphrase/private-key/token strings with `<redacted>`.
/// Used by `settings get` unless `--reveal` is passed; the write path must keep
/// the real values.
pub fn redact_settings_secrets(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if matches!(
                    key.as_str(),
                    "password" | "passphrase" | "private_key" | "token" | "auth_token"
                ) && child.as_str().is_some_and(|text| !text.is_empty())
                {
                    *child = Value::String("<redacted>".into());
                } else {
                    redact_settings_secrets(child);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_settings_secrets(item);
            }
        }
        _ => {}
    }
}

#[must_use]
pub fn notify_payload(
    body: &str,
    title: Option<&str>,
    notification_type: &str,
    pane_id: Option<&str>,
) -> Value {
    let mut payload = serde_json::json!({
        "body": body,
        "notification_type": notification_type,
    });
    if let Some(title) = title {
        payload["title"] = Value::String(title.to_string());
    }
    if let Some(pane_id) = pane_id {
        payload["pane_id"] = Value::String(pane_id.to_string());
    }
    payload
}

#[must_use]
pub fn notify_summary(value: &Value) -> String {
    if let Some(status) = value.get("status").and_then(Value::as_str) {
        if let Some(reason) = value.get("reason").and_then(Value::as_str) {
            return format!("Notification {status}: {reason}");
        }
        return format!("Notification {status}.");
    }
    "Notification sent.".to_string()
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
