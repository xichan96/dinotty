use super::actors::{agent_from_argv, resolve_worker_argv, unknown_actors, valid_actor_ids};
use super::handlers::{can_reuse_attached_run, layout_references_run, set_sequence_pane_options};
use super::store::WorkflowStore;
use super::types::{plugin_options, ManagerRef, SequenceEvent, WorkflowRun};
use serde_json::json;

fn sample_run(run_id: &str, pane_id: &str, updated_at: &str) -> WorkflowRun {
    WorkflowRun {
        version: 1,
        run_id: run_id.to_string(),
        status: "discussing".into(),
        repo: Some("/tmp/repo".into()),
        created_at: "2026-12-22T09:00:00Z".into(),
        updated_at: updated_at.to_string(),
        manager: ManagerRef {
            pane_id: pane_id.to_string(),
            tab_id: "tab-1".to_string(),
            agent: "claude".into(),
            tab_open: None,
        },
        workers: Vec::new(),
        sequence: Vec::new(),
    }
}

#[test]
fn store_round_trips_and_finds_manager_pane() {
    let tmp = tempfile::tempdir().unwrap();
    let store = WorkflowStore::new_with_base(tmp.path().join("workflows"));
    let mut run = sample_run("run-a", "pane-1", "2026-12-22T09:00:00Z");
    run.sequence.push(SequenceEvent {
        seq: 1,
        from: "user".into(),
        to: "manager".into(),
        kind: "user".into(),
        text: "hello".into(),
        at: "2026-12-22T09:01:00Z".into(),
    });
    store.save(&run).unwrap();

    let loaded = store.load("run-a").unwrap().unwrap();
    assert_eq!(loaded.sequence.len(), 1);
    assert_eq!(loaded.sequence[0].text, "hello");
    assert_eq!(store.find_by_manager_pane("pane-1").unwrap().run_id, "run-a");
    assert!(store.find_by_manager_pane("other").is_none());
}

#[test]
fn store_picks_most_recent_run_for_manager_pane() {
    let tmp = tempfile::tempdir().unwrap();
    let store = WorkflowStore::new_with_base(tmp.path().join("workflows"));
    store.save(&sample_run("run-old", "pane-1", "2026-12-22T09:00:00Z")).unwrap();
    store.save(&sample_run("run-new", "pane-1", "2026-12-22T10:00:00Z")).unwrap();
    assert_eq!(store.find_by_manager_pane("pane-1").unwrap().run_id, "run-new");
}

#[test]
fn rejects_unsafe_run_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let store = WorkflowStore::new_with_base(tmp.path().join("workflows"));
    assert!(store.load("../escape").is_err());
    assert!(store.save(&sample_run("../escape", "pane-1", "now")).is_err());
    assert!(store.delete("../escape").is_err());
}

#[test]
fn deletes_stored_run_and_reports_missing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = WorkflowStore::new_with_base(tmp.path().join("workflows"));
    store.save(&sample_run("run-a", "pane-1", "2026-12-22T09:00:00Z")).unwrap();

    assert!(store.delete("run-a").unwrap());
    assert!(store.load("run-a").unwrap().is_none());
    assert!(!store.delete("run-a").unwrap());
}

#[test]
fn layout_references_run_finds_bound_sequence_pane() {
    let layout = json!({
        "type": "split",
        "children": [
            { "type": "leaf", "kind": "terminal", "paneId": "pane-mgr" },
            {
                "type": "leaf",
                "kind": "plugin",
                "paneId": "pane-seq",
                "pluginId": "sequence-diagram",
                "plugin_options": { "run_id": "run-old" }
            }
        ]
    });
    assert!(layout_references_run(&layout, "run-old"));
    assert!(!layout_references_run(&layout, "run-new"));
}

#[test]
fn plugin_options_carry_run_and_manager_pane() {
    let options = plugin_options("run-1", "pane-mgr");
    assert_eq!(options["run_id"], "run-1");
    assert_eq!(options["manager_pane_id"], "pane-mgr");
}

