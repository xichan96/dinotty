use std::sync::Arc;

use crate::mission_control::{McOp, MissionControlSnapshot, MissionControlState, NavDir};
use crate::session::{SessionManager, SyncMsg, TabInfo};
use crate::workspace_mgmt::{tab_workspace_id, Workspace, WorkspacesState};

use super::tab_leaf_for;

/// Tab title for a given tab_id. Returns None if the tab does not exist or
/// has no title.
fn tab_title_for(manager: &SessionManager, tab_id: &str) -> Option<String> {
    manager.tab_title(tab_id)
}

/// Pure tab navigation within a workspace. Filters `tabs` to those belonging
/// to `selected_workspace_id` (mirroring frontend `filteredCards`) and steps
/// `selected_tab_id` left/right within that filtered list. Returns `None`
/// when the highlight should land on the "add" card - this happens when:
///   - the workspace has no tabs, or
///   - the user arrows past the last tab (Right) or before the first tab
///     (Left), wrapping through the "add" card.
///
/// Wrap-around: from the "add" card, Right wraps to the first tab and Left
/// wraps to the last tab. This lets the keyboard cycle through every card
/// the user sees, including "add".
///
/// Extracted from `handle_mission_control_op` so the bug-fix path can be
/// unit-tested without spinning up a `SessionManager`.
pub(super) fn navigate_tab_in_workspace(
    tabs: &[TabInfo],
    workspaces: &[Workspace],
    selected_workspace_id: Option<&str>,
    selected_tab_id: Option<&str>,
    dir: NavDir,
) -> Option<String> {
    let filtered_ids: Vec<&str> = tabs
        .iter()
        .filter(|t| {
            tab_workspace_id(
                workspaces,
                t.workspace_id.as_deref(),
                t.cwd.as_deref(),
                t.connection_id.as_deref(),
            )
            .as_deref()
                == selected_workspace_id
        })
        .map(|t| t.tab_id.as_str())
        .collect();
    if filtered_ids.is_empty() {
        return None;
    }
    let cur_idx = selected_tab_id.and_then(|id| filtered_ids.iter().position(|t| *t == id));
    match cur_idx {
        None => {
            // Currently on the "add" card (or stale). Wrap to the opposite
            // end of the filtered list.
            if dir == NavDir::Left {
                filtered_ids.last().map(std::string::ToString::to_string)
            } else {
                Some(filtered_ids[0].to_string())
            }
        }
        Some(i) => {
            if dir == NavDir::Left {
                if i == 0 {
                    None // First tab -> "add" card
                } else {
                    Some(filtered_ids[i - 1].to_string())
                }
            } else {
                if i + 1 >= filtered_ids.len() {
                    None // Last tab -> "add" card
                } else {
                    Some(filtered_ids[i + 1].to_string())
                }
            }
        }
    }
}

/// Seed the Mission Control highlight when the overview transitions to open.
///
/// On open, the selection is taken from the current active tab so the
/// highlight lands where the user expects. On close, `selected_*` is left
/// intact. Shared by [`McOp::Toggle`] and [`McOp::Set`] so the two cannot
/// drift - a server switch re-sends the open state with `Set`, and it has to
/// land the highlight in exactly the same place a `Toggle` would.
async fn seed_mission_control_selection(
    snap: &mut MissionControlSnapshot,
    open: bool,
    manager: &Arc<SessionManager>,
    workspaces: &WorkspacesState,
) {
    if !open {
        return;
    }
    let active =
        manager.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    let Some(active_id) = active else {
        return;
    };
    // Resolve from active leaf -> tab id by scanning the tabs.
    let found_tab = manager.tab_with_focus_pane(&active_id);
    // Seed both the tab and its workspace so the seeded tab is
    // visible in the overview's filtered grid (frontend
    // `filteredCards` shows only the selected workspace). Same
    // attribution as `matchWorkspace` on the frontend.
    snap.selected_tab_id.clone_from(&found_tab);
    if let Some(tab_id) = &found_tab {
        let (tabs, _) = manager.tab_list();
        let ws_snapshot = workspaces.read().await.clone();
        snap.selected_workspace_id = tabs.iter().find(|t| &t.tab_id == tab_id).and_then(|t| {
            tab_workspace_id(
                &ws_snapshot,
                t.workspace_id.as_deref(),
                t.cwd.as_deref(),
                t.connection_id.as_deref(),
            )
        });
    }
}

