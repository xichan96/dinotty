//! Read-only and input commands built on the HTTP client.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{encode_component, HttpClient};
use crate::args::WaitUntil;
use crate::error::CliError;

/// `GET /api/sessions` - requires Open API to be enabled.
///
/// # Errors
/// Returns API/connection errors.
pub fn sessions(http: &HttpClient) -> Result<Value, CliError> {
    http.get("/api/sessions")
}

/// `GET /api/tabs`.
///
/// # Errors
/// Returns API/connection errors.
pub fn tabs(http: &HttpClient) -> Result<Value, CliError> {
    http.get("/api/tabs")
}

/// `POST /api/tabs`.
///
/// # Errors
/// Returns API/connection errors.
pub fn create_tab(http: &HttpClient, payload: &Value) -> Result<Value, CliError> {
    http.post("/api/tabs", payload)
}

/// Build the `POST /api/tabs` body.
///
/// The HTTP API has no `env` field, so `--env` assignments reuse the
/// documented `/usr/bin/env KEY=VALUE …` argv prefix.
///
/// # Errors
/// Returns a usage error when `env` is supplied without an argv or on a
/// platform without `/usr/bin/env`.
pub fn tabs_create_payload(
    cwd: Option<&std::path::Path>,
    title: Option<&str>,
    env: &[(String, String)],
    argv: &[String],
) -> Result<Value, CliError> {
    let argv = if env.is_empty() {
        argv.to_vec()
    } else {
        if argv.is_empty() {
            return Err(CliError::usage(
                "--env requires an argv command (the API has no env field)",
            ));
        }
        if !cfg!(unix) {
            return Err(CliError::usage(
                "--env is supported on POSIX platforms only (it prefixes the argv with /usr/bin/env)",
            ));
        }
        let mut prefixed = Vec::with_capacity(argv.len() + env.len() + 1);
        prefixed.push("/usr/bin/env".to_string());
        prefixed.extend(env.iter().map(|(key, value)| format!("{key}={value}")));
        prefixed.extend_from_slice(argv);
        prefixed
    };

    let mut payload = serde_json::Map::new();
    if let Some(cwd) = cwd {
        payload.insert("cwd".into(), Value::String(cwd.to_string_lossy().into_owned()));
    }
    if let Some(title) = title {
        payload.insert("title".into(), Value::String(title.to_string()));
    }
    if !argv.is_empty() {
        payload
            .insert("argv".into(), Value::Array(argv.iter().cloned().map(Value::String).collect()));
    }
    Ok(Value::Object(payload))
}

/// `DELETE /api/tabs/:tab_id`.
///
/// # Errors
/// Returns API/connection errors.
pub fn close_tab(http: &HttpClient, tab_id: &str) -> Result<Value, CliError> {
    http.delete(&format!("/api/tabs/{}", encode_component(tab_id)))
}

/// `POST /api/tabs/:tab_id/rename`.
///
/// # Errors
/// Returns API/connection errors.
pub fn rename_tab(http: &HttpClient, tab_id: &str, title: &str) -> Result<Value, CliError> {
    http.post(
        &format!("/api/tabs/{}/rename", encode_component(tab_id)),
        &serde_json::json!({ "title": title }),
    )
}

/// `POST /api/tabs/:tab_id/pane` with a `SplitPaneRequest` body.
///
/// # Errors
/// Returns API/connection errors.
pub fn split_pane(
    http: &HttpClient,
    tab_id: &str,
    pane_id: &str,
    direction: &str,
    cwd: Option<&std::path::Path>,
) -> Result<Value, CliError> {
    let mut body = serde_json::json!({
        "pane_id": pane_id,
        "direction": direction,
    });
    if let Some(cwd) = cwd {
        body["cwd"] = Value::String(cwd.to_string_lossy().into_owned());
    }
    http.post(&format!("/api/tabs/{}/pane", encode_component(tab_id)), &body)
}

/// `PUT /api/tabs/:tab_id/pane/:pane_id/activate`.
///
/// # Errors
/// Returns API/connection errors.
pub fn activate_pane(http: &HttpClient, tab_id: &str, pane_id: &str) -> Result<Value, CliError> {
    http.put(
        &format!(
            "/api/tabs/{}/pane/{}/activate",
            encode_component(tab_id),
            encode_component(pane_id)
        ),
        &Value::Null,
    )
}

