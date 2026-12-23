//! Workflow actor validation and worker argv resolution.

use crate::error::AppError;

use super::types::WorkflowRun;

pub(super) fn agent_argv(agent: &str) -> Option<Vec<String>> {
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
