//! Read-only and input commands built on the HTTP client.

use std::collections::HashMap;
use std::fmt::Write as _;

use serde_json::Value;

use crate::api::{encode_component, HttpClient};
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
pub fn send_input(
    http: &HttpClient,
    pane_id: &str,
    text: &str,
    force: bool,
) -> Result<Value, CliError> {
    http.post(
        &format!("/api/sessions/{}/input", encode_component(pane_id)),
        &serde_json::json!({ "data": text, "force": force }),
    )
}

/// `GET /api/attention` - panes whose sampled screen currently needs attention.
///
/// # Errors
/// Returns API/connection errors (including `open_api_disabled`).
pub fn attention(http: &HttpClient) -> Result<Value, CliError> {
    http.get("/api/attention")
}

/// `GET /api/workflows/runs/:id`.
///
/// # Errors
/// Returns API/connection errors (including `run_not_found`).
pub fn workflow_run(http: &HttpClient, run_id: &str) -> Result<Value, CliError> {
    http.get(&format!("/api/workflows/runs/{}", encode_component(run_id)))
}

/// `POST /api/signal` - worker signal HTTP fallback (OSC reserved sequence).
///
/// # Errors
/// Returns API/connection errors.
pub fn send_signal(
    http: &HttpClient,
    kind: &str,
    note: &str,
    pane_id: Option<&str>,
) -> Result<Value, CliError> {
    let mut payload = serde_json::json!({ "kind": kind, "note": note });
    if let Some(pane_id) = pane_id {
        payload["pane_id"] = serde_json::Value::String(pane_id.to_string());
    }
    http.post("/api/signal", &payload)
}

#[must_use]
pub fn signal_summary(value: &Value) -> String {
    let signal = value.get("signal");
    let kind = signal.and_then(|s| s.get("kind")).and_then(Value::as_str).unwrap_or("<unknown>");
    let pane = signal.and_then(|s| s.get("pane_id")).and_then(Value::as_str).unwrap_or("<unknown>");
    let worker = signal.and_then(|s| s.get("worker_id")).and_then(Value::as_str);
    match worker {
        Some(worker) => format!("Signal {kind} recorded for {worker} (pane {pane})."),
        None => format!("Signal {kind} recorded for pane {pane}."),
    }
}

/// `GET /api/sessions/:pane/screen` - requires Open API to be enabled.
///
/// # Errors
/// Returns API/connection errors.
pub fn screen(http: &HttpClient, pane_id: &str, ansi: bool) -> Result<Value, CliError> {
    let format = if ansi { "ansi" } else { "plain" };
    http.get(&format!("/api/sessions/{}/screen?format={format}", encode_component(pane_id)))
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

/// `POST /api/workflows/attach`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workflow_attach(
    http: &HttpClient,
    pane_id: &str,
    agent: Option<&str>,
) -> Result<Value, CliError> {
    let mut body = serde_json::json!({ "pane_id": pane_id });
    if let Some(agent) = agent {
        body["agent"] = Value::String(agent.to_string());
    }
    http.post("/api/workflows/attach", &body)
}

/// `POST /api/workflows/runs/:id/workers`.
///
/// # Errors
/// Returns API/connection errors.
#[allow(clippy::too_many_arguments)]
pub fn workflow_worker_add(
    http: &HttpClient,
    run_id: &str,
    title: &str,
    agent: Option<&str>,
    cwd: Option<&std::path::Path>,
    background: bool,
    argv: &[String],
) -> Result<Value, CliError> {
    let mut body = serde_json::json!({ "title": title });
    if let Some(agent) = agent {
        body["agent"] = Value::String(agent.to_string());
    }
    if let Some(cwd) = cwd {
        body["cwd"] = Value::String(cwd.to_string_lossy().into_owned());
    }
    if background {
        body["background"] = Value::Bool(true);
    }
    if !argv.is_empty() {
        body["argv"] = Value::Array(argv.iter().cloned().map(Value::String).collect());
    }
    http.post(&format!("/api/workflows/runs/{}/workers", encode_component(run_id)), &body)
}

/// `POST /api/workflows/runs/:id/sequence`.
///
/// # Errors
/// Returns API/connection errors.
pub fn workflow_seq_add(
    http: &HttpClient,
    run_id: &str,
    from: &str,
    to: &str,
    kind: &str,
    text: &str,
) -> Result<Value, CliError> {
    http.post(
        &format!("/api/workflows/runs/{}/sequence", encode_component(run_id)),
        &serde_json::json!({ "from": from, "to": to, "kind": kind, "text": text }),
    )
}

#[must_use]
pub fn workflow_attach_summary(value: &Value) -> String {
    let run = value.get("run");
    let run_id =
        run.and_then(|run| run.get("run_id")).and_then(Value::as_str).unwrap_or("<unknown>");
    let tab_id = value.get("tab_id").and_then(Value::as_str).unwrap_or("<unknown>");
    let plugin_pane = value.get("plugin_pane_id").and_then(Value::as_str).unwrap_or("<unknown>");
    format!("Attached workflow {run_id}\ntab_id: {tab_id}\nplugin_pane_id: {plugin_pane}")
}

#[must_use]
pub fn workflow_worker_summary(value: &Value) -> String {
    let worker = value.get("worker");
    let id = worker.and_then(|w| w.get("id")).and_then(Value::as_str).unwrap_or("<unknown>");
    let title = worker.and_then(|w| w.get("title")).and_then(Value::as_str).unwrap_or("");
    let pane = worker.and_then(|w| w.get("pane_id")).and_then(Value::as_str).unwrap_or("<unknown>");
    let agent = worker.and_then(|w| w.get("agent")).and_then(Value::as_str).unwrap_or("");
    format!("Created worker {id} ({agent}) \"{title}\"\npane_id: {pane}")
}

#[must_use]
pub fn workflow_seq_summary(value: &Value) -> String {
    let event = value.get("event");
    let seq = event.and_then(|e| e.get("seq")).and_then(Value::as_u64).unwrap_or(0);
    format!("Recorded sequence event #{seq}.")
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
