use super::*;

#[test]
fn viewer_summary_reads_the_delivery_payload() {
    let summary = viewer_summary(&serde_json::json!({
        "ok": true,
        "request_id": "req-1",
        "path": ".claude/artifacts/a.html",
        "delivered_clients": 2
    }));
    assert!(summary.contains("Opened .claude/artifacts/a.html"));
    assert!(summary.contains("request_id: req-1"));
    assert!(summary.contains("delivered_clients: 2"));
}

#[test]
fn sessions_summary_aligns_columns_and_handles_empty() {
    assert_eq!(
        sessions_summary(&serde_json::json!({ "sessions": [] }), None),
        "No active sessions."
    );
    let summary = sessions_summary(
        &serde_json::json!({
            "sessions": [{
                "pane_id": "p1",
                "tab_id": "t1",
                "status": "connected",
                "size": { "cols": 120, "rows": 40 },
                "cwd": "/tmp"
            }]
        }),
        None,
    );
    let lines: Vec<&str> = summary.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("PANE ID"));
    assert!(lines[1].starts_with("p1"));
    assert!(lines[1].contains("t1"));
    assert!(lines[1].contains("120x40"));
}

#[test]
fn sessions_summary_recovers_missing_tab_ids_from_tabs() {
    let sessions = serde_json::json!({
        "sessions": [
            { "pane_id": "p1", "tab_id": null, "status": "connected", "cwd": "/a" },
            // p2 is a nested leaf; only the tab's first leaf is top-level.
            { "pane_id": "p2", "tab_id": null, "status": "connected", "cwd": "/b" }
        ]
    });
    let tabs = serde_json::json!({
        "tabs": [{
            "tab_id": "tab-1",
            "pane_id": "p1",
            "layout": {
                "type": "split",
                "children": [
                    { "type": "leaf", "paneId": "p1" },
                    { "type": "leaf", "paneId": "p2" }
                ]
            }
        }]
    });

    let summary = sessions_summary(&sessions, Some(&tabs));
    let lines: Vec<&str> = summary.lines().collect();
    assert!(lines[1].contains("tab-1"), "first pane: {summary}");
    assert!(lines[2].contains("tab-1"), "nested pane: {summary}");
}

#[test]
fn sessions_summary_leaves_unknown_panes_with_an_empty_tab_id() {
    let sessions = serde_json::json!({
        "sessions": [{ "pane_id": "orphan", "tab_id": null, "status": "connected" }]
    });
    let summary = sessions_summary(&sessions, Some(&serde_json::json!({ "tabs": [] })));
    assert_eq!(summary.lines().count(), 2);
    assert!(!summary.contains("tab-1"));
}

#[test]
fn tabs_summary_handles_empty() {
    assert_eq!(tabs_summary(&serde_json::json!({ "tabs": [] })), "No open tabs.");
}

#[test]
fn tabs_summary_reads_titles_from_layout_children() {
    let summary = tabs_summary(&serde_json::json!({
        "tabs": [{
            "tab_id": "t1",
            "pane_id": "p1",
            "cwd": "/tmp",
            "layout": {
                "type": "split",
                "children": [
                    { "type": "leaf", "paneId": "p1", "title": "editor" },
                    {
                        "type": "split",
                        "children": [
                            { "type": "leaf", "paneId": "p2", "title": "shell" }
                        ]
                    }
                ]
            }
        }]
    }));

    let line = summary.lines().nth(1).unwrap();
    assert!(line.contains("t1"), "{summary}");
    assert!(line.contains("editor | shell"), "{summary}");
}

#[test]
fn tab_title_prefers_the_explicit_title_then_falls_back() {
    assert_eq!(
        tab_title(&serde_json::json!({
            "title": "renamed",
            "layout": { "title": "Combined", "children": [{ "title": "leaf" }] }
        })),
        "renamed"
    );
    assert_eq!(
        tab_title(&serde_json::json!({
            "layout": {
                "title": "Combined",
                "children": [{ "title": "leaf" }]
            }
        })),
        "Combined"
    );
    assert_eq!(
        tab_title(&serde_json::json!({ "layout": { "children": [{ "title": "leaf" }] } })),
        "leaf"
    );
    assert_eq!(tab_title(&serde_json::json!({ "title": "" })), "");
    assert_eq!(tab_title(&serde_json::json!({ "layout": {} })), "");
}

