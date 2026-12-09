use std::sync::Arc;

use super::*;

fn info(label: &str) -> PreviewWindowInfo {
    PreviewWindowInfo { label: label.to_string(), title: None }
}

#[test]
fn kind_parsing_maps_to_stable_slugs() {
    assert_eq!(PreviewKind::parse("files").unwrap().slug(), "files");
    assert_eq!(PreviewKind::parse("file").unwrap().slug(), "file");
    assert_eq!(PreviewKind::parse("web").unwrap().slug(), "web");
    assert!(PreviewKind::parse("plugin").is_err());
    assert!(PreviewKind::parse("").is_err());
}

#[test]
fn file_labels_are_deterministic_per_source_and_distinct_from_files() {
    let label = file_label("pane-1").unwrap();
    assert_eq!(label, "preview-file-pane-1");
    assert_eq!(file_label("pane-1").unwrap(), label);
    assert_ne!(file_label("pane-2").unwrap(), label);
    assert_ne!(label, files_label("pane-1").unwrap());
    assert!(is_preview_label(&label));
}

#[test]
fn file_labels_reject_unsafe_source_ids() {
    for id in ["", "has space", "a/b", "a.b", "a:b", "café", "a?b", "a#b"] {
        assert!(file_label(id).is_err(), "{id:?} should be rejected");
    }
    assert!(file_label("f47ac10b-58cc-4372-a567-0e02b2c3d479").is_ok());
}

#[test]
fn file_url_carries_kind_file_and_encoded_path() {
    let url = preview_url(
        PreviewKind::File,
        Some("docs/a b.md"),
        None,
        Some("pane-1"),
        "preview-file-pane-1",
    );
    let url = url.to_string_lossy();
    assert!(url.starts_with("preview.html?kind=file&"));
    assert!(url.contains("windowLabel=preview-file-pane-1"));
    assert!(url.contains("sourcePaneId=pane-1"));
    assert!(url.contains("path=docs%2Fa%20b.md"));
}

#[test]
fn files_labels_are_deterministic_per_source() {
    let a = files_label("pane-1").unwrap();
    assert_eq!(a, "preview-files-pane-1");
    assert_eq!(files_label("pane-1").unwrap(), a);
    assert_ne!(files_label("pane-2").unwrap(), a);
    assert!(is_preview_label(&a));
}

#[test]
fn files_labels_reject_unsafe_source_ids() {
    for id in ["", "has space", "a/b", "a.b", "a:b", "café", "a?b", "a#b"] {
        assert!(!is_safe_source_pane_id(id), "{id:?} should be rejected");
        assert!(files_label(id).is_err(), "{id:?} should be rejected");
    }
    assert!(files_label("f47ac10b-58cc-4372-a567-0e02b2c3d479").is_ok());
}

#[test]
fn web_labels_are_unique_and_prefixed() {
    let first = web_label();
    let second = web_label();
    assert_ne!(first, second);
    assert!(first.starts_with("preview-web-"));
    assert!(second.starts_with("preview-web-"));
    assert!(is_preview_label(&first));
    assert!(is_preview_label(&second));
}

#[test]
fn preview_label_validation_rejects_other_windows() {
    assert!(!is_preview_label("preview-"));
    assert!(!is_preview_label("main"));
    assert!(!is_preview_label("tab-abc"));
    assert!(is_preview_label("preview-files-pane-1"));
    assert!(is_preview_label("preview-web-x"));
}

#[test]
fn files_creation_guard_deduplicates_and_releases() {
    let registry = PreviewWindows::default();
    let label = files_label("one").unwrap();
    assert!(registry.begin_create(&label));
    assert!(!registry.begin_create(&label), "in-flight creation must be deduplicated");
    registry.finish_create(info(&label));
    assert!(!registry.begin_create(&label), "existing window must be deduplicated");
    assert_eq!(registry.list(), vec![info(&label)]);

    registry.remove(&label);
    assert!(registry.begin_create(&label), "closed window can be reopened");
    registry.abort_create(&label);
}

#[test]
fn web_windows_coexist() {
    let registry = PreviewWindows::default();
    let first = web_label();
    let second = web_label();
    assert!(registry.begin_create(&first));
    assert!(registry.begin_create(&second));
    registry.finish_create(info(&first));
    registry.finish_create(info(&second));
    assert_eq!(registry.list().len(), 2);
}

#[test]
fn removing_one_window_keeps_the_others() {
    let registry = PreviewWindows::default();
    let a = files_label("a").unwrap();
    let b = files_label("b").unwrap();
    registry.finish_create(info(&a));
    registry.finish_create(info(&b));

    assert_eq!(registry.remove(&a), Some(info(&a)));
    assert_eq!(registry.remove(&a), None, "close cleanup must be idempotent");
    assert_eq!(registry.list(), vec![info(&b)]);
}