/// Resolve a tab's first pane id from `GET /api/tabs`.
///
/// # Errors
/// Returns `TAB_NOT_FOUND` when the tab is absent and API/connection errors
/// otherwise.
pub fn tab_pane_id(http: &HttpClient, tab_id: &str) -> Result<String, CliError> {
    let tabs = tabs(http)?;
    find_tab(&tabs, tab_id)
        .and_then(|tab| tab.get("pane_id").and_then(Value::as_str).map(str::to_string))
        .ok_or_else(|| {
            CliError::runtime("TAB_NOT_FOUND", format!("tab {tab_id} is not open"))
                .with_hint("run `dinotty tabs list` to see open tabs")
        })
}

fn find_tab<'a>(tabs: &'a Value, tab_id: &str) -> Option<&'a Value> {
    tabs.get("tabs")
        .and_then(Value::as_array)?
        .iter()
        .find(|tab| tab.get("tab_id").and_then(Value::as_str) == Some(tab_id))
}

/// `GET /api/workspace/list`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workspace_list(http: &HttpClient, pane_id: &str, path: &str) -> Result<Value, CliError> {
    http.get(&format!(
        "/api/workspace/list?pane_id={}&path={}",
        encode_component(pane_id),
        encode_component(path)
    ))
}

/// `GET /api/workspace/meta` (text preview capped at 512 KiB).
///
/// # Errors
/// Returns API/connection errors.
pub fn workspace_meta(http: &HttpClient, pane_id: &str, path: &str) -> Result<Value, CliError> {
    http.get(&format!(
        "/api/workspace/meta?pane_id={}&path={}",
        encode_component(pane_id),
        encode_component(path)
    ))
}

/// `GET /api/workspace/raw`, streamed into `out`.
///
/// # Errors
/// Returns API/connection errors and I/O errors while writing.
pub fn workspace_raw(
    http: &HttpClient,
    pane_id: &str,
    path: &str,
    out: &mut dyn std::io::Write,
) -> Result<crate::api::RawResponse, CliError> {
    http.download(
        &format!(
            "/api/workspace/raw?pane_id={}&path={}",
            encode_component(pane_id),
            encode_component(path)
        ),
        out,
    )
}

/// `PUT /api/workspace/file`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workspace_write(
    http: &HttpClient,
    pane_id: &str,
    path: &str,
    content: &str,
) -> Result<Value, CliError> {
    http.put(
        &format!(
            "/api/workspace/file?pane_id={}&path={}",
            encode_component(pane_id),
            encode_component(path)
        ),
        &serde_json::json!({ "content": content }),
    )
}

/// `GET /api/workspace/git-changes`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workspace_git_status(http: &HttpClient, pane_id: &str) -> Result<Value, CliError> {
    http.get(&format!("/api/workspace/git-changes?pane_id={}", encode_component(pane_id)))
}

/// `GET /api/workspace/git-file-diff`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workspace_git_diff(http: &HttpClient, pane_id: &str, path: &str) -> Result<Value, CliError> {
    http.get(&format!(
        "/api/workspace/git-file-diff?pane_id={}&path={}",
        encode_component(pane_id),
        encode_component(path)
    ))
}

/// `POST /api/sessions/:pane/input` - requires Open API to be enabled.
///
/// # Errors
/// Returns API/connection errors.
pub fn send_input(http: &HttpClient, pane_id: &str, text: &str) -> Result<Value, CliError> {
    http.post(
        &format!("/api/sessions/{}/input", encode_component(pane_id)),
        &serde_json::json!({ "data": text }),
    )
}

/// `GET /api/sessions/:pane/screen` - requires Open API to be enabled.
///
/// # Errors
/// Returns API/connection errors.
pub fn screen(http: &HttpClient, pane_id: &str, ansi: bool) -> Result<Value, CliError> {
    let format = if ansi { "ansi" } else { "plain" };
    http.get(&format!("/api/sessions/{}/screen?format={format}", encode_component(pane_id)))
}

/// Why `dinotty wait` stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    Approval,
    Change,
    Idle,
    Timeout,
}

impl WaitReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Change => "change",
            Self::Idle => "idle",
            Self::Timeout => "timeout",
        }
    }
}

/// A pane event observed by `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitEvent {
    pub pane_id: String,
    pub reason: WaitReason,
    pub content: String,
}

/// The terminal state of `dinotty wait`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    Event(WaitEvent),
    Timeout { waited: Duration },
}

const APPROVAL_MARKERS: &[&str] =
    &["to proceed?", "do you want to", "would you like to", "allow this"];

