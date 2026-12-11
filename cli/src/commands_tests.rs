use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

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
fn approval_detection_matches_common_prompts() {
    assert!(looks_like_approval("Do you want to proceed?"));
    assert!(looks_like_approval("Allow this command?"));
    assert!(looks_like_approval("Would you like to run the following command?"));
    assert!(!looks_like_approval("✻ Thinking…"));
}

#[test]
fn approval_detection_ignores_scrolled_off_prompts() {
    let scrollback = format!("Do you want to proceed?\n{}", "working\n".repeat(40));
    assert!(!looks_like_approval(&scrollback));

    let at_bottom = format!("{}Do you want to proceed?", "working\n".repeat(40));
    assert!(looks_like_approval(&at_bottom));
}

#[test]
fn wait_tracker_change_needs_a_previous_sample() {
    let mut tracker = WaitTracker::new(vec![WaitUntil::Change], Duration::from_mins(15));
    let t0 = Instant::now();
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "a", t0 + Duration::from_secs(3)).is_none());
    let event = tracker.observe("p1", "b", t0 + Duration::from_secs(6)).unwrap();
    assert_eq!(event.reason, WaitReason::Change);
    assert_eq!(event.pane_id, "p1");
    assert_eq!(event.content, "b");
}

#[test]
fn wait_tracker_idle_requires_the_full_window_and_resets_on_change() {
    let mut tracker = WaitTracker::new(vec![WaitUntil::Idle], Duration::from_secs(60));
    let t0 = Instant::now();
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "a", t0 + Duration::from_secs(59)).is_none());
    let event = tracker.observe("p1", "a", t0 + Duration::from_secs(60)).unwrap();
    assert_eq!(event.reason, WaitReason::Idle);

    let mut tracker = WaitTracker::new(vec![WaitUntil::Idle], Duration::from_secs(60));
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "b", t0 + Duration::from_secs(30)).is_none());
    assert!(tracker.observe("p1", "b", t0 + Duration::from_secs(89)).is_none());
    assert_eq!(
        tracker.observe("p1", "b", t0 + Duration::from_secs(90)).unwrap().reason,
        WaitReason::Idle
    );
}

fn spawn_screen_server() -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let mut requests = 0_usize;
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut request = [0_u8; 2048];
                    let _ = stream.read(&mut request);
                    let content =
                        if requests == 0 { "thinking" } else { "Do you want to proceed?" };
                    requests += 1;
                    let body = serde_json::json!({ "content": content }).to_string();
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (format!("http://{address}"), stop, handle)
}

#[test]
fn wait_polls_the_screen_until_an_approval_appears() {
    let (base_url, stop, handle) = spawn_screen_server();
    let http = crate::api::HttpClient::connect(&crate::config::Config {
        base_url,
        pane_id: None,
        token: Some("test".into()),
    })
    .unwrap();

    let outcome = wait_for_event(
        &http,
        &["p1".to_string()],
        &[WaitUntil::Approval],
        Duration::from_secs(5),
        Duration::from_millis(20),
        Duration::from_mins(1),
    );

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();

    let WaitOutcome::Event(event) = outcome.unwrap() else {
        panic!("expected an approval event");
    };
    assert_eq!(event.pane_id, "p1");
    assert_eq!(event.reason, WaitReason::Approval);
}

#[test]
fn wait_tracker_approval_wins_on_the_first_sample() {
    let mut tracker = WaitTracker::new(
        vec![WaitUntil::Approval, WaitUntil::Change, WaitUntil::Idle],
        Duration::from_mins(15),
    );
    let event = tracker.observe("p1", "Do you want to proceed?", Instant::now()).unwrap();
    assert_eq!(event.reason, WaitReason::Approval);
}

#[test]
fn wait_summaries_and_json_are_stable() {
    let event = WaitEvent {
        pane_id: "p1".into(),
        reason: WaitReason::Approval,
        content: "Do you want to proceed?".into(),
    };
    assert_eq!(wait_event_summary(&event), "approval pane p1");
    assert_eq!(wait_event_json(&event)["reason"], "approval");
    assert_eq!(wait_timeout_summary(Duration::from_secs(5)), "timeout after 5s");
    assert_eq!(wait_timeout_json(Duration::from_secs(5))["reason"], "timeout");
}

