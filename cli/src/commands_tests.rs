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