/// Only the bottom of the screen is considered, so an approval prompt that has
/// scrolled into history does not wake the supervisor again.
const APPROVAL_TAIL_LINES: usize = 20;

/// Heuristic approval-prompt detection over the last [`APPROVAL_TAIL_LINES`]
/// lines of a pane's screen.
#[must_use]
pub fn looks_like_approval(content: &str) -> bool {
    let start = content.lines().count().saturating_sub(APPROVAL_TAIL_LINES);
    let tail = content.lines().skip(start).collect::<Vec<_>>().join("\n");
    let lower = tail.to_ascii_lowercase();
    APPROVAL_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Tracks per-pane screen snapshots and reports the first condition that
/// matches. Kept separate from the polling loop so it can be unit-tested
/// without an HTTP server.
#[derive(Clone, Debug)]
pub struct WaitTracker {
    until: Vec<WaitUntil>,
    idle_for: Duration,
    last: HashMap<String, String>,
    unchanged_since: HashMap<String, Instant>,
}

impl WaitTracker {
    #[must_use]
    pub fn new(until: Vec<WaitUntil>, idle_for: Duration) -> Self {
        Self { until, idle_for, last: HashMap::new(), unchanged_since: HashMap::new() }
    }

    /// Feed one screen sample; returns an event when a condition is met.
    ///
    /// Approval matches immediately. Change needs a previous sample to
    /// compare against. Idle requires the content to stay identical for
    /// `idle_for`.
    pub fn observe(&mut self, pane_id: &str, content: &str, now: Instant) -> Option<WaitEvent> {
        let previous = self.last.get(pane_id);
        let changed = previous.is_none_or(|previous| previous != content);
        if changed {
            self.unchanged_since.insert(pane_id.to_string(), now);
        }

        let reason = if self.until.contains(&WaitUntil::Approval) && looks_like_approval(content) {
            Some(WaitReason::Approval)
        } else if self.until.contains(&WaitUntil::Change)
            && previous.is_some_and(|previous| previous != content)
        {
            Some(WaitReason::Change)
        } else if self.until.contains(&WaitUntil::Idle)
            && self
                .unchanged_since
                .get(pane_id)
                .is_some_and(|since| now.saturating_duration_since(*since) >= self.idle_for)
        {
            Some(WaitReason::Idle)
        } else {
            None
        };

        self.last.insert(pane_id.to_string(), content.to_string());
        reason.map(|reason| WaitEvent {
            pane_id: pane_id.to_string(),
            reason,
            content: content.to_string(),
        })
    }
}

/// Poll `GET /api/sessions/:pane/screen` until a condition matches or the
/// timeout elapses. A zero timeout means "wait forever".
///
/// # Errors
/// Returns API/connection errors from the screen endpoint, annotated with the
/// pane being polled.
pub fn wait_for_event(
    http: &HttpClient,
    pane_ids: &[String],
    until: &[WaitUntil],
    timeout: Duration,
    interval: Duration,
    idle_for: Duration,
) -> Result<WaitOutcome, CliError> {
    let start = Instant::now();
    let mut tracker = WaitTracker::new(until.to_vec(), idle_for);

    loop {
        for pane_id in pane_ids {
            let response =
                screen(http, pane_id, false).map_err(|error| annotate_pane(error, pane_id))?;
            let content = screen_output(&response);
            if let Some(event) = tracker.observe(pane_id, &content, Instant::now()) {
                return Ok(WaitOutcome::Event(event));
            }
        }

        let elapsed = start.elapsed();
        if !timeout.is_zero() && elapsed >= timeout {
            return Ok(WaitOutcome::Timeout { waited: elapsed });
        }
        let sleep_for = if timeout.is_zero() {
            interval
        } else {
            interval.min(timeout.saturating_sub(elapsed))
        };
        if !sleep_for.is_zero() {
            std::thread::sleep(sleep_for);
        }
    }
}

fn annotate_pane(mut error: CliError, pane_id: &str) -> CliError {
    let context = format!("while waiting on pane {pane_id}");
    error.hint = Some(match error.hint {
        Some(hint) => format!("{hint}\n{context}"),
        None => context,
    });
    error
}

#[must_use]
pub fn wait_event_summary(event: &WaitEvent) -> String {
    format!("{} pane {}", event.reason.as_str(), event.pane_id)
}

#[must_use]
pub fn wait_timeout_summary(waited: Duration) -> String {
    format!("timeout after {}s", waited.as_secs())
}

#[must_use]
pub fn wait_event_json(event: &WaitEvent) -> Value {
    serde_json::json!({
        "reason": event.reason.as_str(),
        "pane_id": event.pane_id,
        "content": event.content,
    })
}

#[must_use]
pub fn wait_timeout_json(waited: Duration) -> Value {
    serde_json::json!({
        "reason": WaitReason::Timeout.as_str(),
        "waited_seconds": waited.as_secs(),
    })
}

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

/// # Errors
/// Returns an error when the payload cannot be pretty-printed.
pub fn print_json(value: &Value) -> Result<(), CliError> {
    let text = serde_json::to_string_pretty(value).map_err(|error| {
        CliError::runtime("INVALID_RESPONSE", format!("cannot serialise response: {error}"))
    })?;
    println!("{text}");
    Ok(())
}

#[must_use]
pub fn viewer_summary(value: &Value) -> String {
    let path = value.get("path").and_then(Value::as_str).unwrap_or("<unknown>");
    let request_id = value.get("request_id").and_then(Value::as_str).unwrap_or("<unknown>");
    let clients = value.get("delivered_clients").and_then(Value::as_u64).unwrap_or(0);
    format!("Opened {path}\nrequest_id: {request_id}\ndelivered_clients: {clients}")
}

/// Render `sessions list`.
///
/// `/api/sessions` currently returns `tab_id: null` even for panes that belong
/// to a tab, so `tabs` (the `/api/tabs` payload) is used to map pane id ->
/// tab id whenever the session field is missing.
#[must_use]
pub fn sessions_summary(value: &Value, tabs: Option<&Value>) -> String {
    let sessions = value.get("sessions").and_then(Value::as_array);
    let Some(sessions) = sessions.filter(|sessions| !sessions.is_empty()) else {
        return "No active sessions.".to_string();
    };
    let tab_ids = tabs.map_or_else(HashMap::default, pane_tab_map);

    let mut rows = vec![vec![
        "PANE ID".to_string(),
        "TAB ID".to_string(),
        "STATUS".to_string(),
        "SIZE".to_string(),
        "CWD".to_string(),
    ]];
    for session in sessions {
        rows.push(vec![
            string_field(session, "pane_id"),
            session_tab_id(session, &tab_ids),
            string_field(session, "status"),
            session.get("size").map_or_else(String::new, |size| {
                format!(
                    "{}x{}",
                    size.get("cols").and_then(Value::as_u64).unwrap_or(0),
                    size.get("rows").and_then(Value::as_u64).unwrap_or(0)
                )
            }),
            string_field(session, "cwd"),
        ]);
    }
    table(&rows)
}

/// Prefer the session's own `tab_id`; fall back to the pane -> tab mapping
/// built from `/api/tabs`.
fn session_tab_id(session: &Value, tab_ids: &HashMap<String, String>) -> String {
    if let Some(tab_id) =
        session.get("tab_id").and_then(Value::as_str).filter(|tab_id| !tab_id.is_empty())
    {
        return tab_id.to_string();
    }
    session
        .get("pane_id")
        .and_then(Value::as_str)
        .and_then(|pane_id| tab_ids.get(pane_id))
        .cloned()
        .unwrap_or_default()
}

/// Map every pane id in `/api/tabs` (top-level and nested layout leaves) to its
/// tab id.
fn pane_tab_map(tabs: &Value) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(tabs) = tabs.get("tabs").and_then(Value::as_array) else {
        return map;
    };
    for tab in tabs {
        let Some(tab_id) = tab.get("tab_id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(layout) = tab.get("layout") {
            let mut pane_ids = Vec::new();
            collect_layout_pane_ids(layout, &mut pane_ids);
            for pane_id in pane_ids {
                map.insert(pane_id, tab_id.to_string());
            }
        }
        if let Some(pane_id) = tab.get("pane_id").and_then(Value::as_str) {
            map.entry(pane_id.to_string()).or_insert_with(|| tab_id.to_string());
        }
    }
    map
}

