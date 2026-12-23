//! HTTP handlers for workflow attach / run / sequence / worker / focus actions.

use std::sync::{Arc, OnceLock};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};

use crate::context::SessionCtx;
use crate::error::AppError;
use crate::platform::shell_probe::ShellProbeService;
use crate::pty::{self, LaunchCwd};
use crate::session::{self, SessionManager, SyncMsg, WireLayout};
use crate::tabs::service;
use crate::tabs::CreateTabRequest;

use super::store::WorkflowStore;
use super::types::{
    plugin_options, AttachRequest, AttachResponse, ManagerRef, RunActionRequest,
    SequenceAddRequest, SequenceAddResponse, SequenceEvent, WorkerAddRequest, WorkerAddResponse,
    WorkerRef, WorkflowRun,
};

pub const SEQUENCE_PLUGIN_ID: &str = "sequence-diagram";

fn workflow_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

fn now() -> String {
    crate::util::chrono_now()
}

/// A repeat attach in the same manager pane keeps an empty run only; once the
/// run has any recorded activity a new attach starts a fresh run.
pub(super) fn can_reuse_attached_run(run: &WorkflowRun) -> bool {
    run.sequence.is_empty() && run.workers.is_empty()
}

/// Fill in the read-only `tab_open` flags from the live tab layouts.
fn annotate_liveness(manager: &SessionManager, run: &mut WorkflowRun) {
    let open = |pane_id: &str| manager.tab_for_pane(pane_id).is_some();
    run.manager.tab_open = Some(open(&run.manager.pane_id));
    for worker in &mut run.workers {
        worker.tab_open = if worker.background { None } else { Some(open(&worker.pane_id)) };
    }
}

fn broadcast_run_updated(manager: &SessionManager, run_id: &str) {
    manager.broadcast_sync(&SyncMsg::Event {
        source_pane_id: None,
        plugin_id: None,
        target_plugin_id: None,
        event_name: "workflow.updated".into(),
        data: json!({ "run_id": run_id }),
    });
}

/// Find an existing sequence plugin leaf inside `tab_id`; returns its pane id.
fn find_sequence_pane(manager: &SessionManager, tab_id: &str) -> Option<String> {
    let tab = manager.tab_layout_entry(tab_id)?;
    let layout = tab.layout_json()?;
    let mut stack = vec![layout];
    while let Some(node) = stack.pop() {
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            stack.extend(children.iter().cloned());
            continue;
        }
        if node.get("kind").and_then(Value::as_str) != Some("plugin") {
            continue;
        }
        if node.get("pluginId").and_then(Value::as_str) != Some(SEQUENCE_PLUGIN_ID) {
            continue;
        }
        if let Some(pane_id) = node.get("paneId").and_then(Value::as_str) {
            return Some(pane_id.to_string());
        }
    }
    None
}

/// Point an existing sequence plugin leaf at a newly created run.
pub(super) fn set_sequence_pane_options(
    layout: &mut Value,
    pane_id: &str,
    run_id: &str,
    manager_pane_id: &str,
) -> bool {
    let Some(map) = layout.as_object_mut() else {
        return false;
    };
    if let Some(children) = map.get_mut("children").and_then(Value::as_array_mut) {
        return children
            .iter_mut()
            .any(|child| set_sequence_pane_options(child, pane_id, run_id, manager_pane_id));
    }
    let is_target = map.get("paneId").and_then(Value::as_str) == Some(pane_id)
        && map.get("pluginId").and_then(Value::as_str) == Some(SEQUENCE_PLUGIN_ID);
    if !is_target {
        return false;
    }
    map.insert("plugin_options".into(), plugin_options(run_id, manager_pane_id));
    true
}