/// Apply a Mission Control operation. The lock is held only while mutating
/// `mc`; broadcasts happen after release so a slow WS write cannot block
/// other clients' mutations.
#[allow(clippy::too_many_lines)]
pub(super) async fn handle_mission_control_op(
    op: McOp,
    manager: &Arc<SessionManager>,
    workspaces: &WorkspacesState,
    mc: &MissionControlState,
) {
    match op {
        McOp::Toggle => {
            let mut snap = mc.write().await;
            snap.open = !snap.open;
            let open = snap.open;
            seed_mission_control_selection(&mut snap, open, manager, workspaces).await;
            let open = snap.open;
            let selected_workspace_id = snap.selected_workspace_id.clone();
            let selected_tab_id = snap.selected_tab_id.clone();
            drop(snap);
            manager.broadcast_sync(&SyncMsg::MissionControlToggled {
                open,
                selected_workspace_id,
                selected_tab_id,
            });
        }
        McOp::Set { open: target } => {
            let mut snap = mc.write().await;
            snap.open = target;
            let open = snap.open;
            seed_mission_control_selection(&mut snap, open, manager, workspaces).await;
            let open = snap.open;
            let selected_workspace_id = snap.selected_workspace_id.clone();
            let selected_tab_id = snap.selected_tab_id.clone();
            drop(snap);
            manager.broadcast_sync(&SyncMsg::MissionControlToggled {
                open,
                selected_workspace_id,
                selected_tab_id,
            });
        }
        McOp::Navigate { dir } => {
            // Snapshot the data we need, then release locks before broadcasting.
            let (selected_workspace_id, selected_tab_id, tab_title) = {
                let mut snap = mc.write().await;
                if !snap.open {
                    // Navigate while MC is closed is a no-op (hardware keyboard
                    // should be sending Input instead). Ignore silently.
                    return;
                }
                let (tabs, _) = manager.tab_list();
                match dir {
                    NavDir::Up | NavDir::Down => {
                        // Cycle through [None (=default workspace), ...workspace ids].
                        // Up/Down navigates the workspace list because workspaces are
                        // stacked vertically in the MC dual-panel layout.
                        let ws_ids: Vec<String> =
                            workspaces.read().await.iter().map(|w| w.id.clone()).collect();
                        let all_ids: Vec<Option<String>> =
                            std::iter::once(None).chain(ws_ids.into_iter().map(Some)).collect();
                        let cur = snap.selected_workspace_id.clone();
                        let cur_idx = all_ids
                            .iter()
                            .position(|id| id.as_deref() == cur.as_deref())
                            .unwrap_or(0);
                        let new_idx = if dir == NavDir::Up {
                            cur_idx.saturating_sub(1)
                        } else {
                            (cur_idx + 1).min(all_ids.len() - 1)
                        };
                        snap.selected_workspace_id.clone_from(&all_ids[new_idx]);
                        // Reset tab selection when crossing workspace boundary
                        // - the previous tab_id belongs to the old workspace.
                        snap.selected_tab_id = None;
                    }
                    NavDir::Left | NavDir::Right => {
                        // Left/Right navigates tabs within the current workspace -
                        // the tab grid is laid out horizontally. Filter to the
                        // selected workspace so the keyboard highlight stays on
                        // cards the user actually sees (frontend `filteredCards`
                        // filters the same way). Without this filter, tabs from
                        // other workspaces interleaved in `tab_order` would
                        // cause ArrowRight to land on an off-screen tab and the
                        // frontend's `focusedIndex` would fall through to the
                        // "add" card.
                        let selected_ws = snap.selected_workspace_id.clone();
                        let ws_snapshot = workspaces.read().await.clone();
                        snap.selected_tab_id = navigate_tab_in_workspace(
                            &tabs,
                            &ws_snapshot,
                            selected_ws.as_deref(),
                            snap.selected_tab_id.as_deref(),
                            dir,
                        );
                    }
                }
                let selected_workspace_id = snap.selected_workspace_id.clone();
                let selected_tab_id = snap.selected_tab_id.clone();
                let tab_title =
                    selected_tab_id.as_deref().and_then(|id| tab_title_for(manager, id));
                (selected_workspace_id, selected_tab_id, tab_title)
            };
            manager.broadcast_sync(&SyncMsg::SelectionChanged {
                selected_workspace_id,
                selected_tab_id,
                tab_title,
            });
        }
        McOp::Jump { workspace_id } => {
            let (selected_workspace_id, selected_tab_id, tab_title) = {
                let mut snap = mc.write().await;
                if !snap.open {
                    return;
                }
                snap.selected_workspace_id = workspace_id;
                snap.selected_tab_id = None;
                let selected_workspace_id = snap.selected_workspace_id.clone();
                let selected_tab_id = snap.selected_tab_id.clone();
                let tab_title = None;
                (selected_workspace_id, selected_tab_id, tab_title)
            };
            manager.broadcast_sync(&SyncMsg::SelectionChanged {
                selected_workspace_id,
                selected_tab_id,
                tab_title,
            });
        }
        McOp::Confirm => {
            // Resolve selected -> active, then close MC.
            let target_leaf = {
                let snap = mc.read().await;
                if !snap.open {
                    return;
                }
                snap.selected_tab_id.as_deref().and_then(|id| tab_leaf_for(manager, id))
            };
            if let Some(leaf) = target_leaf {
                manager.set_active_pane_id(Some(leaf.clone()));
                manager.broadcast_sync(&SyncMsg::TabActivated { pane_id: leaf });
            }
            // Close MC.
            {
                let mut snap = mc.write().await;
                snap.open = false;
                let selected_workspace_id = snap.selected_workspace_id.clone();
                let selected_tab_id = snap.selected_tab_id.clone();
                drop(snap);
                manager.broadcast_sync(&SyncMsg::MissionControlToggled {
                    open: false,
                    selected_workspace_id,
                    selected_tab_id,
                });
            }
        }
        McOp::Cancel => {
            let mut snap = mc.write().await;
            if !snap.open {
                return;
            }
            snap.open = false;
            let selected_workspace_id = snap.selected_workspace_id.clone();
            let selected_tab_id = snap.selected_tab_id.clone();
            drop(snap);
            manager.broadcast_sync(&SyncMsg::MissionControlToggled {
                open: false,
                selected_workspace_id,
                selected_tab_id,
            });
        }
    }
}
