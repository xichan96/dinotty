use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::window_host::{focus_window, run_on_main_thread_blocking};

pub const LABEL_PREFIX: &str = "tab-";
pub const CLOSED_EVENT: &str = "tab-window-closed";

const DEFAULT_TITLE: &str = "Dinotty";
const WINDOW_WIDTH: f64 = 1000.0;
const WINDOW_HEIGHT: f64 = 700.0;
const MIN_WINDOW_WIDTH: f64 = 600.0;
const MIN_WINDOW_HEIGHT: f64 = 400.0;

/// Metadata about one detached tab window. Serialized as-is (`snake_case`), so
/// the `tab-window-closed` payload and list results stay consistent.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DetachedWindowInfo {
    pub tab_id: String,
    pub label: String,
    pub title: Option<String>,
}

/// Tab ids become part of a window label and a URL query, so keep them to a
/// conservative character set. Generated ids (UUIDs) qualify, and so do plugin
/// tabs (`plugin:<plugin_id>:<workspace_id>`), which use `:` as a separator.
#[must_use]
pub fn is_valid_tab_id(tab_id: &str) -> bool {
    !tab_id.is_empty()
        && tab_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
}

pub fn label_for_tab(tab_id: &str) -> Result<String, String> {
    if !is_valid_tab_id(tab_id) {
        return Err(format!("invalid tab id: {tab_id:?}"));
    }
    Ok(format!("{LABEL_PREFIX}{tab_id}"))
}

#[must_use]
pub fn tab_id_from_label(label: &str) -> Option<String> {
    let tab_id = label.strip_prefix(LABEL_PREFIX)?;
    is_valid_tab_id(tab_id).then(|| tab_id.to_string())
}

#[derive(Default)]
struct Registry {
    /// Keyed by tab id; the label is derivable but stored for direct responses.
    windows: BTreeMap<String, DetachedWindowInfo>,
    /// Reservations for windows whose creation is still in flight.
    creating: BTreeSet<String>,
    /// Tab ids whose next window close means "return to the main window"
    /// rather than "close the terminal". Set by `close_tab_window` callers
    /// (Mission Control's recall action), consumed by the `Destroyed` hook.
    reattaching: BTreeSet<String>,
}

/// Tauri-managed registry of detached tab windows.
///
/// All methods are pure Rust and take no `AppHandle`, so they can be unit
/// tested without a running application.
#[derive(Default)]
pub struct DetachedTabWindows {
    inner: Mutex<Registry>,
    /// Signalled whenever a creation reservation settles (window published or
    /// creation aborted), so a concurrent `open_tab_window` can wait for the
    /// in-flight window instead of returning silently.
    settled: Condvar,
}

impl DetachedTabWindows {
    fn lock(&self) -> MutexGuard<'_, Registry> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Reserve a creation slot. Returns false when the tab already has a
    /// window or another creation is in flight.
    fn begin_create(&self, tab_id: &str) -> bool {
        let mut registry = self.lock();
        if registry.windows.contains_key(tab_id) || registry.creating.contains(tab_id) {
            return false;
        }
        registry.creating.insert(tab_id.to_string());
        true
    }

    fn finish_create(&self, info: DetachedWindowInfo) {
        {
            let mut registry = self.lock();
            registry.creating.remove(&info.tab_id);
            registry.windows.insert(info.tab_id.clone(), info);
        }
        self.settled.notify_all();
    }

    fn abort_create(&self, tab_id: &str) {
        {
            self.lock().creating.remove(tab_id);
        }
        self.settled.notify_all();
    }