fn activate_pane_in_tab(
    manager: &SessionManager,
    tab_id: &str,
    pane_id: &str,
) -> Result<(), AppError> {
    let Some(tab) = manager.tab_layout_entry(tab_id) else {
        return Err(AppError::not_found("tab_not_found", "tab not found"));
    };
    let layout = tab.layout_json().unwrap_or(Value::Null);
    let leaves = session::collect_leaf_pane_ids(&layout);
    if !leaves.contains(&pane_id.to_string()) {
        return Err(AppError::not_found("pane_not_found", "pane not found in tab"));
    }
    manager.update_layout(
        tab_id.to_string(),
        json!({ "layout": layout, "active_pane_id": pane_id }),
        Some(pane_id.to_string()),
    );
    manager.broadcast_sync(&SyncMsg::TabActivated { pane_id: pane_id.to_string() });
    Ok(())
}

/// Insert the sequence plugin pane to the right of the manager pane, or focus
/// it when this tab already has one.
fn attach_sequence_pane(
    manager: &SessionManager,
    tab_id: &str,
    manager_pane_id: &str,
    run_id: &str,
) -> Result<String, AppError> {
    if let Some(existing) = find_sequence_pane(manager, tab_id) {
        let mut layout = manager
            .tab_layout_entry(tab_id)
            .and_then(|tab| tab.layout_json())
            .ok_or_else(|| AppError::internal("tab_has_no_layout", "tab has no layout"))?;
        if set_sequence_pane_options(&mut layout, &existing, run_id, manager_pane_id) {
            manager.update_layout(
                tab_id.to_string(),
                json!({ "layout": layout.clone(), "active_pane_id": existing }),
                Some(existing.clone()),
            );
            manager.broadcast_sync(&SyncMsg::LayoutUpdated {
                pane_id: tab_id.to_string(),
                layout: WireLayout::from_value(layout),
                active_pane_id: existing.clone(),
            });
            manager.broadcast_sync(&SyncMsg::TabActivated { pane_id: existing.clone() });
        }
        activate_pane_in_tab(manager, tab_id, &existing)?;
        return Ok(existing);
    }
    let Some(tab) = manager.tab_layout_entry(tab_id) else {
        return Err(AppError::not_found("tab_not_found", "tab not found"));
    };
    let Some(layout) = tab.layout_json() else {
        return Err(AppError::internal("tab_has_no_layout", "tab has no layout"));
    };
    let leaves = session::collect_leaf_pane_ids(&layout);
    if !leaves.contains(&manager_pane_id.to_string()) {
        return Err(AppError::not_found("pane_not_found", "manager pane not found in tab"));
    }

    let new_pane_id = uuid::Uuid::new_v4().to_string();
    let new_leaf = json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": new_pane_id,
        "title": "时序图",
        "ratio": 1,
        "zoomed": false,
        "pluginId": SEQUENCE_PLUGIN_ID,
        "plugin_options": plugin_options(run_id, manager_pane_id),
    });
    let Some(new_layout) =
        session::insert_subtree_into_layout(&layout, manager_pane_id, "horizontal", new_leaf)
    else {
        return Err(AppError::internal("layout_update_failed", "failed to insert plugin pane"));
    };
    manager.insert_tab(
        tab_id.to_string(),
        json!({
            "layout": new_layout.clone(),
            "active_pane_id": new_pane_id.clone(),
        }),
    );
    manager.broadcast_sync(&SyncMsg::LayoutUpdated {
        pane_id: tab_id.to_string(),
        layout: WireLayout::from_value(new_layout),
        active_pane_id: new_pane_id.clone(),
    });
    Ok(new_pane_id)
}