#[test]
fn settings_value_walks_dot_paths_and_arrays() {
    let settings = serde_json::json!({
        "notification": {
            "enabled": true,
            "keyword_match": [{ "pattern": "error" }]
        }
    });
    assert_eq!(settings_value(&settings, ""), Some(&settings));
    assert_eq!(
        settings_value(&settings, "notification.enabled").and_then(serde_json::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        settings_value(&settings, "notification.keyword_match.0.pattern")
            .and_then(serde_json::Value::as_str),
        Some("error")
    );
    assert!(settings_value(&settings, "notification.missing").is_none());
    assert!(settings_value(&settings, "notification.keyword_match.nope").is_none());
}

#[test]
fn settings_set_value_updates_nested_values_and_reports_missing_paths() {
    let mut settings = serde_json::json!({
        "notification": { "enabled": true },
        "locale": "en",
        "hooks": [{ "enabled": true }]
    });
    settings_set_value(&mut settings, "notification.enabled", serde_json::json!(false)).unwrap();
    settings_set_value(&mut settings, "locale", serde_json::json!("de")).unwrap();
    settings_set_value(&mut settings, "hooks.0.enabled", serde_json::json!(false)).unwrap();
    assert_eq!(settings["notification"]["enabled"], serde_json::json!(false));
    assert_eq!(settings["locale"], serde_json::json!("de"));
    assert_eq!(settings["hooks"][0]["enabled"], serde_json::json!(false));

    let error = settings_set_value(&mut settings, "notification.missing", serde_json::json!(1))
        .unwrap_err();
    assert_eq!(error.code, "PATH_NOT_FOUND");
    assert!(settings_set_value(&mut settings, "hooks.1.enabled", serde_json::json!(true)).is_err());
}

#[test]
fn settings_merge_patch_merges_objects_and_deletes_nulls() {
    let mut settings = serde_json::json!({
        "a": 1,
        "notification": { "enabled": true, "idle_reminder": false },
        "hooks": [1, 2]
    });
    let patch = serde_json::json!({
        "notification": { "idle_reminder": true },
        "hooks": [3],
        "gone": null
    });
    merge_settings_patch(&mut settings, &patch);
    assert_eq!(
        settings,
        serde_json::json!({
            "a": 1,
            "notification": { "enabled": true, "idle_reminder": true },
            "hooks": [3]
        })
    );
}

#[test]
fn settings_prepare_put_marks_the_client_schema_version() {
    let mut settings = serde_json::json!({ "settings_version": 14 });
    prepare_settings_put(&mut settings);
    assert_eq!(settings["client_settings_version"], serde_json::json!(14));
}

#[test]
fn redact_settings_secrets_hides_ssh_and_tokens() {
    let mut settings = serde_json::json!({
        "ssh_profiles": [{
            "auth": { "type": "password", "password": "secret", "passphrase": "phrase" }
        }],
        "remote_servers": [{ "token": "server-secret", "has_token": true }],
        "nested": { "private_key": "key", "name": "keep" }
    });
    redact_settings_secrets(&mut settings);
    assert_eq!(settings["ssh_profiles"][0]["auth"]["password"], "<redacted>");
    assert_eq!(settings["ssh_profiles"][0]["auth"]["passphrase"], "<redacted>");
    assert_eq!(settings["remote_servers"][0]["token"], "<redacted>");
    assert_eq!(settings["nested"]["private_key"], "<redacted>");
    assert_eq!(settings["nested"]["name"], "keep");
}

#[test]
fn notify_payload_and_summary_are_stable() {
    let payload = notify_payload("Build done", Some("CI"), "success", Some("p1"));
    assert_eq!(
        payload,
        serde_json::json!({
            "body": "Build done",
            "title": "CI",
            "notification_type": "success",
            "pane_id": "p1"
        })
    );
    assert_eq!(
        notify_payload("hi", None, "info", None),
        serde_json::json!({ "body": "hi", "notification_type": "info" })
    );
    assert_eq!(notify_summary(&serde_json::json!({ "notif_id": "n1" })), "Notification sent.");
    assert_eq!(
        notify_summary(&serde_json::json!({ "status": "suppressed", "reason": "quiet_hours" })),
        "Notification suppressed: quiet_hours"
    );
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
