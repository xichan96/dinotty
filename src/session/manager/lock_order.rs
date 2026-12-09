//! The lifecycle lock, wrapped so its acquisition is observable.
//!
//! The rule this exists to check: the lifecycle mutex and per-session locks
//! (`screen`, `status`, `backend`, `exited`) are never held together. A
//! thread-local counter is enough because a `std::sync::MutexGuard` cannot be
//! held across an await, so the guard stays on the acquiring thread.

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard, PoisonError};

thread_local! {
    static HELD: Cell<u32> = const { Cell::new(0) };
}

/// True while this thread holds a [`LifecycleGuard`].
pub(crate) fn lifecycle_is_held() -> bool {
    HELD.with(|held| held.get() > 0)
}

pub(crate) struct LifecycleMutex(Mutex<()>);

impl LifecycleMutex {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(()))
    }

    pub(crate) fn lock(&self) -> LifecycleGuard<'_> {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        HELD.with(|held| held.set(held.get() + 1));
        LifecycleGuard(guard)
    }
}

pub(crate) struct LifecycleGuard<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

impl Drop for LifecycleGuard<'_> {
    fn drop(&mut self) {
        HELD.with(|held| held.set(held.get().saturating_sub(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lifecycle_guard_marks_and_clears_the_thread() {
        let lock = LifecycleMutex::new();
        assert!(!lifecycle_is_held());
        {
            let _guard = lock.lock();
            assert!(lifecycle_is_held());
        }
        assert!(!lifecycle_is_held());
    }

    #[test]
    fn the_lifecycle_lock_is_mutually_exclusive() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        let lock = Arc::new(LifecycleMutex::new());
        let inside = Arc::new(AtomicUsize::new(0));
        let overlapped = Arc::new(AtomicBool::new(false));
        let handles: Vec<_> = (0..4)
            .map(|_| {
                let lock = Arc::clone(&lock);
                let inside = Arc::clone(&inside);
                let overlapped = Arc::clone(&overlapped);
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        let _guard = lock.lock();
                        if inside.fetch_add(1, Ordering::SeqCst) != 0 {
                            overlapped.store(true, Ordering::SeqCst);
                        }
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(!overlapped.load(Ordering::SeqCst), "two threads held the lifecycle lock");
    }
}
