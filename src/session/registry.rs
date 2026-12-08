//! The session membership table.
//!
//! The map is private so membership can only change through the manager's
//! lifecycle-guarded paths. Readers get a [`SessionRef`] — a cloned `Arc`, not
//! a shard guard — so a read never keeps a lock across an await and never
//! holds one while taking `lifecycle`. `insert_vacant`/`remove_if` are
//! crate-private and assert the caller holds `lifecycle`.

use std::ops::Deref;
use std::sync::Arc;

use dashmap::DashMap;

use super::manager::lifecycle_is_held;
use super::Session;

/// One session read out of the registry. Owns its `Arc`, so the shard guard is
/// released before the caller does anything with it.
pub struct SessionRef(Arc<Session>);

impl SessionRef {
    #[must_use]
    pub fn value(&self) -> &Arc<Session> {
        &self.0
    }

    #[must_use]
    pub fn arc(&self) -> Arc<Session> {
        Arc::clone(&self.0)
    }
}

impl Deref for SessionRef {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.0
    }
}

/// Membership table with lock-free reads and lifecycle-guarded writes.
pub struct SessionRegistry {
    sessions: DashMap<String, Arc<Session>>,
}

impl SessionRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self { sessions: DashMap::new() }
    }

    #[must_use]
    pub fn get(&self, pane_id: &str) -> Option<SessionRef> {
        self.sessions.get(pane_id).map(|entry| SessionRef(Arc::clone(entry.value())))
    }

    #[must_use]
    pub fn contains_key(&self, pane_id: &str) -> bool {
        self.sessions.contains_key(pane_id)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Snapshot of the member ids, for callers that would otherwise walk the
    /// map. No ordering is guaranteed.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.sessions.iter().map(|entry| entry.key().clone()).collect()
    }

    /// Snapshot of the member handles.
    #[must_use]
    pub fn snapshot(&self) -> Vec<Arc<Session>> {
        self.sessions.iter().map(|entry| Arc::clone(entry.value())).collect()
    }

    /// Snapshot of `(pane_id, session)` pairs for callers that need both.
    #[must_use]
    pub fn entries(&self) -> Vec<(String, Arc<Session>)> {
        self.sessions.iter().map(|entry| (entry.key().clone(), Arc::clone(entry.value()))).collect()
    }

    /// Publish a session only into a vacant pane generation.
    ///
    /// # Panics
    /// Debug builds assert that the caller holds `lifecycle`.
    pub(crate) fn insert_vacant(&self, pane_id: String, session: Arc<Session>) -> bool {
        debug_assert!(lifecycle_is_held(), "session insertion requires the lifecycle lock");
        match self.sessions.entry(pane_id) {
            dashmap::mapref::entry::Entry::Vacant(entry) => {
                entry.insert(session);
                true
            }
            dashmap::mapref::entry::Entry::Occupied(_) => false,
        }
    }

    /// Remove a session if it is still the expected generation.
    ///
    /// # Panics
    /// Debug builds assert that the caller holds `lifecycle`.
    pub(crate) fn remove_if(
        &self,
        pane_id: &str,
        expected: Option<&Arc<Session>>,
    ) -> Option<Arc<Session>> {
        debug_assert!(lifecycle_is_held(), "session removal requires the lifecycle lock");
        if let Some(expected) = expected {
            let current = self.sessions.get(pane_id)?;
            if !Arc::ptr_eq(current.value(), expected) {
                return None;
            }
        }
        self.sessions.remove(pane_id).map(|(_, session)| session)
    }

    /// Seed membership from tests that do not run the spawn path.
    ///
    /// Deliberately does not assert the lifecycle lock; production code must
    /// not call this. Replaced by a test-only constructor when the field
    /// becomes private.
    #[doc(hidden)]
    pub fn insert_for_test(&self, pane_id: String, session: Arc<Session>) {
        self.sessions.insert(pane_id, session);
    }
}

impl Default for SessionRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::test_support::stub_session;

    #[test]
    fn reads_return_snapshots_of_both_ids_and_handles() {
        let registry = SessionRegistry::new();
        registry.insert_for_test("a".into(), stub_session());
        registry.insert_for_test("b".into(), stub_session());

        assert_eq!(registry.len(), 2);
        assert!(!registry.is_empty());
        assert!(registry.contains_key("a"));
        assert!(registry.get("b").is_some());
        assert!(registry.get("missing").is_none());

        let mut ids = registry.ids();
        ids.sort();
        assert_eq!(ids, ["a", "b"]);
        let mut entry_ids: Vec<String> = registry.entries().into_iter().map(|(id, _)| id).collect();
        entry_ids.sort();
        assert_eq!(entry_ids, ["a", "b"]);
        assert_eq!(registry.snapshot().len(), 2);
    }
}
