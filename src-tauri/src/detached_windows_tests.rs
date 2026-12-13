use std::sync::Arc;

use super::*;

fn info(tab_id: &str, title: Option<&str>) -> DetachedWindowInfo {
    DetachedWindowInfo {
        tab_id: tab_id.to_string(),
        label: format!("tab-{tab_id}"),
        title: title.map(str::to_string),
    }
}

#[test]
fn labels_round_trip_and_accept_uuid_shape() {
    let id = "f47ac10b-58cc-4372-a567-0e02b2c3d479";
    assert_eq!(label_for_tab(id).unwrap(), format!("tab-{id}"));
    assert_eq!(tab_id_from_label(&format!("tab-{id}")).as_deref(), Some(id));
    assert_eq!(label_for_tab("pane_1-A").unwrap(), "tab-pane_1-A");
    assert_eq!(tab_id_from_label("tab-pane_1-A").as_deref(), Some("pane_1-A"));
}

#[test]
fn labels_round_trip_and_accept_plugin_tab_ids() {
    // Plugin tabs use `plugin:<plugin_id>:<workspace_id>` as the tab id.
    for id in ["plugin:session-browser:workspace-a", "plugin:json-formatter:"] {
        assert!(is_valid_tab_id(id), "{id:?} should be accepted");
        assert_eq!(label_for_tab(id).unwrap(), format!("tab-{id}"));
        assert_eq!(tab_id_from_label(&format!("tab-{id}")).as_deref(), Some(id));
    }
}

#[test]
fn invalid_tab_ids_are_rejected() {
    for id in ["", "has space", "a/b", "a.b", "café", "a?b", "a#b"] {
        assert!(!is_valid_tab_id(id), "{id:?} should be rejected");
        assert!(label_for_tab(id).is_err(), "{id:?} should be rejected");
    }
    assert!(label_for_tab("").is_err());
}

#[test]
fn non_detached_labels_are_ignored() {
    assert_eq!(tab_id_from_label("main"), None);
    assert_eq!(tab_id_from_label("tab-"), None);
    assert_eq!(tab_id_from_label("tab-a b"), None);
    assert_eq!(tab_id_from_label("other-abc"), None);
    assert_eq!(tab_id_from_label("tab/tab-id"), None);
}

#[test]
fn duplicate_open_is_deduplicated_until_the_window_is_removed() {
    let registry = DetachedTabWindows::default();
    assert!(registry.begin_create("one"));
    assert!(!registry.begin_create("one"), "in-flight creation must be deduplicated");
    registry.finish_create(info("one", Some("One")));
    assert!(!registry.begin_create("one"), "existing window must be deduplicated");
    assert_eq!(registry.list(), vec![info("one", Some("One"))]);

    registry.remove("one");
    assert!(registry.begin_create("one"), "closed tab can be reopened");
    registry.abort_create("one");
}

#[test]
fn waiting_for_an_in_flight_creation_unblocks_when_it_settles() {
    let registry = Arc::new(DetachedTabWindows::default());
    assert!(registry.begin_create("one"));
    let waiter = Arc::clone(&registry);
    let handle =
        std::thread::spawn(move || waiter.wait_for_creation("one", Duration::from_secs(5)));

    // Give the waiter time to reach the condvar before publishing.
    std::thread::sleep(Duration::from_millis(20));
    registry.finish_create(info("one", None));

    assert!(handle.join().unwrap());
    assert_eq!(registry.list(), vec![info("one", None)]);
}

#[test]
fn waiting_for_a_settled_tab_returns_immediately() {
    let registry = DetachedTabWindows::default();
    assert!(registry.wait_for_creation("none", Duration::from_millis(10)));
}

#[test]
fn waiting_for_creation_times_out_while_still_in_flight() {
    let registry = DetachedTabWindows::default();
    assert!(registry.begin_create("slow"));
    assert!(!registry.wait_for_creation("slow", Duration::from_millis(10)));
    registry.abort_create("slow");
}

#[test]
fn waited_creation_reports_timeout_and_stale_registry_instead_of_succeeding() {
    // Creation never settled: the caller must retry rather than assume a
    // window exists.
    let timeout = resolve_waited_creation::<()>("t", false, None).unwrap_err();
    assert!(timeout.contains("did not finish opening in time"), "{timeout}");
    assert!(timeout.contains("tab t"), "{timeout}");

    // A stale registry entry: begin_create refuses, waiting settles, but
    // Tauri has no window for the label. That must be an error too.
    let registry = DetachedTabWindows::default();
    registry.finish_create(info("stale", None));
    assert!(!registry.begin_create("stale"), "registry believes the window exists");
    assert!(registry.wait_for_creation("stale", Duration::from_millis(10)));
    let stale = resolve_waited_creation::<()>("stale", true, None).unwrap_err();
    assert!(stale.contains("registered but no longer exists"), "{stale}");

    // A live window resolves normally.
    assert_eq!(resolve_waited_creation("t", true, Some(42)).unwrap(), 42);
}

#[test]
fn aborting_a_create_allows_retry() {
    let registry = DetachedTabWindows::default();
    assert!(registry.begin_create("retry"));
    registry.abort_create("retry");
    assert!(registry.begin_create("retry"));
}

#[test]
fn list_is_sorted_and_remove_is_idempotent() {
    let registry = DetachedTabWindows::default();
    registry.finish_create(info("b", None));
    registry.finish_create(info("a", Some("Alpha")));

    assert_eq!(registry.list(), vec![info("a", Some("Alpha")), info("b", None)]);
    assert_eq!(registry.remove("a"), Some(info("a", Some("Alpha"))));
    assert_eq!(registry.remove("a"), None, "close cleanup must be idempotent");
    assert_eq!(registry.list(), vec![info("b", None)]);
}

#[test]
fn reattach_intent_rides_along_with_the_closed_entry_once() {
    let registry = DetachedTabWindows::default();
    registry.finish_create(info("a", None));
    registry.mark_reattach("a");

    let (_, reattach) = registry.take_closed("a").expect("closed entry");
    assert!(reattach, "recall intent must be reported");
    assert!(registry.take_closed("a").is_none(), "close cleanup must be idempotent");

    // A plain close carries no intent.
    registry.finish_create(info("b", None));
    let (_, reattach) = registry.take_closed("b").expect("closed entry");
    assert!(!reattach, "a user close closes the terminal");
}

#[test]
fn removing_a_window_drops_any_stale_reattach_intent() {
    let registry = DetachedTabWindows::default();
    registry.finish_create(info("a", None));
    registry.mark_reattach("a");
    registry.remove("a");

    registry.finish_create(info("a", None));
    let (_, reattach) = registry.take_closed("a").expect("reopened entry");
    assert!(!reattach, "a fresh window must not inherit the old intent");
}

#[test]
fn remembering_an_existing_window_keeps_the_old_title_when_none_is_given() {
    let registry = DetachedTabWindows::default();
    registry.remember_existing("t", "tab-t", Some("Terminal".into()));
    registry.remember_existing("t", "tab-t", None);
    assert_eq!(registry.list(), vec![info("t", Some("Terminal"))]);
    registry.remember_existing("t", "tab-t", Some("Renamed".into()));
    assert_eq!(registry.list(), vec![info("t", Some("Renamed"))]);
}