    /// Block until no creation is in flight for `tab_id`, or `timeout`
    /// elapses. Returns true when creation settled before the deadline.
    fn wait_for_creation(&self, tab_id: &str, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut registry = self.lock();
        while registry.creating.contains(tab_id) {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            let (guard, _) = self
                .settled
                .wait_timeout(registry, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            registry = guard;
        }
        true
    }

    /// Record a window that already exists outside the registry (for example
    /// after the registry was lost) and refresh its title when one is given.
    fn remember_existing(&self, tab_id: &str, label: &str, title: Option<String>) {
        {
            let mut registry = self.lock();
            registry.creating.remove(tab_id);
            match registry.windows.get_mut(tab_id) {
                Some(info) => {
                    if title.is_some() {
                        info.title = title;
                    }
                }
                None => {
                    registry.windows.insert(
                        tab_id.to_string(),
                        DetachedWindowInfo {
                            tab_id: tab_id.to_string(),
                            label: label.to_string(),
                            title,
                        },
                    );
                }
            }
        }
        self.settled.notify_all();
    }

    /// Remove a tab's entry. Idempotent: returns the removed entry, if any.
    fn remove(&self, tab_id: &str) -> Option<DetachedWindowInfo> {
        let removed = {
            let mut registry = self.lock();
            registry.creating.remove(tab_id);
            registry.reattaching.remove(tab_id);
            registry.windows.remove(tab_id)
        };
        self.settled.notify_all();
        removed
    }

    /// Remember that closing `tab_id`'s window means "return to the main
    /// window". Any other close kills the terminal, so the default is false.
    fn mark_reattach(&self, tab_id: &str) {
        self.lock().reattaching.insert(tab_id.to_string());
    }

    fn clear_reattach(&self, tab_id: &str) {
        self.lock().reattaching.remove(tab_id);
    }

    /// Drop the window entry and take its reattach intent. Both are reported
    /// to the main window so a user close and a programmatic recall stay
    /// distinct.
    fn take_closed(&self, tab_id: &str) -> Option<(DetachedWindowInfo, bool)> {
        let taken = {
            let mut registry = self.lock();
            registry.creating.remove(tab_id);
            let info = registry.windows.remove(tab_id);
            let reattach = registry.reattaching.remove(tab_id);
            info.map(|info| (info, reattach))
        };
        self.settled.notify_all();
        taken
    }

    fn list(&self) -> Vec<DetachedWindowInfo> {
        self.lock().windows.values().cloned().collect()
    }
}

/// Adopt a window that already exists in Tauri (possibly outside the registry)
/// and bring it to the front.
fn adopt_and_focus(
    state: &DetachedTabWindows,
    tab_id: &str,
    label: &str,
    title: Option<&str>,
    window: &WebviewWindow,
) -> Result<(), String> {
    state.remember_existing(tab_id, label, title.map(str::to_string));
    if let Some(title) = title {
        if let Err(error) = window.set_title(title) {
            tracing::warn!(%error, tab_id, "failed to update detached window title");
        }
    }
    focus_window(window)
}

/// Decide the outcome of losing the creation race for `tab_id`.
///
/// Split out from [`open_tab_window`] so both failure branches are unit
/// testable without a running Tauri application. A settled creation with no
/// live window means the registry entry is stale; reporting it as an error lets
/// the frontend roll back its optimistic detach state instead of leaving a tab
/// hidden with no window to show it.
fn resolve_waited_creation<T>(
    tab_id: &str,
    creation_settled: bool,
    window: Option<T>,
) -> Result<T, String> {
    if !creation_settled {
        return Err(format!(
            "detached window for tab {tab_id} did not finish opening in time; try again"
        ));
    }
    window.ok_or_else(|| {
        format!("detached window for tab {tab_id} is registered but no longer exists; try again")
    })
}

/// Create the detached window for `tab_id`, or focus it when it already exists.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub fn open_tab_window(
    app: AppHandle,
    state: State<'_, DetachedTabWindows>,
    tab_id: String,
    title: Option<String>,
) -> Result<(), String> {
    let label = label_for_tab(&tab_id)?;

    if let Some(window) = app.get_webview_window(&label) {
        return adopt_and_focus(&state, &tab_id, &label, title.as_deref(), &window);
    }

    if !state.begin_create(&tab_id) {
        // Another call owns creation (or the registry holds a stale entry).
        // Wait briefly for it to publish the window and focus it, so a second
        // open request is not a silent no-op.
        let settled = state.wait_for_creation(&tab_id, Duration::from_secs(3));
        let window = if settled { app.get_webview_window(&label) } else { None };
        return match resolve_waited_creation(&tab_id, settled, window) {
            Ok(window) => adopt_and_focus(&state, &tab_id, &label, title.as_deref(), &window),
            Err(error) => {
                if settled {
                    // The registry pointed at a window Tauri no longer knows
                    // about; drop it so a retry can create a fresh one.
                    state.remove(&tab_id);
                }
                tracing::warn!(tab_id, %error, "detached window open failed");
                Err(error)
            }
        };
    }

    let window_title = title.clone().unwrap_or_else(|| DEFAULT_TITLE.to_string());
    let url = PathBuf::from(format!("detached.html?tabId={}", urlencoding::encode(&tab_id)));
    let app_for_create = app.clone();
    let label_for_create = label.clone();
    let tab_id_for_log = tab_id.clone();

    let created = run_on_main_thread_blocking(&app, move || {
        if let Some(window) = app_for_create.get_webview_window(&label_for_create) {
            return Ok(window);
        }
        WebviewWindowBuilder::new(&app_for_create, &label_for_create, WebviewUrl::App(url))
            .title(window_title)
            .inner_size(WINDOW_WIDTH, WINDOW_HEIGHT)
            .min_inner_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT)
            .decorations(true)
            // Equivalent of `dragDropEnabled: false`: keep HTML5 drag and drop.
            .disable_drag_drop_handler()
            .build()
            .map_err(|error| format!("failed to create detached window: {error}"))
    });

    let window = match created {
        Ok(Ok(window)) => window,
        Ok(Err(error)) | Err(error) => {
            state.abort_create(&tab_id);
            tracing::error!(tab_id = %tab_id_for_log, %error, "detached window creation failed");
            return Err(error);
        }
    };

    state.finish_create(DetachedWindowInfo { tab_id, label, title });
    tracing::info!(tab_id = %tab_id_for_log, "detached window opened");
    focus_window(&window)
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub fn focus_tab_window(app: AppHandle, tab_id: String) -> Result<(), String> {
    let label = label_for_tab(&tab_id)?;
    let window = app
        .get_webview_window(&label)
        .ok_or_else(|| format!("detached window for tab {tab_id} not found"))?;
    focus_window(&window)
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command extractors are passed by value by the macro"
)]
pub fn list_detached_tab_windows(state: State<'_, DetachedTabWindows>) -> Vec<DetachedWindowInfo> {
    state.list()
}

