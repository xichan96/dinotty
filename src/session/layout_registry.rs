//! The tab-level persistence: layouts, workspace assignments and tab order.
//!
//! Extracted from [`SessionManager`](super::SessionManager) so the layout data
//! can be tested and moved without touching the session table.

use dashmap::DashMap;
use std::sync::Mutex;

use super::tab_entry::TabLayoutEntry;

/// The tab-level persistence: each tab's layout, its explicit workspace
/// assignment and the display order.
#[derive(Default)]
pub struct LayoutRegistry {
    /// What each tab stores, keyed by tab id.
    pub(crate) layouts: DashMap<String, TabLayoutEntry>,
    /// Explicit tab→workspace assignments. A tab absent from this map has no
    /// explicit assignment and falls back to SSH params / cwd attribution.
    /// Kept out of `layouts` because layout JSON is rewritten wholesale by
    /// `update_layout` and its siblings, which would erase the assignment.
    pub(crate) workspaces: DashMap<String, Option<String>>,
    pub(crate) order: Mutex<Vec<String>>,
}

impl LayoutRegistry {
    /// The tab's stored entry, copied out so the caller holds no map guard.
    #[must_use]
    pub(crate) fn entry(&self, tab_id: &str) -> Option<TabLayoutEntry> {
        self.layouts.get(tab_id).map(|entry| entry.value().clone())
    }

    #[must_use]
    pub(crate) fn has(&self, tab_id: &str) -> bool {
        self.layouts.contains_key(tab_id)
    }

    #[must_use]
    pub(crate) fn count(&self) -> usize {
        self.layouts.len()
    }

    #[must_use]
    pub(crate) fn focus_pane(&self, tab_id: &str) -> Option<String> {
        self.entry(tab_id)?.focus_pane()
    }

    #[must_use]
    pub(crate) fn title(&self, tab_id: &str) -> Option<String> {
        self.entry(tab_id)?.title
    }

    #[must_use]
    pub(crate) fn tab_for_pane(&self, pane_id: &str) -> Option<String> {
        self.layouts
            .iter()
            .find(|entry| entry.value().has_pane(pane_id))
            .map(|entry| entry.key().clone())
    }

    #[must_use]
    pub(crate) fn tab_with_focus_pane(&self, pane_id: &str) -> Option<String> {
        self.layouts
            .iter()
            .find(|entry| {
                entry.key() == pane_id || entry.value().focus_pane().as_deref() == Some(pane_id)
            })
            .map(|entry| entry.key().clone())
    }

    #[must_use]
    pub(crate) fn any_tab_has_pane(&self, pane_id: &str) -> bool {
        self.layouts.iter().any(|entry| entry.value().has_pane(pane_id))
    }

    #[must_use]
    pub(crate) fn any_tab_has_terminal_leaf(&self, pane_id: &str) -> bool {
        self.layouts
            .iter()
            .any(|entry| entry.value().terminal_leaf_ids().iter().any(|id| id == pane_id))
    }

    /// Store a tab and (once) its order position. Callers decide whether the
    /// change is worth a snapshot: the registry never signals the debounce task.
    pub(crate) fn store(&self, tab_id: String, entry: TabLayoutEntry) {
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !order.contains(&tab_id) {
            order.push(tab_id.clone());
        }
        drop(order);
        self.layouts.insert(tab_id, entry);
    }

    /// Drop the layout, the workspace assignment and the order entry.
    pub(crate) fn remove(&self, tab_id: &str) -> bool {
        let removed = self.layouts.remove(tab_id).is_some();
        self.workspaces.remove(tab_id);
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        order.retain(|id| id != tab_id);
        removed
    }

    pub(crate) fn rename(&self, tab_id: &str, title: &str) -> bool {
        let Some(mut entry) = self.layouts.get_mut(tab_id) else {
            return false;
        };
        entry.title = Some(title.to_owned());
        true
    }

    /// Apply a client-provided order. Unknown ids are dropped, tabs missing
    /// from the list keep their relative position after the listed ones, and
    /// `None` means "nothing changed".
    pub(crate) fn reorder(&self, tab_ids: &[String]) -> Option<Vec<String>> {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut new_order: Vec<String> = Vec::new();
        for id in tab_ids {
            if seen.insert(id.as_str()) && self.layouts.contains_key(id.as_str()) {
                new_order.push(id.clone());
            }
        }
        if new_order.is_empty() {
            return None;
        }
        let mut order = self.order.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for id in order.iter() {
            if !seen.contains(id.as_str()) {
                new_order.push(id.clone());
            }
        }
        if *order == new_order {
            return None;
        }
        order.clone_from(&new_order);
        Some(new_order)
    }

    /// Set or clear a tab's explicit workspace assignment. `false` when the
    /// tab does not exist.
    pub(crate) fn set_workspace(&self, tab_id: &str, workspace_id: Option<String>) -> bool {
        if !self.layouts.contains_key(tab_id) {
            return false;
        }
        match workspace_id {
            Some(id) => {
                self.workspaces.insert(tab_id.to_string(), Some(id));
            }
            None => {
                self.workspaces.remove(tab_id);
            }
        }
        true
    }

    /// Drop assignments pointing at `workspace_id`; sorted ids come back.
    pub(crate) fn clear_workspace_assignments(&self, workspace_id: &str) -> Vec<String> {
        let mut cleared = Vec::new();
        self.workspaces.retain(|tab_id, assigned| {
            if assigned.as_deref() == Some(workspace_id) {
                cleared.push(tab_id.clone());
                false
            } else {
                true
            }
        });
        cleared.sort();
        cleared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(pane_id: &str) -> TabLayoutEntry {
        TabLayoutEntry::from_value(serde_json::json!({
            "layout": { "type": "leaf", "paneId": pane_id }
        }))
    }

    #[test]
    fn the_accessors_read_the_maps_the_registry_owns() {
        let registry = LayoutRegistry::default();
        registry.layouts.insert("t1".into(), entry("p1"));
        registry.layouts.insert("t2".into(), entry("p2"));

        assert_eq!(registry.count(), 2);
        assert!(registry.has("t1"));
        assert!(!registry.has("missing"));
        assert_eq!(registry.tab_for_pane("p2").as_deref(), Some("t2"));
        assert_eq!(registry.tab_with_focus_pane("p1").as_deref(), Some("t1"));
        assert!(registry.any_tab_has_pane("p1"));
        assert!(!registry.any_tab_has_pane("nope"));
        assert_eq!(registry.focus_pane("t2").as_deref(), Some("p2"));
    }
}
