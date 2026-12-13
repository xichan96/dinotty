//! Tab, workspace and layout operations of [`SessionManager`].
//!
//! These methods mutate [`LayoutRegistry`](crate::session::layout_registry::LayoutRegistry)
//! and the global active pane under the lifecycle lock, and schedule the
//! snapshot debounce after a change.

use std::collections::HashSet;

use super::SessionManager;
use crate::session::layout::{collect_leaf_pane_ids, first_leaf_id};
use crate::session::pane_layout::{Removal, WireLayout};
use crate::session::tab_entry::TabLayoutEntry;
use crate::session::types::{SyncMsg, TabInfo};
use crate::session::Session;

pub(super) struct LayoutUpdate {
    pub(super) tab_id: String,
    pub(super) layout: serde_json::Value,
    pub(super) active_pane_id: String,
}

#[derive(Default)]
pub(super) struct LayoutChanges {
    pub(super) closed_tabs: Vec<String>,
    pub(super) updates: Vec<LayoutUpdate>,
}

impl SessionManager {
    fn insert_tab_locked(&self, tab_id: String, value: serde_json::Value) {
        self.store_tab_locked(tab_id, TabLayoutEntry::from_value(value));
    }

    fn store_tab_locked(&self, tab_id: String, entry: TabLayoutEntry) {
        self.tabs.store(tab_id, entry);
        self.schedule_snapshot();
    }

    /// Insert a tab layout and record its order position.
    pub fn insert_tab(&self, tab_id: String, value: serde_json::Value) {
        let _lifecycle = self.lifecycle.lock();
        self.insert_tab_locked(tab_id, value);
    }

    /// Register the implicit singleton tab used by layoutless session creation paths.
    /// Returns `true` only when a missing terminal-leaf reference was inserted.
    pub fn register_singleton_tab(
        &self,
        pane_id: &str,
        session: &std::sync::Arc<Session>,
        shell_type: &str,
    ) -> bool {
        if !self.is_current_session(pane_id, session)
            || self.is_pane_referenced_by_terminal_leaf(pane_id)
        {
            return false;
        }

        let layout = serde_json::json!({
            "type": "leaf",
            "paneId": pane_id,
            "title": "Terminal",
            "shell_type": shell_type,
            "ratio": 1,
            "zoomed": false,
        });

        // Implicit tabs conventionally reuse the pane ID as their tab ID.
        self.insert_tab(
            pane_id.to_string(),
            serde_json::json!({
                "layout": layout.clone(),
                "active_pane_id": pane_id,
            }),
        );

        if !self.is_current_session(pane_id, session) {
            self.remove_tab(pane_id);
            return false;
        }

        self.broadcast_sync(&SyncMsg::TabCreated {
            tab_id: pane_id.to_string(),
            pane_id: pane_id.to_string(),
            layout: Some(WireLayout::from_value(layout)),
            cwd: None,
            connection_id: None,
            workspace_id: None,
        });
        if self.is_current_session(pane_id, session) {
            true
        } else {
            // Match normal CreateTab's correction if close wins after publication.
            self.broadcast_sync(&SyncMsg::TabClosed { pane_id: pane_id.to_string() });
            false
        }
    }

    fn remove_tab_locked(&self, tab_id: &str) -> bool {
        let removed = self.tabs.remove(tab_id);
        if removed {
            self.schedule_snapshot();
        }
        removed
    }

    /// Remove a tab layout and its order entry.
    pub fn remove_tab(&self, tab_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.remove_tab_locked(tab_id)
    }

    /// The explicit workspace assignment for a tab, if any. Callers that fall
    /// back to SSH params or cwd must treat `None` as "derive it".
    #[must_use]
    pub fn explicit_tab_workspace(&self, tab_id: &str) -> Option<String> {
        self.tabs.workspaces.get(tab_id).and_then(|entry| entry.value().clone())
    }