#[test]
fn input_summary_counts_characters() {
    assert_eq!(input_summary("p1", "ls\n"), "Sent 3 characters to p1.");
    assert_eq!(input_summary("p1", "x"), "Sent 1 character to p1.");
}

#[test]
fn tabs_create_payload_omits_empty_fields() {
    let payload = tabs_create_payload(None, None, &[], &[]).unwrap();
    assert_eq!(payload, serde_json::json!({}));
}

#[test]
fn tabs_create_payload_passes_argv_and_metadata() {
    let payload = tabs_create_payload(
        Some(std::path::Path::new("/tmp/ws")),
        Some("agent"),
        &[],
        &["claude".to_string(), "--model".to_string()],
    )
    .unwrap();
    assert_eq!(
        payload,
        serde_json::json!({
            "cwd": "/tmp/ws",
            "title": "agent",
            "argv": ["claude", "--model"]
        })
    );
}

// `--env` is rejected on non-POSIX platforms, so this path is Unix-only.
#[cfg(unix)]
#[test]
fn tabs_create_payload_prefixes_env_with_the_env_binary() {
    let payload = tabs_create_payload(
        None,
        None,
        &[("A".to_string(), "1".to_string())],
        &["claude".to_string()],
    )
    .unwrap();
    assert_eq!(payload, serde_json::json!({ "argv": ["/usr/bin/env", "A=1", "claude"] }));
}

#[test]
fn tabs_create_payload_rejects_env_without_argv() {
    let error =
        tabs_create_payload(None, None, &[("A".to_string(), "1".to_string())], &[]).unwrap_err();
    assert_eq!(error.code, "USAGE");
    assert!(error.message.contains("requires an argv"));
}

#[test]
fn created_tab_and_pane_summaries_read_the_payloads() {
    assert_eq!(
        created_tab_summary(&serde_json::json!({
            "tab_id": "t1", "pane_id": "p1", "cwd": "/tmp"
        })),
        "Created tab t1\npane_id: p1\ncwd: /tmp"
    );
    assert_eq!(
        created_pane_summary(&serde_json::json!({ "new_pane_id": "p2" }), "t1"),
        "Created pane p2 in tab t1."
    );
}

#[test]
fn workspace_list_summary_renders_entries() {
    let summary = workspace_list_summary(&serde_json::json!({
        "cwd": "/tmp",
        "path": "",
        "entries": [
            { "name": "src", "is_dir": true, "size": 0 },
            { "name": "a.rs", "is_dir": false, "size": 1536 },
            { "name": "link", "is_dir": true, "size": 0, "is_symlink": true, "is_cycle": true }
        ]
    }));
    let lines: Vec<&str> = summary.lines().collect();
    assert!(lines[0].starts_with("NAME"));
    assert!(lines[1].contains("src"));
    assert!(lines[1].contains("dir"));
    assert!(lines[2].contains("1.5 KiB"));
    assert!(lines[3].contains("link (cycle)"));
    assert_eq!(workspace_list_summary(&serde_json::json!({ "entries": [] })), "No entries.");
}

#[test]
fn workspace_git_status_summary_handles_repos_and_clean_trees() {
    assert_eq!(
        workspace_git_status_summary(&serde_json::json!({ "is_git_repo": false })),
        "Not a git repository."
    );
    assert_eq!(
        workspace_git_status_summary(&serde_json::json!({
            "is_git_repo": true, "files": []
        })),
        "Working tree clean."
    );
    let summary = workspace_git_status_summary(&serde_json::json!({
        "is_git_repo": true,
        "repo_root": "/repo",
        "head": "1234567890abcdef",
        "files": [
            { "path": "src/a.rs", "status": "modified", "additions": 3, "deletions": 1 },
            { "path": "logo.png", "status": "untracked", "binary": true }
        ],
        "summary": { "files": 2, "additions": 3, "deletions": 1, "counts_complete": true }
    }));
    assert!(summary.contains("repo: /repo (HEAD 12345678)"));
    assert!(summary.contains("modified"));
    assert!(summary.contains("+3 -1"));
    assert!(summary.contains("binary"));
    assert!(summary.contains("2 file(s), +3 -1"));
}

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