#[test]
fn attach_reuses_only_an_empty_run() {
    let mut run = sample_run("run-a", "pane-1", "2026-12-22T09:00:00Z");
    assert!(can_reuse_attached_run(&run));

    run.sequence.push(SequenceEvent {
        seq: 1,
        from: "user".into(),
        to: "manager".into(),
        kind: "user".into(),
        text: "new task".into(),
        at: "2026-12-22T09:01:00Z".into(),
    });
    assert!(!can_reuse_attached_run(&run));
}

#[test]
fn sequence_pane_options_are_rebound_in_nested_layout() {
    let mut layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            { "type": "leaf", "kind": "terminal", "paneId": "pane-mgr" },
            {
                "type": "leaf",
                "kind": "plugin",
                "paneId": "pane-seq",
                "pluginId": "sequence-diagram",
                "plugin_options": { "run_id": "run-old", "manager_pane_id": "pane-mgr" }
            }
        ]
    });

    assert!(set_sequence_pane_options(&mut layout, "pane-seq", "run-new", "pane-mgr"));
    assert_eq!(layout["children"][1]["plugin_options"]["run_id"], "run-new");
    assert_eq!(layout["children"][1]["plugin_options"]["manager_pane_id"], "pane-mgr");
    assert!(!set_sequence_pane_options(&mut layout, "missing", "run-new", "pane-mgr"));
}

#[test]
fn sequence_actors_are_limited_to_user_manager_and_workers() {
    let mut run = sample_run("run-a", "pane-1", "2026-12-22T09:00:00Z");
    assert_eq!(unknown_actors(&run, "user", "manager"), Vec::<String>::new());
    assert_eq!(unknown_actors(&run, "manager", "w1"), vec!["w1"]);

    let mut worker = super::types::WorkerRef {
        id: "w1".into(),
        title: "agent-1".into(),
        pane_id: "pane-w1".into(),
        tab_id: "tab-w1".into(),
        agent: "claude".into(),
        state: "working".into(),
        brief: None,
        background: false,
        tab_open: None,
    };
    run.workers.push(worker.clone());
    assert_eq!(unknown_actors(&run, "manager", "w1"), Vec::<String>::new());
    assert_eq!(unknown_actors(&run, "backend", "ui"), vec!["backend", "ui"]);
    assert_eq!(valid_actor_ids(&run), vec!["user", "manager", "w1"]);

    worker.id = "w2".into();
    run.workers.push(worker);
    assert_eq!(unknown_actors(&run, "w2", "w1"), Vec::<String>::new());
}

#[test]
fn agent_from_explicit_argv_uses_program_stem() {
    assert_eq!(agent_from_argv(&["/Users/me/.npm-global/bin/claude".into()]), "claude");
    assert_eq!(agent_from_argv(&["C:\\Tools\\codex.exe".into()]), "codex");
    assert_eq!(agent_from_argv(&["".into()]), "custom");
}

#[test]
fn worker_argv_resolution_prefers_explicit_argv_and_derives_agent() {
    let argv = vec!["/Users/me/.npm-global/bin/claude".into(), "--model".into(), "x".into()];
    let (agent, resolved) = resolve_worker_argv(Some(argv.clone()), None, "unknown").unwrap();
    assert_eq!(agent, "claude");
    assert_eq!(resolved, argv);

    let (agent, resolved) = resolve_worker_argv(None, Some("codex"), "claude").unwrap();
    assert_eq!(agent, "codex");
    assert_eq!(resolved, vec!["codex"]);
}

#[test]
fn worker_argv_resolution_reports_missing_agent_and_bad_argv() {
    let error = resolve_worker_argv(None, None, "unknown").unwrap_err();
    assert_eq!(error.code(), "agent_required");

    let error = resolve_worker_argv(None, Some("custom"), "claude").unwrap_err();
    assert_eq!(error.code(), "unknown_agent");

    let error = resolve_worker_argv(Some(vec![" ".into()]), Some("claude"), "claude").unwrap_err();
    assert_eq!(error.code(), "argv_required");
}