fn collect_layout_pane_ids(node: &Value, out: &mut Vec<String>) {
    if let Some(pane_id) = node.get("paneId").and_then(Value::as_str) {
        out.push(pane_id.to_string());
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_layout_pane_ids(child, out);
        }
    }
}

#[must_use]
pub fn tabs_summary(value: &Value) -> String {
    let tabs = value.get("tabs").and_then(Value::as_array);
    let Some(tabs) = tabs.filter(|tabs| !tabs.is_empty()) else {
        return "No open tabs.".to_string();
    };

    let mut rows = vec![vec![
        "TAB ID".to_string(),
        "PANE ID".to_string(),
        "TITLE".to_string(),
        "CWD".to_string(),
    ]];
    for tab in tabs {
        rows.push(vec![
            string_field(tab, "tab_id"),
            string_field(tab, "pane_id"),
            tab_title(tab),
            string_field(tab, "cwd"),
        ]);
    }
    table(&rows)
}

#[must_use]
pub fn created_tab_summary(value: &Value) -> String {
    let tab_id = value.get("tab_id").and_then(Value::as_str).unwrap_or("<unknown>");
    let pane_id = value.get("pane_id").and_then(Value::as_str).unwrap_or("<unknown>");
    let cwd = value.get("cwd").and_then(Value::as_str).unwrap_or("-");
    format!("Created tab {tab_id}\npane_id: {pane_id}\ncwd: {cwd}")
}

