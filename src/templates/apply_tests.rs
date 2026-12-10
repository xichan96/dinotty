use super::*;
use crate::plugin::PluginManager;
use serde_json::json;

#[test]
fn collect_first_pane_id_returns_leftmost_leaf() {
    let layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "paneId": "a"},
            {"type": "split", "direction": "vertical", "children": [
                {"type": "leaf", "paneId": "b"},
                {"type": "leaf", "paneId": "c"},
            ]},
        ],
        "ratios": [0.5, 0.5]
    });
    assert_eq!(collect_first_pane_id(&layout).as_deref(), Some("a"));
}

#[test]
fn collect_first_pane_id_single_leaf() {
    let layout = json!({"type": "leaf", "paneId": "x"});
    assert_eq!(collect_first_pane_id(&layout).as_deref(), Some("x"));
}

#[test]
fn collect_first_pane_id_empty_tree() {
    let layout = json!({"type": "split", "direction": "horizontal", "children": []});
    assert!(collect_first_pane_id(&layout).is_none());
}

fn missing_custom_shell_preference() -> ShellPreference {
    let path = std::env::temp_dir()
        .join(format!("dinotty-missing-shell-{}", Uuid::new_v4()))
        .join("shell");
    ShellPreference::new("custom", Some(path.to_string_lossy().into_owned()), None)
}

#[tokio::test]
async fn non_terminal_layout_skips_invalid_shell_resolution() {
    let layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "kind": "plugin", "paneId": "a", "pluginId": "git"},
            {"type": "leaf", "kind": "web", "paneId": "b", "url": "http://localhost"}
        ]
    });
    let result = resolve_shell_for_layout(
        &ShellProbeService::default(),
        &missing_custom_shell_preference(),
        &layout,
    )
    .await
    .expect("non-terminal layouts must not require a shell");

    assert!(result.is_none());
}

#[tokio::test]
async fn terminal_layout_still_validates_shell_preference() {
    let layout = json!({"type": "leaf", "kind": "terminal", "paneId": "terminal"});
    let error = resolve_shell_for_layout(
        &ShellProbeService::default(),
        &missing_custom_shell_preference(),
        &layout,
    )
    .await
    .expect_err("terminal layouts must reject an unavailable shell");

    assert_eq!(error.code, "shell_unavailable");
}

fn fresh_plugin_manager() -> PluginManagerState {
    Arc::new(PluginManager::new("http://test".into(), "test".into()))
}

#[test]
fn prepare_plugin_leaf_marks_missing_plugin() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let mut layout = json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": "orig",
        "title": "Git",
        "pluginId": "missing-plugin"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    assert_eq!(created.len(), 0, "no PTY should be created for plugin leaf");
    assert_eq!(layout.get("load_error").and_then(|v| v.as_str()), Some("not_installed"));
    assert!(warnings.iter().any(|w| w.contains("missing-plugin")));
}