#[test]
fn forgetting_a_window_keeps_an_in_flight_creation() {
    let registry = PreviewWindows::default();
    let label = files_label("one").unwrap();
    assert!(registry.begin_create(&label));
    registry.forget_window(&label);
    assert!(
        !registry.begin_create(&label),
        "an in-flight creation must survive a stale-window cleanup"
    );
    registry.abort_create(&label);
}

#[test]
fn waiting_for_an_in_flight_creation_unblocks_when_it_settles() {
    let registry = Arc::new(PreviewWindows::default());
    let label = web_label();
    assert!(registry.begin_create(&label));
    let waiter = Arc::clone(&registry);
    let waiting_label = label.clone();
    let handle = std::thread::spawn(move || {
        waiter.wait_for_creation(&waiting_label, Duration::from_secs(5))
    });

    // Give the waiter time to reach the condvar before publishing.
    std::thread::sleep(Duration::from_millis(20));
    registry.finish_create(info(&label));

    assert!(handle.join().unwrap());
    assert_eq!(registry.list(), vec![info(&label)]);
}

#[test]
fn waiting_for_a_settled_label_returns_immediately() {
    let registry = PreviewWindows::default();
    assert!(registry.wait_for_creation("preview-web-none", Duration::from_millis(10)));
}

#[test]
fn waiting_for_creation_times_out_while_still_in_flight() {
    let registry = PreviewWindows::default();
    let label = files_label("slow").unwrap();
    assert!(registry.begin_create(&label));
    assert!(!registry.wait_for_creation(&label, Duration::from_millis(10)));
    registry.abort_create(&label);
}

#[test]
fn waited_creation_reports_timeout_and_stale_registry_instead_of_succeeding() {
    let timeout = resolve_waited_creation::<()>("preview-web-a", false, None).unwrap_err();
    assert!(timeout.contains("did not finish opening in time"), "{timeout}");

    let registry = PreviewWindows::default();
    let label = files_label("stale").unwrap();
    registry.finish_create(info(&label));
    assert!(!registry.begin_create(&label), "registry believes the window exists");
    assert!(registry.wait_for_creation(&label, Duration::from_millis(10)));
    let stale = resolve_waited_creation::<()>(&label, true, None).unwrap_err();
    assert!(stale.contains("registered but no longer exists"), "{stale}");

    assert_eq!(resolve_waited_creation("preview-web-a", true, Some(42)).unwrap(), 42);
}

#[test]
fn aborting_a_create_allows_retry() {
    let registry = PreviewWindows::default();
    let label = web_label();
    assert!(registry.begin_create(&label));
    registry.abort_create(&label);
    assert!(registry.begin_create(&label));
}

#[test]
fn remembering_an_existing_window_keeps_the_old_title_when_none_is_given() {
    let registry = PreviewWindows::default();
    let label = files_label("t").unwrap();
    let mut first = info(&label);
    first.title = Some("Terminal".into());
    registry.remember_existing(first.clone());
    registry.remember_existing(info(&label));
    assert_eq!(registry.list(), vec![first]);

    let mut renamed = info(&label);
    renamed.title = Some("Renamed".into());
    registry.remember_existing(renamed.clone());
    assert_eq!(registry.list(), vec![renamed]);
}

#[test]
fn preview_url_encodes_every_query_value() {
    let url = preview_url(
        PreviewKind::Files,
        Some("/tmp/a b&c/文件.md"),
        None,
        Some("pane-1"),
        "preview-files-pane-1",
    );
    let url = url.to_string_lossy();
    assert!(url.starts_with("preview.html?kind=files"));
    assert!(url.contains("windowLabel=preview-files-pane-1"));
    assert!(url.contains("sourcePaneId=pane-1"));
    assert!(url.contains("%20"));
    assert!(url.contains("%26"));
    assert!(!url.contains("a b&c"));
}

#[test]
fn web_url_is_part_of_the_entry_url() {
    let url = preview_url(
        PreviewKind::Web,
        None,
        Some("http://localhost:3000/x?y=1"),
        None,
        "preview-web-x",
    );
    let url = url.to_string_lossy();
    assert!(url.starts_with("preview.html?kind=web"));
    assert!(url.contains("windowLabel=preview-web-x"));
    assert!(url.contains("%3A%2F%2F"));
    assert!(url.contains("%3Fy%3D1"));
    assert!(!url.contains("path="));
}