#[must_use]
pub fn created_pane_summary(value: &Value, tab_id: &str) -> String {
    let pane_id = value.get("new_pane_id").and_then(Value::as_str).unwrap_or("<unknown>");
    format!("Created pane {pane_id} in tab {tab_id}.")
}

/// `workspace list` table: name, type, and size.
#[must_use]
pub fn workspace_list_summary(value: &Value) -> String {
    let entries = value.get("entries").and_then(Value::as_array);
    let Some(entries) = entries.filter(|entries| !entries.is_empty()) else {
        return "No entries.".to_string();
    };
    let mut rows = vec![vec!["NAME".to_string(), "TYPE".to_string(), "SIZE".to_string()]];
    for entry in entries {
        let name = string_field(entry, "name");
        let is_dir = entry.get("is_dir").and_then(Value::as_bool).unwrap_or(false);
        let is_symlink = entry.get("is_symlink").and_then(Value::as_bool).unwrap_or(false);
        let is_cycle = entry.get("is_cycle").and_then(Value::as_bool).unwrap_or(false);
        let kind = if is_cycle {
            "link (cycle)".to_string()
        } else if is_symlink {
            format!("{} (link)", if is_dir { "dir" } else { "file" })
        } else if is_dir {
            "dir".to_string()
        } else {
            "file".to_string()
        };
        let size = if is_dir {
            "-".to_string()
        } else {
            human_size(entry.get("size").and_then(Value::as_u64).unwrap_or(0))
        };
        rows.push(vec![name, kind, size]);
    }
    table(&rows)
}

#[allow(
    clippy::cast_precision_loss,
    reason = "byte sizes are rendered for display only; fractional KiB/MiB/GiB is intentional"
)]
fn human_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let bytes_f = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes_f < KIB * KIB {
        format!("{:.1} KiB", bytes_f / KIB)
    } else if bytes_f < KIB * KIB * KIB {
        format!("{:.1} MiB", bytes_f / (KIB * KIB))
    } else {
        format!("{:.1} GiB", bytes_f / (KIB * KIB * KIB))
    }
}

/// `workspace git status` from `/api/workspace/git-changes`.
#[must_use]
pub fn workspace_git_status_summary(value: &Value) -> String {
    if !value.get("is_git_repo").and_then(Value::as_bool).unwrap_or(false) {
        return "Not a git repository.".to_string();
    }
    let files = value.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut output = String::new();
    if let Some(root) = value.get("repo_root").and_then(Value::as_str) {
        output.push_str("repo: ");
        output.push_str(root);
        if let Some(head) = value.get("head").and_then(Value::as_str) {
            let short: String = head.chars().take(8).collect();
            let _ = write!(output, " (HEAD {short})");
        }
        output.push('\n');
    }
    if files.is_empty() {
        output.push_str("Working tree clean.");
        return output;
    }
    let mut rows = vec![vec!["STATUS".to_string(), "PATH".to_string(), "LINES".to_string()]];
    for file in &files {
        let status = string_field(file, "status");
        let path = if let Some(orig) = file.get("orig_path").and_then(Value::as_str) {
            format!("{orig} -> {}", string_field(file, "path"))
        } else {
            string_field(file, "path")
        };
        let lines = if file.get("binary").and_then(Value::as_bool).unwrap_or(false) {
            "binary".to_string()
        } else if file.get("conflicted").and_then(Value::as_bool).unwrap_or(false) {
            "conflict".to_string()
        } else {
            match (
                file.get("additions").and_then(Value::as_u64),
                file.get("deletions").and_then(Value::as_u64),
            ) {
                (Some(added), Some(removed)) => format!("+{added} -{removed}"),
                _ => "-".to_string(),
            }
        };
        rows.push(vec![status, path, lines]);
    }
    output.push_str(&table(&rows));
    if let Some(summary) = value.get("summary") {
        let count = summary.get("files").and_then(Value::as_u64).unwrap_or(0);
        let added = summary.get("additions").and_then(Value::as_u64).unwrap_or(0);
        let removed = summary.get("deletions").and_then(Value::as_u64).unwrap_or(0);
        let incomplete = !summary.get("counts_complete").and_then(Value::as_bool).unwrap_or(true);
        let _ = write!(
            output,
            "\n{count} file(s), +{added} -{removed}{}",
            if incomplete { " (counts incomplete)" } else { "" }
        );
    }
    output
}

