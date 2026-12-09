//! Session restore on startup.
//!
//! Reads a [`SessionSnapshot`] and recreates each tab's PTY sessions and
//! layout in the given [`SessionManager`]. Phase 1: only local (non-SSH) tabs
//! are restored; SSH tabs are skipped (the user reconnects manually).
//!
//! Two-phase per tab (mirrors `templates/apply.rs`): spawn every terminal leaf
//! first, and only commit the layout if all spawns succeed. A failed spawn
//! rolls back any sessions already created for that tab, so `tab_list()` never
//! sees a terminal leaf without a live session (which would be pruned on the
//! next sync).

use std::path::PathBuf;
use std::sync::Arc;

use tracing::{info, warn};

use crate::pty::{self, LaunchCwd};
use crate::session::{SessionManager, SessionSnapshot, TabSnapshot};

const MAX_RESTORE_TABS: usize = 20;

/// Restore tabs/panes from a snapshot into the given manager.
///
/// Phase 1: only restores local (non-SSH) tabs. SSH tabs are skipped.
/// Errors per-tab are logged and do not abort the whole restore.
pub async fn restore_session(manager: &Arc<SessionManager>, snapshot: &SessionSnapshot) {
    let restore_tabs: Vec<&TabSnapshot> =
        snapshot.tabs.iter().filter(|t| t.connection_id.is_none()).take(MAX_RESTORE_TABS).collect();

    let mut restored = 0;
    for tab in &restore_tabs {
        match restore_single_tab(manager, tab) {
            Ok(()) => restored += 1,
            Err(e) => warn!("restore tab {} failed: {}", tab.tab_id, e),
        }
    }

    // Restore global active_pane_id (only if the pane still exists).
    if let Some(active) = &snapshot.active_pane_id {
        if manager.session_exists(active) {
            manager.set_active_pane_id(Some(active.clone()));
        }
    }

    if restored > 0 {
        info!("Restored {} tabs from snapshot", restored);
    }
}

fn restore_single_tab(manager: &Arc<SessionManager>, tab: &TabSnapshot) -> Result<(), String> {
    // What gets stored below is the typed tree, so read the leaves off it
    // instead of walking the JSON a second time. A layout the parser cannot
    // read is restored verbatim; for those the JSON walk is the only option.
    let leaves: Vec<(String, Option<String>)> = match tab.layout.parsed() {
        Some(layout) => layout
            .terminal_leaves()
            .into_iter()
            .map(|leaf| (leaf.pane_id.clone(), leaf.cwd.clone()))
            .collect(),
        None => collect_terminal_leaves_with_cwd(&tab.layout.to_value()),
    };
    let layout_value = tab.layout.to_value();

    if leaves.is_empty() {
        // No terminal leaves (e.g. plugin-only tab) - just commit the layout.
        manager.insert_tab(
            tab.tab_id.clone(),
            serde_json::json!({
                "layout": layout_value,
                "active_pane_id": tab.active_pane_id,
            }),
        );
        manager.set_tab_workspace(&tab.tab_id, tab.workspace_id.clone());
        return Ok(());
    }

    // Phase 1: spawn all PTYs. Rollback on any failure.
    let mut spawned: Vec<String> = Vec::new();
    for (pane_id, cwd) in &leaves {
        match spawn_pane(manager, pane_id, cwd.as_deref()) {
            Ok(()) => spawned.push(pane_id.clone()),
            Err(e) => {
                for p in &spawned {
                    manager.kill_and_remove(p);
                }
                return Err(format!("spawn {pane_id} failed: {e}"));
            }
        }
    }

    // Phase 2: commit layout.
    manager.insert_tab(
        tab.tab_id.clone(),
        serde_json::json!({
            "layout": layout_value,
            "active_pane_id": tab.active_pane_id,
        }),
    );
    manager.set_tab_workspace(&tab.tab_id, tab.workspace_id.clone());
    Ok(())
}

fn spawn_pane(
    manager: &Arc<SessionManager>,
    pane_id: &str,
    cwd: Option<&str>,
) -> Result<(), String> {
    let cwd = cwd.filter(|p| !p.is_empty()).map(|p| LaunchCwd::Host(PathBuf::from(p)));

    pty::create_session(
        manager, pane_id, None, // tab_id
        None, // tauri_on_exit
        cwd, None, // argv
        None, // shell_spec - use default shell (reads settings.shell)
    )
    .map(|_| ())
}

/// Walk a layout tree and collect `(pane_id, cwd)` for every terminal leaf.
/// Non-terminal leaves (plugin/files/web) are skipped - they have no PTY.
fn collect_terminal_leaves_with_cwd(layout: &serde_json::Value) -> Vec<(String, Option<String>)> {
    let mut leaves = Vec::new();
    collect_leaves_rec(layout, &mut leaves);
    leaves
}

fn collect_leaves_rec(v: &serde_json::Value, leaves: &mut Vec<(String, Option<String>)>) {
    let Some(obj) = v.as_object() else {
        return;
    };
    let node_type = obj.get("type").and_then(|t| t.as_str()).unwrap_or("");
    if node_type == "leaf" {
        let kind = obj.get("kind").and_then(|k| k.as_str()).unwrap_or("terminal");
        if kind == "terminal" {
            if let Some(pane_id) = obj.get("paneId").and_then(|p| p.as_str()) {
                let cwd = obj.get("cwd").and_then(|c| c.as_str()).map(str::to_string);
                leaves.push((pane_id.to_string(), cwd));
            }
        }
        return;
    }
    if node_type == "split" {
        if let Some(children) = obj.get("children").and_then(|c| c.as_array()) {
            for child in children {
                collect_leaves_rec(child, leaves);
            }
        }
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
