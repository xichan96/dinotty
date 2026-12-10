use super::*;
use serde_json::json;

fn sample_layout() -> Value {
    json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {
                "type": "leaf",
                "kind": "terminal",
                "paneId": "orig-1",
                "title": "Terminal",
                "ratio": 0.5,
                "zoomed": true
            },
            {
                "type": "leaf",
                "kind": "plugin",
                "paneId": "orig-2",
                "title": "Git",
                "ratio": 0.5,
                "zoomed": false,
                "pluginId": "git-panel"
            }
        ],
        "ratios": [0.5, 0.5]
    })
}

fn make_overrides() -> std::collections::HashMap<String, PaneOverride> {
    let mut m = std::collections::HashMap::new();
    m.insert(
        "orig-1".to_string(),
        PaneOverride {
            cwd: Some("/tmp/work".into()),
            startup_command: Some("npm run dev".into()),
            title: Some("Dev".into()),
            ..Default::default()
        },
    );
    m.insert(
        "orig-2".to_string(),
        PaneOverride { plugin_options: Some(json!({ "repo": "/repo" })), ..Default::default() },
    );
    m
}

#[test]
fn extract_strips_zoomed_and_regen_pane_id() {
    let layout = sample_layout();
    let overrides = make_overrides();
    let out = extract_layout_for_template(&layout, &overrides);

    let leaves = out.get("children").unwrap().as_array().unwrap();
    let term = &leaves[0];
    assert_eq!(term.get("zoomed"), None, "zoomed should be stripped");
    assert_ne!(term.get("paneId").unwrap().as_str().unwrap(), "orig-1");
}

#[test]
fn extract_applies_terminal_overrides() {
    let layout = sample_layout();
    let overrides = make_overrides();
    let out = extract_layout_for_template(&layout, &overrides);

    let term = &out["children"][0];
    assert_eq!(term["cwd"].as_str().unwrap(), "/tmp/work");
    assert_eq!(term["startup_command"].as_str().unwrap(), "npm run dev");
    assert_eq!(term["title"].as_str().unwrap(), "Dev");
}

#[test]
fn extract_applies_plugin_overrides() {
    let layout = sample_layout();
    let overrides = make_overrides();
    let out = extract_layout_for_template(&layout, &overrides);

    let plug = &out["children"][1];
    assert_eq!(plug["plugin_options"]["repo"].as_str().unwrap(), "/repo");
    assert_eq!(plug["pluginId"].as_str().unwrap(), "git-panel");
}

#[test]
fn extract_without_overrides_still_regenerates_pane_ids() {
    let layout = sample_layout();
    let overrides = std::collections::HashMap::new();
    let out = extract_layout_for_template(&layout, &overrides);

    let leaves = out.get("children").unwrap().as_array().unwrap();
    assert_ne!(leaves[0].get("paneId").unwrap().as_str().unwrap(), "orig-1");
    assert_ne!(leaves[1].get("paneId").unwrap().as_str().unwrap(), "orig-2");
}

#[test]
fn validate_scope_rejects_workspace_without_id() {
    let res = validate_scope(TemplateScope::Workspace, &None);
    assert!(res.is_err());
    let res = validate_scope(TemplateScope::Workspace, &Some("".into()));
    assert!(res.is_err());
}

#[test]
fn validate_scope_accepts_global_without_id() {
    let res = validate_scope(TemplateScope::Global, &None);
    assert!(res.is_ok());
}