    /// Set (`Some`) or clear (`None`) a tab's explicit workspace assignment.
    ///
    /// Returns `false` when the tab does not exist. Clearing removes the map
    /// entry so the tab falls back to derived attribution again.
    pub fn set_tab_workspace(&self, tab_id: &str, workspace_id: Option<String>) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let applied = self.tabs.set_workspace(tab_id, workspace_id);
        if applied {
            self.schedule_snapshot();
        }
        applied
    }

    /// Drop every explicit workspace assignment pointing at `workspace_id`,
    /// so tabs previously assigned to a deleted workspace fall back to derived
    /// attribution. Returns the cleared tab ids in sorted order so the caller
    /// can broadcast them after the lifecycle lock is released.
    pub fn clear_tab_workspace_assignments(&self, workspace_id: &str) -> Vec<String> {
        let cleared = {
            let _lifecycle = self.lifecycle.lock();
            self.tabs.clear_workspace_assignments(workspace_id)
        };
        if !cleared.is_empty() {
            self.schedule_snapshot();
        }
        cleared
    }

    fn update_layout_locked(
        &self,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: Option<String>,
    ) {
        self.insert_tab_locked(tab_id, value);
        if let Some(active_pane_id) = active_pane_id {
            *self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(active_pane_id);
        }
    }

    /// Atomically update a layout and, when supplied, the global active pane.
    pub fn update_layout(
        &self,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: Option<String>,
    ) {
        let _lifecycle = self.lifecycle.lock();
        self.update_layout_locked(tab_id, value, active_pane_id);
    }

    pub fn rename_tab(&self, tab_id: &str, title: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let renamed = self.tabs.rename(tab_id, title);
        if renamed {
            self.schedule_snapshot();
        }
        renamed
    }

    /// Apply a client-provided tab order. Unknown ids are dropped and tabs
    /// known to the server but absent from the list keep their relative order,
    /// appended after the listed ones. Returns the new full `tab_order` when
    /// the order changed, or `None` when it is a no-op (so the caller can skip
    /// the broadcast).
    pub fn reorder_tabs(&self, tab_ids: &[String]) -> Option<Vec<String>> {
        let _lifecycle = self.lifecycle.lock();
        let new_order = self.tabs.reorder(tab_ids);
        if new_order.is_some() {
            self.schedule_snapshot();
        }
        new_order
    }

    /// Publish a newly-created tab only if the exact session is still a member.
    pub fn insert_tab_for_session(
        &self,
        pane_id: &str,
        session: &std::sync::Arc<Session>,
        tab_id: String,
        value: serde_json::Value,
        active_pane_id: String,
    ) -> bool {
        let _lifecycle = self.lifecycle.lock();
        let is_current = self
            .sessions
            .get(pane_id)
            .is_some_and(|current| std::sync::Arc::ptr_eq(&current, session));
        if is_current {
            self.update_layout_locked(tab_id, value, Some(active_pane_id));
        }
        is_current
    }

    pub fn set_active_pane_id(&self, pane_id: Option<String>) {
        let _lifecycle = self.lifecycle.lock();
        *self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = pane_id;
        self.schedule_snapshot();
    }

    /// Check if a `pane_id` belongs to any registered tab layout.
    /// Used to prevent creating fallback PTY sessions for SSH panes.
    pub fn is_pane_in_any_tab(&self, pane_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.tabs.any_tab_has_pane(pane_id)
    }

    pub(super) fn is_pane_referenced_by_terminal_leaf(&self, pane_id: &str) -> bool {
        let _lifecycle = self.lifecycle.lock();
        self.tabs.any_tab_has_terminal_leaf(pane_id)
    }

    /// The tab's stored entry, copied out so the caller holds no map guard.
    /// `None` when there is no such tab.
    ///
    /// The layout was parsed when the tab was stored, so a tree the parser
    /// cannot read is kept as it is instead of being lost.
    #[must_use]
    pub fn tab_layout_entry(&self, tab_id: &str) -> Option<TabLayoutEntry> {
        self.tabs.entry(tab_id)
    }

    /// Whether `tab_id` names a stored tab.
    #[must_use]
    pub fn has_tab(&self, tab_id: &str) -> bool {
        self.tabs.has(tab_id)
    }

    /// How many tabs are stored.
    #[must_use]
    pub fn tab_count(&self) -> usize {
        self.tabs.count()
    }

    /// The leaf `activate` should focus for `tab_id`: its active pane when it
    /// has one, else its first leaf. `None` when the tab does not exist or has
    /// no leaf to focus.
    #[must_use]
    pub fn tab_focus_pane(&self, tab_id: &str) -> Option<String> {
        self.tabs.focus_pane(tab_id)
    }

    /// The title a client gave `tab_id` with `rename_tab`.
    #[must_use]
    pub fn tab_title(&self, tab_id: &str) -> Option<String> {
        self.tabs.title(tab_id)
    }

    /// The tab whose layout holds `pane_id`, if there is one.
    #[must_use]
    pub fn tab_for_pane(&self, pane_id: &str) -> Option<String> {
        self.tabs.tab_for_pane(pane_id)
    }

    /// The tab that focuses `pane_id`, or that is `pane_id` itself.
    #[must_use]
    pub fn tab_with_focus_pane(&self, pane_id: &str) -> Option<String> {
        self.tabs.tab_with_focus_pane(pane_id)
    }

    /// Remove a `pane_id` from all parent tab layouts. If removing it causes
    /// a split to have only one child, the split collapses into that child.
    /// Returns the list of tab IDs whose layouts became empty (i.e. the pane
    /// was the last leaf) so the caller can broadcast `TabClosed` for them.
    pub fn purge_pane_from_layouts(&self, pane_id: &str) -> Vec<String> {
        let _lifecycle = self.lifecycle.lock();
        self.purge_pane_from_layouts_locked(pane_id, true).closed_tabs
    }

    pub(super) fn purge_pane_from_layouts_locked(
        &self,
        pane_id: &str,
        skip_matching_tab: bool,
    ) -> LayoutChanges {
        let mut updates: Vec<(String, TabLayoutEntry)> = Vec::new();
        let mut emptied_tabs: Vec<String> = Vec::new();

        for entry in &self.tabs.layouts {
            let tab_pane_id = entry.key();
            if skip_matching_tab && tab_pane_id == pane_id {
                continue;
            }
            let tab = entry.value();
            let Some(layout) = &tab.layout else { continue };
            // `without_pane` says whether the tab changed at all, so a layout
            // that never held the pane is left exactly as it was stored.
            match layout.without_pane(pane_id) {
                Removal::Untouched => {}
                Removal::Emptied => emptied_tabs.push(tab_pane_id.clone()),
                Removal::Replaced(next) => {
                    // Keep the active pane while it is still one of the leaves;
                    // otherwise fall back to the first one that is left.
                    let new_leaf_ids = next.read(
                        |tree| {
                            tree.leaves()
                                .into_iter()
                                .map(|leaf| leaf.pane_id.clone())
                                .collect::<Vec<_>>()
                        },
                        collect_leaf_pane_ids,
                    );
                    let active_pane_id = tab
                        .active_pane_id
                        .as_deref()
                        .filter(|id| new_leaf_ids.iter().any(|leaf| leaf == id))
                        .map(str::to_owned)
                        .or_else(|| new_leaf_ids.first().cloned());
                    updates.push((tab_pane_id.clone(), tab.with_layout(*next, active_pane_id)));
                }
            }
        }

        let mut layout_updates = Vec::new();
        for (tab_id, entry) in updates {
            let layout = entry.layout_json().unwrap_or(serde_json::Value::Null);
            let active_pane_id = entry.active_pane_id.clone().unwrap_or_default();
            self.store_tab_locked(tab_id.clone(), entry);
            layout_updates.push(LayoutUpdate { tab_id, layout, active_pane_id });
        }
        for tab_id in &emptied_tabs {
            self.remove_tab_locked(tab_id);
        }
        LayoutChanges { closed_tabs: emptied_tabs, updates: layout_updates }
    }

    pub fn tab_list(&self) -> (Vec<TabInfo>, Option<String>) {
        // Prune stale tab layouts whose terminal leaves no longer have PTY sessions.
        // Leaves with kind=plugin|files|web have no PTY and are exempt - a tab with
        // only non-terminal leaves is NOT stale.
        {
            let _lifecycle = self.lifecycle.lock();
            let stale = self
                .tabs
                .layouts
                .iter()
                .filter_map(|e| {
                    let tab = e.value();
                    tab.layout.as_ref()?;
                    if tab.leaf_ids().is_empty() {
                        return Some(e.key().clone());
                    }
                    // Only terminal leaves require a live PTY session.
                    if tab.terminal_leaf_ids().iter().any(|id| !self.sessions.contains_key(id)) {
                        return Some(e.key().clone());
                    }
                    None
                })
                .collect::<Vec<_>>();
            for key in &stale {
                self.remove_tab_locked(key);
            }
        }

        let order = self.tabs.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let order_index = |tab_id: &str| -> usize {
            order.iter().position(|id| id == tab_id).unwrap_or(usize::MAX)
        };

        let mut tabs: Vec<TabInfo> = self
            .tabs
            .layouts
            .iter()
            .map(|e| {
                let tab_id = e.key().clone();
                let tab = e.value();
                let layout = tab.layout_json();
                let pane_id =
                    layout.as_ref().and_then(first_leaf_id).unwrap_or_else(|| tab_id.clone());
                let active_pane_id = tab.active_pane_id.clone();
                let cwd = self.sessions.get(&pane_id).and_then(|session| {
                    session.cwd_for_workspace().map(|path| path.to_string_lossy().to_string())
                });
                let connection_id = self
                    .sessions
                    .get(&pane_id)
                    .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.profile_id.clone()));
                // Explicit assignment wins over SSH params so a tab moved out
                // of its connection's workspace stays there.
                let workspace_id = self.explicit_tab_workspace(&tab_id).or_else(|| {
                    self.sessions
                        .get(&pane_id)
                        .and_then(|s| s.ssh_params.as_ref().and_then(|p| p.workspace_id.clone()))
                });
                let title = tab.title.clone();
                TabInfo {
                    tab_id,
                    pane_id,
                    layout: layout.map(WireLayout::from_value),
                    active_pane_id,
                    cwd,
                    connection_id,
                    workspace_id,
                    title,
                }
            })
            .collect();

        tabs.sort_by_key(|t| order_index(&t.tab_id));
        drop(order);

        let active =
            self.active_pane_id.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        (tabs, active)
    }

    pub(super) fn referenced_pane_ids_locked(&self) -> HashSet<String> {
        self.tabs.layouts.iter().flat_map(|entry| entry.value().terminal_leaf_ids()).collect()
    }

    pub(super) fn pane_is_referenced_locked(&self, pane_id: &str) -> bool {
        self.tabs
            .layouts
            .iter()
            .any(|entry| entry.value().terminal_leaf_ids().iter().any(|id| id == pane_id))
    }
}