/// `workspace git diff` from `/api/workspace/git-file-diff` (whole-file
/// contents for the working tree and HEAD).
#[must_use]
pub fn workspace_git_diff_summary(value: &Value) -> String {
    if !value.get("is_git_repo").and_then(Value::as_bool).unwrap_or(false) {
        return "Not a git repository.".to_string();
    }
    let path = value.get("path").and_then(Value::as_str).unwrap_or("<unknown>");
    let mut output = format!("path: {path}\nbase: {}\n", string_field(value, "base"));
    if value.get("binary").and_then(Value::as_bool).unwrap_or(false) {
        output.push_str("binary file: content not shown\n");
        return output;
    }
    if value.get("too_large").and_then(Value::as_bool).unwrap_or(false) {
        output.push_str("file too large: content not shown\n");
        return output;
    }
    let original = value.get("original").and_then(Value::as_str).unwrap_or("(not available)");
    let modified = value.get("modified").and_then(Value::as_str).unwrap_or("(not available)");
    output.push_str("\n--- original (HEAD) ---\n");
    output.push_str(original);
    if !original.ends_with('\n') {
        output.push('\n');
    }
    output.push_str("\n--- modified (working tree) ---\n");
    output.push_str(modified);
    if !modified.ends_with('\n') && !modified.is_empty() {
        output.push('\n');
    }
    output
}

/// Precedence: the explicit top-level `title` (written by `tabs rename`), then
/// `layout.title`, then the layout leaves (`layout.children[].title`) joined
/// with ` | `. Older tabs have no top-level title, so the layout fallbacks
/// still matter.
#[must_use]
pub fn tab_title(tab: &Value) -> String {
    if let Some(title) =
        tab.get("title").and_then(Value::as_str).filter(|title| !title.trim().is_empty())
    {
        return title.to_string();
    }
    if let Some(title) = tab
        .pointer("/layout/title")
        .and_then(Value::as_str)
        .filter(|title| !title.trim().is_empty())
    {
        return title.to_string();
    }
    let mut titles = Vec::new();
    if let Some(layout) = tab.get("layout") {
        collect_layout_titles(layout, &mut titles);
    }
    titles.join(" | ")
}

fn collect_layout_titles(node: &Value, out: &mut Vec<String>) {
    if let Some(title) = node.get("title").and_then(Value::as_str) {
        let title = title.trim();
        if !title.is_empty() && !out.iter().any(|existing| existing == title) {
            out.push(title.to_string());
        }
    }
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for child in children {
            collect_layout_titles(child, out);
        }
    }
}

fn string_field(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn table(rows: &[Vec<String>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0_usize; columns];
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    let mut output = String::new();
    for row in rows {
        let mut line = String::new();
        for (index, cell) in row.iter().enumerate() {
            if index + 1 == row.len() {
                line.push_str(cell);
            } else {
                line.push_str(cell);
                line.push_str(&" ".repeat(widths[index] - cell.chars().count() + 2));
            }
        }
        output.push_str(line.trim_end());
        output.push('\n');
    }
    output.pop();
    output
}

#[must_use]
pub fn input_summary(pane_id: &str, text: &str) -> String {
    let count = text.chars().count();
    let characters = if count == 1 { "character" } else { "characters" };
    format!("Sent {count} {characters} to {pane_id}.")
}

#[must_use]
pub fn screen_output(value: &Value) -> String {
    value.get("content").and_then(Value::as_str).unwrap_or("").to_string()
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