/// `POST /api/workflows/attach`
#[allow(clippy::too_many_lines)]
pub async fn attach(
    State(manager): State<Arc<SessionManager>>,
    Json(req): Json<AttachRequest>,
) -> impl IntoResponse {
    if req.pane_id.trim().is_empty() {
        return AppError::bad_request("pane_id_required", "pane_id must not be empty")
            .into_response();
    }
    let Some(tab_id) = manager.tab_for_pane(&req.pane_id) else {
        return AppError::not_found("pane_not_found", "pane is not part of an open tab")
            .into_response();
    };

    let _guard = workflow_lock().lock().await;
    let store = WorkflowStore::new();
    let pane_id = req.pane_id.clone();
    // Reuse only a freshly attached, still-empty run so retries stay
    // idempotent; a new `/dinotty` task in the same pane starts a new run.
    let mut run = if let Some(existing) =
        store.find_by_manager_pane(&pane_id).filter(can_reuse_attached_run)
    {
        existing
    } else {
        let repo = req.repo.clone().or_else(|| {
            manager
                .session_for_attach(&pane_id)
                .and_then(|session| session.host_cwd())
                .map(|cwd| cwd.to_string_lossy().into_owned())
        });
        let ts = now();
        WorkflowRun {
            version: 1,
            run_id: format!("run-{}", uuid::Uuid::new_v4()),
            status: "discussing".into(),
            repo,
            created_at: ts.clone(),
            updated_at: ts,
            manager: ManagerRef {
                pane_id: pane_id.clone(),
                tab_id: tab_id.clone(),
                agent: req.agent.clone().unwrap_or_else(|| "unknown".into()),
                tab_open: None,
            },
            workers: Vec::new(),
            sequence: Vec::new(),
        }
    };

    if run.manager.tab_id != tab_id {
        run.manager.tab_id.clone_from(&tab_id);
    }
    if let Some(agent) = req.agent.as_ref().filter(|a| !a.trim().is_empty()) {
        run.manager.agent.clone_from(agent);
    }

    let plugin_pane_id = match attach_sequence_pane(&manager, &tab_id, &pane_id, &run.run_id) {
        Ok(id) => id,
        Err(error) => return error.into_response(),
    };
    run.updated_at = now();
    if let Err(error) = store.save(&run) {
        return AppError::internal("workflow_save_failed", error).into_response();
    }
    broadcast_run_updated(&manager, &run.run_id);
    Json(AttachResponse { run, tab_id, plugin_pane_id }).into_response()
}

