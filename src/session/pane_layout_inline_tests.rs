use super::*;
use serde_json::json;

#[test]
fn legacy_leaf_gets_terminal_kind() {
    let layout = PaneLayout::from_raw(json!({
        "type": "leaf",
        "paneId": "p1",
        "title": "Terminal",
    }))
    .unwrap();
    let PaneLayout::Leaf(leaf) = layout else { panic!("expected leaf") };
    assert_eq!(leaf.kind, Some(PaneKind::Terminal));
    assert_eq!(leaf.ratio, 1.0);
}

#[test]
fn legacy_direction_values_normalize() {
    for (raw, expected) in [
        ("left", SplitDirection::Horizontal),
        ("right", SplitDirection::Horizontal),
        ("top", SplitDirection::Vertical),
        ("bottom", SplitDirection::Vertical),
        ("vertical", SplitDirection::Vertical),
    ] {
        let layout = PaneLayout::from_raw(json!({
            "type": "split",
            "direction": raw,
            "children": [{"type": "leaf", "paneId": "p1"}],
            "ratios": [1.0],
        }))
        .unwrap();
        let PaneLayout::Split(split) = layout else { panic!("expected split") };
        assert_eq!(split.direction, expected, "direction {raw}");
        assert!(split.id.is_some(), "split id should be assigned");
    }
}

#[test]
fn unknown_node_is_preserved_unparsed() {
    let raw = json!({"type": "grid", "cells": []});
    let stored = StoredTabLayout::from_value(raw.clone());
    assert!(stored.parsed().is_none());
    assert!(stored.error().is_some());
    assert_eq!(stored.to_value(), raw);
}

#[test]
fn duplicate_pane_id_is_rejected() {
    let err = PaneLayout::from_raw(json!({
        "type": "split",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "paneId": "p1"},
            {"type": "leaf", "paneId": "p1"}
        ],
        "ratios": [0.5, 0.5],
    }))
    .unwrap_err();
    assert!(matches!(err, LayoutError::DuplicatePaneId(_)));
}

/// The shape the frontend sends for a real tab: a legacy terminal leaf
/// with no `kind`, integer ratios, a web leaf carrying its source pane, a
/// plugin leaf with template fields the server does not interpret, and a
/// legacy `left` direction. None of these may be rejected at the write
/// entry points.
#[test]
fn frontend_layout_shapes_pass_input_validation() {
    let frontend = json!({
        "type": "split",
        "id": "s-1",
        "direction": "horizontal",
        "children": [
            {"type": "leaf", "paneId": "p1", "title": "zsh", "shell_type": "zsh",
             "ratio": 1, "zoomed": false, "cwd": "/tmp"},
            {"type": "split",
             "id": "s-2",
             "direction": "left",
             "children": [
                 {"type": "leaf", "kind": "web", "paneId": "leaf-1", "title": "Preview",
                  "url": "http://localhost:5173", "sourcePaneId": "p1", "ratio": 0.5,
                  "zoomed": false},
                 {"type": "leaf", "kind": "plugin", "paneId": "p-2", "title": "Plugin",
                  "pluginId": "monitor", "ratio": 0.5, "zoomed": false,
                  "startup_command": "htop", "plugin_options": {"theme": "dark"},
                  "load_error": null}
             ],
             "ratios": [1, 1]},
            {"type": "leaf", "paneId": "p3", "ratio": 0.5, "zoomed": true}
        ],
        "ratios": [0.34, 0.33, 0.33]
    });
    PaneLayout::validate_input(&frontend).expect("a frontend layout is accepted");

    // A bare leaf is a valid root: it is what a new tab starts as.
    PaneLayout::validate_input(&json!({"type": "leaf", "paneId": "p9"}))
        .expect("a bare leaf is accepted");
}

/// Repairable damage is not a reason to reject: normalization runs before
/// the invariant checks, so a ratio/children mismatch or a non-positive
/// ratio passes instead of being treated as malformed.
#[test]
fn repairable_layouts_pass_input_validation() {
    PaneLayout::validate_input(&json!({
        "type": "split",
        "children": [{"type": "leaf", "paneId": "a", "ratio": 0}],
        "direction": "horizontal"
    }))
    .expect("missing ratios and a zero leaf ratio are repaired");
}

#[test]
fn malformed_layouts_fail_input_validation() {
    let cases: [(&str, serde_json::Value); 6] = [
        ("unknown node", json!({"type": "grid", "cells": []})),
        ("not an object", json!("leaf")),
        ("leaf without pane id", json!({"type": "leaf", "title": "x"})),
        (
            "split without direction",
            json!({"type": "split", "children": [{"type": "leaf", "paneId": "a"}]}),
        ),
        (
            "empty split",
            json!({"type": "split", "direction": "horizontal", "children": [], "ratios": []}),
        ),
        (
            "two zoomed leaves",
            json!({"type": "split", "direction": "vertical", "children": [
                {"type": "leaf", "paneId": "a", "zoomed": true},
                {"type": "leaf", "paneId": "b", "zoomed": true}
            ], "ratios": [0.5, 0.5]}),
        ),
    ];
    for (name, layout) in cases {
        let err = PaneLayout::validate_input(&layout).unwrap_err().to_string();
        assert!(!err.is_empty(), "{name}");
    }
}
