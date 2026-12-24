use super::*;

#[test]
fn workspace_git_diff_summary_labels_sides_and_binary_files() {
    let summary = workspace_git_diff_summary(&serde_json::json!({
        "is_git_repo": true,
        "path": "a.txt",
        "base": "head",
        "original": "old\n",
        "modified": "new"
    }));
    assert!(summary.contains("path: a.txt"));
    assert!(summary.contains("--- original (HEAD) ---\nold"));
    assert!(summary.contains("--- modified (working tree) ---\nnew"));
    assert!(workspace_git_diff_summary(&serde_json::json!({
        "is_git_repo": true,
        "path": "a.png",
        "binary": true
    }))
    .contains("binary file"));
}

#[test]
fn signal_summary_mentions_worker_and_pane() {
    let with_worker = serde_json::json!({
        "ok": true, "changed": true,
        "signal": {"pane_id": "p1", "kind": "done", "worker_id": "w1"}
    });
    assert!(
        signal_summary(&with_worker).contains("worker")
            || signal_summary(&with_worker).contains("w1")
    );
    assert!(signal_summary(&with_worker).contains("p1"));
    let generic = serde_json::json!({"ok": true, "signal": {"pane_id": "p2", "kind": "blocked"}});
    assert!(signal_summary(&generic).contains("blocked"));
}