fn summarize_run(run: &WorkflowRun) -> super::types::WorkflowRunSummary {
    let title = run
        .sequence
        .iter()
        .find(|event| event.from == "user" && !event.text.trim().is_empty())
        .map(|event| {
            let mut text: String = event.text.trim().chars().take(48).collect();
            if event.text.trim().chars().count() > 48 {
                text.push('…');
            }
            text
        })
        .or_else(|| {
            run.repo.as_deref().and_then(|repo| {
                std::path::Path::new(repo)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
        })
        .unwrap_or_else(|| run.run_id.clone());
    super::types::WorkflowRunSummary {
        run_id: run.run_id.clone(),
        title,
        status: run.status.clone(),
        repo: run.repo.clone(),
        created_at: run.created_at.clone(),
        updated_at: run.updated_at.clone(),
        manager_agent: run.manager.agent.clone(),
        worker_count: run.workers.len(),
        sequence_count: run.sequence.len(),
    }
}

/// `GET /api/workflows/runs` — history list, newest first.
#[allow(clippy::unused_async)]
pub async fn list_runs() -> impl IntoResponse {
    let store = WorkflowStore::new();
    let mut runs = store.list();
    runs.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let runs = runs.iter().map(summarize_run).collect();
    Json(super::types::WorkflowRunsResponse { runs })
}

/// `GET /api/workflows/runs/:id` (annotates live tab-open state for the plugin).
#[allow(clippy::unused_async)]
pub async fn get_run(
    State(manager): State<Arc<SessionManager>>,
    Path(run_id): Path<String>,
) -> impl IntoResponse {
    let store = WorkflowStore::new();
    match store.load(&run_id) {
        Ok(Some(mut run)) => {
            annotate_liveness(&manager, &mut run);
            Json(run).into_response()
        }
        Ok(None) => AppError::not_found("run_not_found", "workflow run not found").into_response(),
        Err(error) => AppError::internal("workflow_load_failed", error).into_response(),
    }
}

/// Whether any open sequence-diagram pane currently displays `run_id`.
pub(super) fn layout_references_run(layout: &Value, run_id: &str) -> bool {
    if layout.get("pluginId").and_then(Value::as_str) == Some(SEQUENCE_PLUGIN_ID) {
        let bound = layout
            .get("plugin_options")
            .and_then(|options| options.get("run_id"))
            .and_then(Value::as_str);
        if bound == Some(run_id) {
            return true;
        }
    }
    layout
        .get("children")
        .and_then(Value::as_array)
        .is_some_and(|children| children.iter().any(|child| layout_references_run(child, run_id)))
}

fn run_is_open_in_sequence_pane(manager: &SessionManager, run_id: &str) -> bool {
    let (tabs, _) = manager.tab_list();
    tabs.iter()
        .filter_map(|tab| tab.layout.as_ref())
        .any(|layout| layout_references_run(&layout.to_value(), run_id))
}

/// `DELETE /api/workflows/runs/:id` — remove a historical run.
pub async fn delete_run(
    State(manager): State<Arc<SessionManager>>,
    Path(run_id): Path<String>,
) -> impl IntoResponse {
    let _guard = workflow_lock().lock().await;
    let store = WorkflowStore::new();
    match store.load(&run_id) {
        Ok(Some(_)) => {}
        Ok(None) => {
            return AppError::not_found("run_not_found", "workflow run not found").into_response();
        }
        Err(error) => {
            return AppError::internal("workflow_load_failed", error).into_response();
        }
    }
    if run_is_open_in_sequence_pane(&manager, &run_id) {
        return AppError::conflict(
            "run_in_use",
            "workflow run is still open in a sequence diagram pane",
        )
        .into_response();
    }
    match store.delete(&run_id) {
        Ok(true) => {
            manager.broadcast_sync(&SyncMsg::Event {
                source_pane_id: None,
                plugin_id: None,
                target_plugin_id: None,
                event_name: "workflow.updated".into(),
                data: json!({ "run_id": run_id, "deleted": true }),
            });
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => AppError::not_found("run_not_found", "workflow run not found").into_response(),
        Err(error) => AppError::internal("workflow_delete_failed", error).into_response(),
    }
}

/// `POST /api/workflows/runs/:id/sequence`
pub async fn sequence_add(
    State(manager): State<Arc<SessionManager>>,
    Path(run_id): Path<String>,
    Json(req): Json<SequenceAddRequest>,
) -> impl IntoResponse {
    if req.from.trim().is_empty()
        || req.to.trim().is_empty()
        || req.kind.trim().is_empty()
        || req.text.trim().is_empty()
    {
        return AppError::bad_request(
            "sequence_fields_required",
            "from, to, kind and text must not be empty",
        )
        .into_response();
    }
    let _guard = workflow_lock().lock().await;
    let store = WorkflowStore::new();
    let mut run = match store.load(&run_id) {
        Ok(Some(run)) => run,
        Ok(None) => {
            return AppError::not_found("run_not_found", "workflow run not found").into_response();
        }
        Err(error) => {
            return AppError::internal("workflow_load_failed", error).into_response();
        }
    };
    let from = req.from.trim();
    let to = req.to.trim();
    let unknown = unknown_actors(&run, from, to);
    if !unknown.is_empty() {
        let valid = valid_actor_ids(&run);
        return AppError::bad_request(
            "unknown_actor",
            format!(
                "unknown actor {}; valid actors: {} (use `user`, `manager`, or a worker id returned by `workflow worker add`)",
                unknown
                    .iter()
                    .map(|actor| format!("'{actor}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
                valid.join(", ")
            ),
        )
        .with_details(json!({ "unknown_actors": unknown, "valid_actors": valid }))
        .into_response();
    }
    let seq = run.sequence.iter().map(|event| event.seq).max().unwrap_or(0) + 1;
    let ts = now();
    let event = SequenceEvent {
        seq,
        from: from.to_string(),
        to: to.to_string(),
        kind: req.kind.trim().to_string(),
        text: req.text.trim().to_string(),
        at: req.at.unwrap_or_else(|| ts.clone()),
    };
    run.sequence.push(event.clone());
    run.updated_at = ts;
    if let Err(error) = store.save(&run) {
        return AppError::internal("workflow_save_failed", error).into_response();
    }
    broadcast_run_updated(&manager, &run_id);
    Json(SequenceAddResponse { event }).into_response()
}

fn map_create_tab_error(error: service::CreateTabError) -> AppError {
    match error {
        service::CreateTabError::Validation(message) => {
            AppError::bad_request("invalid_tab_request", message)
        }
        service::CreateTabError::ShellResolve(error) => {
            AppError::conflict(error.code, error.detail)
        }
        service::CreateTabError::PtyCreate(message) => {
            AppError::internal("pty_create_failed", message)
        }
        service::CreateTabError::SessionDiedEarly { argv_command } => {
            let message = if argv_command {
                "agent command exited before tab creation completed"
            } else {
                "session closed before tab creation completed"
            };
            AppError::internal("session_died_early", message)
        }
    }
}

fn agent_argv(agent: &str) -> Option<Vec<String>> {
    match agent {
        "claude" => Some(vec!["claude".into()]),
        "codex" => Some(vec!["codex".into()]),
        "opencode" => Some(vec!["opencode".into()]),
        _ => None,
    }
}

/// Derive a display agent name from an explicit argv program when the manager
/// agent is unknown (for example a worker launched with an absolute path).
pub(super) fn agent_from_argv(argv: &[String]) -> String {
    let file_name = argv[0].rsplit(['/', '\\']).next().unwrap_or("");
    let stem = std::path::Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(file_name)
        .trim();
    if stem.is_empty() {
        "custom".into()
    } else {
        stem.to_string()
    }
}

pub(super) fn is_known_actor(run: &WorkflowRun, actor: &str) -> bool {
    actor == "user" || actor == "manager" || run.workers.iter().any(|w| w.id == actor)
}

pub(super) fn unknown_actors(run: &WorkflowRun, from: &str, to: &str) -> Vec<String> {
    let mut unknown = Vec::new();
    for actor in [from, to] {
        if !is_known_actor(run, actor) && !unknown.iter().any(|seen| seen == actor) {
            unknown.push(actor.to_string());
        }
    }
    unknown
}

pub(super) fn valid_actor_ids(run: &WorkflowRun) -> Vec<String> {
    let mut actors = vec!["user".to_string(), "manager".to_string()];
    actors.extend(run.workers.iter().map(|worker| worker.id.clone()));
    actors
}

/// Resolve the worker agent name and launch argv from an optional explicit
/// argv and the requested/manager agent.
pub(super) fn resolve_worker_argv(
    explicit: Option<Vec<String>>,
    requested_agent: Option<&str>,
    manager_agent: &str,
) -> Result<(String, Vec<String>), AppError> {
    let requested = requested_agent.unwrap_or("default").trim();
    let mut agent = if requested.is_empty() || requested == "default" {
        manager_agent.to_string()
    } else {
        requested.to_string()
    };
    if let Some(argv) = explicit.filter(|argv| !argv.is_empty()) {
        if argv[0].trim().is_empty() {
            return Err(AppError::bad_request("argv_required", "argv[0] must not be empty"));
        }
        if agent.is_empty() || agent == "unknown" {
            agent = agent_from_argv(&argv);
        }
        return Ok((agent, argv));
    }
    if agent.is_empty() || agent == "unknown" {
        return Err(AppError::bad_request(
            "agent_required",
            "manager agent is unknown; pass --agent <claude|codex|opencode>, attach with --agent, or pass an explicit argv (-- /path/to/agent ...)",
        ));
    }
    let argv = agent_argv(&agent).ok_or_else(|| {
        AppError::bad_request(
            "unknown_agent",
            format!(
                "unsupported agent '{agent}' (expected claude, codex or opencode; pass an explicit argv with `-- <program> [args...]` for a custom agent)"
            ),
        )
    })?;
    Ok((agent, argv))
}

/// `POST /api/workflows/runs/:id/workers`
#[allow(clippy::too_many_lines)]
pub async fn worker_add(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    State(shell_probe): State<Arc<ShellProbeService>>,
    Path(run_id): Path<String>,
    Json(req): Json<WorkerAddRequest>,
) -> impl IntoResponse {
    let title = req.title.trim().to_string();
    if title.is_empty() {
        return AppError::bad_request("title_required", "title must not be empty").into_response();
    }
    let _guard = workflow_lock().lock().await;
    let store = WorkflowStore::new();
    let mut run = match store.load(&run_id) {
        Ok(Some(run)) => run,
        Ok(None) => {
            return AppError::not_found("run_not_found", "workflow run not found").into_response();
        }
        Err(error) => {
            return AppError::internal("workflow_load_failed", error).into_response();
        }
    };

    let (agent, argv) =
        match resolve_worker_argv(req.argv, req.agent.as_deref(), &run.manager.agent) {
            Ok(resolved) => resolved,
            Err(error) => return error.into_response(),
        };

    let background = req.background.unwrap_or(false);
    let cwd = req.cwd.clone().or_else(|| run.repo.clone());
    let (pane_id, tab_id) = if background {
        let pane_id = uuid::Uuid::new_v4().to_string();
        let launch_cwd = match cwd {
            Some(path) => Some(LaunchCwd::Host(std::path::PathBuf::from(path))),
            None => settings.read().await.resolved_default_workspace_root().map(LaunchCwd::Host),
        };
        if let Err(error) =
            pty::create_session(&manager, &pane_id, None, None, launch_cwd, Some(argv), None)
        {
            return AppError::internal("pty_create_failed", error).into_response();
        }
        (pane_id, String::new())
    } else {
        let create_req = CreateTabRequest {
            cwd,
            source_pane_id: None,
            argv: Some(argv),
            title: Some(title.clone()),
        };
        let outcome = match service::create_tab(&manager, &settings, &shell_probe, create_req).await
        {
            Ok(outcome) => outcome,
            Err(error) => return map_create_tab_error(error).into_response(),
        };
        (outcome.pane_id, outcome.tab_id)
    };

    let worker_id = format!("w{}", run.workers.len() + 1);
    let worker = WorkerRef {
        id: worker_id.clone(),
        title,
        pane_id,
        tab_id,
        agent,
        state: "working".into(),
        brief: req
            .brief
            .or_else(|| Some(format!(".claude/artifacts/dinotty-runs/{run_id}/{worker_id}.md"))),
        background,
        tab_open: None,
    };
    run.workers.push(worker.clone());
    if run.status == "discussing" {
        run.status = "running".into();
    }
    run.updated_at = now();
    if let Err(error) = store.save(&run) {
        return AppError::internal("workflow_save_failed", error).into_response();
    }
    broadcast_run_updated(&manager, &run_id);
    let mut response_run = run;
    annotate_liveness(&manager, &mut response_run);
    Json(WorkerAddResponse { worker, run: response_run }).into_response()
}

/// `POST /api/workflows/runs/:id/actions`
#[allow(clippy::too_many_lines)]
pub async fn run_action(
    State(SessionCtx { manager, settings }): State<SessionCtx>,
    State(shell_probe): State<Arc<ShellProbeService>>,
    Path(run_id): Path<String>,
    Json(req): Json<RunActionRequest>,
) -> impl IntoResponse {
    let Some(pane_id) = req.pane_id.clone().filter(|id| !id.trim().is_empty()) else {
        return AppError::bad_request("pane_id_required", "pane_id is required").into_response();
    };
    match req.action_type.as_str() {
        "focus-pane" => {
            let store = WorkflowStore::new();
            match store.load(&run_id) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return AppError::not_found("run_not_found", "workflow run not found")
                        .into_response();
                }
                Err(error) => {
                    return AppError::internal("workflow_load_failed", error).into_response();
                }
            }
            let Some(tab_id) = manager.tab_for_pane(&pane_id) else {
                return AppError::conflict(
                    "tab_closed",
                    "agent tab is closed; reopen it from the sequence node",
                )
                .into_response();
            };
            match activate_pane_in_tab(&manager, &tab_id, &pane_id) {
                Ok(()) => Json(crate::api::types::OkResponse { ok: true }).into_response(),
                Err(error) => error.into_response(),
            }
        }
        "reopen-pane" => {
            let _guard = workflow_lock().lock().await;
            let store = WorkflowStore::new();
            let mut run = match store.load(&run_id) {
                Ok(Some(run)) => run,
                Ok(None) => {
                    return AppError::not_found("run_not_found", "workflow run not found")
                        .into_response();
                }
                Err(error) => {
                    return AppError::internal("workflow_load_failed", error).into_response();
                }
            };

            // Still open (moved tab / already restored): just activate it.
            if let Some(tab_id) = manager.tab_for_pane(&pane_id) {
                if let Err(error) = activate_pane_in_tab(&manager, &tab_id, &pane_id) {
                    return error.into_response();
                }
                annotate_liveness(&manager, &mut run);
                return Json(json!({
                    "ok": true,
                    "run": run,
                    "pane_id": pane_id,
                    "tab_id": tab_id,
                }))
                .into_response();
            }

            let (actor_id, title, agent, is_manager) = if run.manager.pane_id == pane_id {
                ("manager".to_string(), "Manager".to_string(), run.manager.agent.clone(), true)
            } else if let Some(worker) = run.workers.iter().find(|w| w.pane_id == pane_id) {
                if worker.background {
                    return AppError::bad_request(
                        "background_worker",
                        "background worker has no tab to reopen",
                    )
                    .into_response();
                }
                (worker.id.clone(), worker.title.clone(), worker.agent.clone(), false)
            } else {
                return AppError::not_found("actor_not_found", "no workflow actor matches pane_id")
                    .into_response();
            };

            if agent.is_empty() || agent == "unknown" {
                return AppError::bad_request(
                    "agent_unknown",
                    "agent identity is unknown; cannot reopen the tab automatically",
                )
                .into_response();
            }
            let Some(argv) = agent_argv(&agent) else {
                return AppError::bad_request(
                    "unknown_agent",
                    format!("unsupported agent '{agent}' (expected claude, codex or opencode)"),
                )
                .into_response();
            };
            let create_req = CreateTabRequest {
                cwd: run.repo.clone(),
                source_pane_id: None,
                argv: Some(argv),
                title: Some(title),
            };
            let outcome =
                match service::create_tab(&manager, &settings, &shell_probe, create_req).await {
                    Ok(outcome) => outcome,
                    Err(error) => return map_create_tab_error(error).into_response(),
                };
            let _ = activate_pane_in_tab(&manager, &outcome.tab_id, &outcome.pane_id);

            if is_manager {
                run.manager.pane_id.clone_from(&outcome.pane_id);
                run.manager.tab_id.clone_from(&outcome.tab_id);
            } else if let Some(worker) = run.workers.iter_mut().find(|w| w.id == actor_id) {
                worker.pane_id.clone_from(&outcome.pane_id);
                worker.tab_id.clone_from(&outcome.tab_id);
                worker.state = "working".into();
            }
            let ts = now();
            run.sequence.push(SequenceEvent {
                seq: run.sequence.iter().map(|e| e.seq).max().unwrap_or(0) + 1,
                from: "user".into(),
                to: actor_id.clone(),
                kind: "ok".into(),
                text: format!("重新打开 {actor_id} 的 tab"),
                at: ts.clone(),
            });
            run.updated_at = ts;
            if let Err(error) = store.save(&run) {
                return AppError::internal("workflow_save_failed", error).into_response();
            }
            broadcast_run_updated(&manager, &run_id);
            annotate_liveness(&manager, &mut run);
            Json(json!({
                "ok": true,
                "run": run,
                "pane_id": outcome.pane_id,
                "tab_id": outcome.tab_id,
            }))
            .into_response()
        }
        other => AppError::bad_request(
            "unknown_action",
            format!("unsupported workflow action '{other}'"),
        )
        .into_response(),
    }
}