/// Close a detached window. `reattach` selects what the close means: `true`
/// returns the tab to the main window (Mission Control's recall action);
/// `false`, the default, closes the terminal. Closing is idempotent: when the
/// window is already gone the registry entry is dropped and the main window is
/// notified with the same intent.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub fn close_tab_window(
    app: AppHandle,
    state: State<'_, DetachedTabWindows>,
    tab_id: String,
    reattach: Option<bool>,
) -> Result<(), String> {
    let reattach = reattach.unwrap_or(false);
    let label = label_for_tab(&tab_id)?;
    if reattach {
        state.mark_reattach(&tab_id);
    }
    if let Some(window) = app.get_webview_window(&label) {
        return window.close().map_err(|error| {
            if reattach {
                state.clear_reattach(&tab_id);
            }
            format!("failed to close detached window: {error}")
        });
    }
    match state.take_closed(&tab_id) {
        Some((_info, intent)) => notify_main_window_closed(&app, &tab_id, intent),
        // No registry entry: the intent (if any) has nothing to attach to.
        None => state.clear_reattach(&tab_id),
    }
    Ok(())
}

fn notify_main_window_closed(app: &AppHandle, tab_id: &str, reattach: bool) {
    if let Err(error) = app.emit_to(
        "main",
        CLOSED_EVENT,
        serde_json::json!({ "tab_id": tab_id, "reattach": reattach }),
    ) {
        tracing::warn!(%error, tab_id, "failed to notify main window of detached close");
    }
}

/// Lifecycle hook for `tab-*` windows.
///
/// Returns true when the event belonged to a detached window. Cleanup runs only
/// on `Destroyed`: `CloseRequested` can be prevented or deferred, and removing
/// the registry entry (plus telling the main window) there would drop a window
/// that is still alive. This hook never prevents the close, so every window
/// that closes reaches `Destroyed`. The cleanup is idempotent.
pub fn handle_detached_window_event(window: &tauri::Window, event: &tauri::WindowEvent) -> bool {
    let Some(tab_id) = tab_id_from_label(window.label()) else {
        return false;
    };
    if matches!(event, tauri::WindowEvent::Destroyed) {
        let app = window.app_handle();
        if let Some((_info, reattach)) = app.state::<DetachedTabWindows>().take_closed(&tab_id) {
            notify_main_window_closed(app, &tab_id, reattach);
        }
    }
    true
}

#[cfg(test)]
#[path = "detached_windows_tests.rs"]
mod tests;