#[test]
fn prepare_files_leaf_downgrades_missing_path() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let missing_path = "/this/path/does/not/exist/anywhere";
    let mut layout = json!({
        "type": "leaf",
        "kind": "files",
        "paneId": "orig",
        "title": "Files",
        "path": missing_path
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    let new_path = layout.get("path").and_then(|v| v.as_str()).unwrap_or("");
    assert!(new_path != missing_path, "missing path should be downgraded");
    assert!(warnings.iter().any(|w| w.contains("not found")));
}

#[test]
fn prepare_web_leaf_just_assigns_new_pane_id() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let mut layout = json!({
        "type": "leaf",
        "kind": "web",
        "paneId": "orig",
        "title": "Preview",
        "url": "http://localhost:5173"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    assert_eq!(created.len(), 0, "web leaf should not create PTY");
    assert_eq!(warnings, [] as [String; 0]);
    assert_ne!(layout.get("paneId").and_then(|v| v.as_str()), Some("orig"));
    // url preserved
    assert_eq!(layout.get("url").and_then(|v| v.as_str()), Some("http://localhost:5173"));
}

#[test]
fn prepare_plugin_leaf_with_installed_plugin_no_warning() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let mut installed = HashSet::new();
    installed.insert("git-panel".to_string());

    let mut layout = json!({
        "type": "leaf",
        "kind": "plugin",
        "paneId": "orig",
        "title": "Git",
        "pluginId": "git-panel"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    assert_eq!(layout.get("load_error"), None, "no load_error for installed plugin");
    assert_eq!(warnings, [] as [String; 0]);
}

#[test]
fn prepare_layout_recurses_split_children() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let mut layout = json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "kind": "plugin", "paneId": "a", "title": "A", "pluginId": "x"},
            {"type": "leaf", "kind": "web", "paneId": "b", "title": "B", "url": "http://1"}
        ],
        "ratios": [0.5, 0.5]
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    let children = layout.get("children").unwrap().as_array().unwrap();
    assert_ne!(children[0].get("paneId").and_then(|v| v.as_str()), Some("a"));
    assert_ne!(children[1].get("paneId").and_then(|v| v.as_str()), Some("b"));
}

#[tokio::test]
async fn prepare_terminal_leaf_with_ssh_shell_type_downgrades_and_creates_pty() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let mut layout = json!({
        "type": "leaf",
        "kind": "terminal",
        "paneId": "orig",
        "title": "SSH",
        "shell_type": "ssh"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    // PTY created (with default local shell, not SSH).
    assert_eq!(created.len(), 1, "downgraded SSH pane still creates a local PTY");
    // shell_type removed so frontend doesn't try to render SSH chrome.
    assert_eq!(layout.get("shell_type"), None);
    // Warning surfaced to the user.
    assert!(warnings.iter().any(|w| w.contains("SSH pane downgraded")));

    // Cleanup spawned PTY so the test process can exit.
    for pane_id in &created {
        manager.kill_and_remove(pane_id);
    }
}

#[tokio::test]
async fn prepare_terminal_leaf_with_startup_command_collects_for_later_write() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    let mut layout = json!({
        "type": "leaf",
        "kind": "terminal",
        "paneId": "orig",
        "title": "Dev",
        "cwd": "/tmp",
        "startup_command": "echo hello"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        None,
    )
    .unwrap();

    assert_eq!(created.len(), 1);
    assert_eq!(startup.len(), 1);
    assert_eq!(startup[0].1, "echo hello");

    // Cleanup spawned PTY so the test process can exit.
    for pane_id in &created {
        manager.kill_and_remove(pane_id);
    }
}

#[tokio::test]
async fn prepare_terminal_leaf_uses_workspace_path_when_cwd_missing() {
    let manager = Arc::new(SessionManager::new());
    let plugins = fresh_plugin_manager();
    let installed = HashSet::<String>::new();
    // Use the temp directory as a guaranteed-existing workspace path.
    let workspace_path = std::env::temp_dir().to_string_lossy().into_owned();
    let workspace = workspace_mgmt::Workspace {
        id: "ws-test".into(),
        name: "Test".into(),
        path: workspace_path.clone(),
        order: 0,
        connection_id: None,
        abbr: None,
        color: None,
    };
    let mut layout = json!({
        "type": "leaf",
        "kind": "terminal",
        "paneId": "orig",
        "title": "Term"
    });
    let mut created = Vec::new();
    let mut startup = Vec::new();
    let mut warnings = Vec::new();

    prepare_layout(
        &mut layout,
        &manager,
        &plugins,
        "tab-1",
        &installed,
        &mut created,
        &mut startup,
        &mut warnings,
        Some(&workspace),
    )
    .unwrap();

    assert_eq!(created.len(), 1, "PTY should be created using workspace path");
    assert!(warnings.is_empty(), "no warnings when workspace path is valid");

    // Cleanup spawned PTY so the test process can exit.
    for pane_id in &created {
        manager.kill_and_remove(pane_id);
    }
}
