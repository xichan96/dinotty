//! Operations on the layout tree a tab keeps in `tab_layouts`.
//!
//! The tree is stored as JSON, so every function here takes and returns
//! `serde_json::Value`. The writers go through the typed [`PaneLayout`]: a
//! layout the parser can read is changed with the typed operations and written
//! back normalized, while one it cannot read keeps the behaviour of the JSON
//! functions at the bottom of this file. The readers stay on JSON because they
//! also have to serve layouts the parser cannot read.
//!
//! Writing back normalizes the tree: a leaf's `kind` is filled in, split
//! directions are stored as the axis, a split gets an `id` when it has none,
//! and ratios that do not fit the children are repaired. Fields a client sent
//! and the server does not interpret are passed through. `pane_layout_tests`
//! runs the typed operations against the JSON ones, so the two stay equivalent.

use serde_json::Value;

use super::pane_layout::{LeafPane, PaneLayout, SplitDirection};

/// Recursively check if a JSON layout tree contains a leaf with the given `pane_id`.
pub(crate) fn layout_has_pane(layout: &serde_json::Value, pane_id: &str) -> bool {
    if let Some(pid) = layout.get("paneId").and_then(|v| v.as_str()) {
        if pid == pane_id {
            return true;
        }
    }
    if let Some(children) = layout.get("children").and_then(|v| v.as_array()) {
        for child in children {
            if layout_has_pane(child, pane_id) {
                return true;
            }
        }
    }
    false
}

#[must_use]
pub fn collect_leaf_pane_ids(layout: &serde_json::Value) -> Vec<String> {
    let mut ids = Vec::new();
    collect_leaf_ids_recursive(layout, &mut ids);
    ids
}

/// Find and return a clone of the leaf node matching `pane_id`, preserving
/// all its original fields (kind, pluginId, path, url, title, etc.).
/// Used by move/extract handlers to relocate an existing leaf verbatim.
#[must_use]
pub fn extract_leaf_from_layout(
    node: &serde_json::Value,
    pane_id: &str,
) -> Option<serde_json::Value> {
    let node_type = node.get("type")?.as_str()?;
    match node_type {
        "leaf" => {
            if node.get("paneId")?.as_str()? == pane_id {
                Some(node.clone())
            } else {
                None
            }
        }
        "split" => {
            let children = node.get("children")?.as_array()?;
            children.iter().find_map(|c| extract_leaf_from_layout(c, pane_id))
        }
        _ => None,
    }
}

fn collect_leaf_ids_recursive(node: &serde_json::Value, ids: &mut Vec<String>) {
    if let Some(node_type) = node.get("type").and_then(|v| v.as_str()) {
        if node_type == "leaf" {
            if let Some(pane_id) = node.get("paneId").and_then(|v| v.as_str()) {
                ids.push(pane_id.to_string());
            }
        } else if node_type == "split" {
            if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
                for child in children {
                    collect_leaf_ids_recursive(child, ids);
                }
            }
        }
    }
}

/// Returns the kind of a leaf node, defaulting to `"terminal"` when absent
/// (for backward compatibility with layouts created before `kind` was introduced).
fn leaf_kind(node: &serde_json::Value) -> &str {
    node.get("kind").and_then(|v| v.as_str()).unwrap_or("terminal")
}

/// Collect `pane_ids` of leaves that require a PTY session (`kind=terminal` or absent).
/// Leaves with `kind=plugin|files|web` have no PTY and are excluded.
#[must_use]
pub fn collect_terminal_leaf_pane_ids(layout: &serde_json::Value) -> Vec<String> {
    let mut ids = Vec::new();
    collect_terminal_leaf_ids_recursive(layout, &mut ids);
    ids
}

fn collect_terminal_leaf_ids_recursive(node: &serde_json::Value, ids: &mut Vec<String>) {
    if let Some(node_type) = node.get("type").and_then(|v| v.as_str()) {
        if node_type == "leaf" {
            if leaf_kind(node) == "terminal" {
                if let Some(pane_id) = node.get("paneId").and_then(|v| v.as_str()) {
                    ids.push(pane_id.to_string());
                }
            }
        } else if node_type == "split" {
            if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
                for child in children {
                    collect_terminal_leaf_ids_recursive(child, ids);
                }
            }
        }
    }
}

/// Recursively ensure every leaf node carries a `kind` field. Leaves without
/// `kind` are tagged `"terminal"` (backward compatibility). Returns a new tree.
#[must_use]
pub fn ensure_leaf_kind(layout: serde_json::Value) -> serde_json::Value {
    match layout.get("type").and_then(|v| v.as_str()) {
        Some("leaf") => {
            if layout.get("kind").is_none() {
                let mut result = layout;
                if let Some(obj) = result.as_object_mut() {
                    obj.insert("kind".to_string(), serde_json::json!("terminal"));
                }
                result
            } else {
                layout
            }
        }
        Some("split") => {
            let mut result = layout;
            if let Some(children) = result.get_mut("children").and_then(|c| c.as_array_mut()) {
                let new_children: Vec<serde_json::Value> =
                    children.drain(..).map(ensure_leaf_kind).collect();
                *children = new_children;
            }
            result
        }
        _ => layout,
    }
}

pub fn first_leaf_id(node: &serde_json::Value) -> Option<String> {
    let node_type = node.get("type")?.as_str()?;
    match node_type {
        "leaf" => node.get("paneId")?.as_str().map(String::from),
        "split" => {
            let children = node.get("children")?.as_array()?;
            for child in children {
                if let Some(id) = first_leaf_id(child) {
                    return Some(id);
                }
            }
            None
        }
        _ => None,
    }
}

// ── writers ──────────────────────────────────────────────────────
//
// Each one parses the layout, changes the typed tree and serializes it again.
// A layout that does not parse (an unknown node type, a missing field, a pane
// id that repeats, more than one zoomed leaf) is left to the JSON functions
// further down, which accept anything.

/// Removes the leaf with `pane_id`. Returns `None` when nothing is left, and
/// the layout untouched when it never held the pane.
#[must_use]
pub fn remove_pane_from_layout(node: &Value, pane_id: &str) -> Option<Value> {
    match PaneLayout::from_raw(node.clone()) {
        Ok(layout) if !layout.has_pane(pane_id) => Some(node.clone()),
        Ok(layout) => layout.remove(pane_id).map(|rest| json_of(&rest)),
        Err(_) => legacy_remove_pane_from_layout(node, pane_id),
    }
}

/// Splits the target pane in two and adds a new terminal leaf after it. A
/// layout without the target comes back untouched. Returns `None` only if the
/// layout could not be read.
#[must_use]
pub fn insert_pane_into_layout(
    layout: &Value,
    target_pane_id: &str,
    direction: &str,
    new_pane_id: &str,
) -> Option<Value> {
    write_through(
        layout,
        |tree| {
            tree.insert_leaf(
                target_pane_id,
                SplitDirection::from_position(direction),
                LeafPane::new_terminal(new_pane_id, "Terminal", None),
            )
        },
        || legacy_insert_pane_into_layout(layout, target_pane_id, direction, new_pane_id),
    )
}

/// Like [`insert_pane_into_layout`], with a `title` and a `shell_type` for the
/// new leaf.
#[must_use]
pub fn insert_pane_into_layout_with_info(
    layout: &Value,
    target_pane_id: &str,
    direction: &str,
    new_pane_id: &str,
    title: &str,
    shell_type: &str,
) -> Option<Value> {
    write_through(
        layout,
        |tree| {
            tree.insert_leaf(
                target_pane_id,
                SplitDirection::from_position(direction),
                LeafPane::new_terminal(new_pane_id, title, Some(shell_type.to_owned())),
            )
        },
        || {
            legacy_insert_pane_into_layout_with_info(
                layout,
                target_pane_id,
                direction,
                new_pane_id,
                title,
                shell_type,
            )
        },
    )
}

/// Splits the target pane in two and puts `subtree` on the given side of it,
/// keeping the subtree's inner structure. `direction` says both which axis to
/// split along and, through `left` / `top`, which side the subtree goes on. A
/// layout without the target comes back untouched. Returns `None` only if
/// either tree could not be read.
#[must_use]
pub fn insert_subtree_into_layout(
    layout: &Value,
    target_pane_id: &str,
    direction: &str,
    subtree: Value,
) -> Option<Value> {
    let Some(mut tree) = PaneLayout::from_raw(layout.clone()).ok() else {
        return legacy_insert_subtree_into_layout(layout, target_pane_id, direction, subtree);
    };
    let Ok(subtree) = PaneLayout::from_raw(subtree.clone()) else {
        return legacy_insert_subtree_into_layout(layout, target_pane_id, direction, subtree);
    };
    if !tree.insert_subtree(
        target_pane_id,
        SplitDirection::from_position(direction),
        SplitDirection::side_for(direction),
        subtree,
    ) {
        return Some(layout.clone());
    }
    Some(json_of(&tree))
}

/// Applies `write` to the parsed tree and serializes the result, falling back
/// to the JSON implementation when the layout does not parse. When `write`
/// reports that it found nothing to change, the layout is returned as it came.
fn write_through(
    layout: &Value,
    write: impl FnOnce(&mut PaneLayout) -> bool,
    legacy: impl FnOnce() -> Option<Value>,
) -> Option<Value> {
    match PaneLayout::from_raw(layout.clone()) {
        Ok(mut tree) => {
            if !write(&mut tree) {
                return Some(layout.clone());
            }
            Some(json_of(&tree))
        }
        Err(_) => legacy(),
    }
}

fn json_of(layout: &PaneLayout) -> Value {
    serde_json::to_value(layout).unwrap_or(Value::Null)
}

// ── the JSON writers ─────────────────────────────────────────────
//
// Kept for layouts the parser cannot read, and as the reference the typed
// operations are checked against. They edit the JSON in place and never
// normalize it.

/// # Panics
/// May panic if the JSON tree structure is unexpectedly malformed.
#[must_use]
pub(super) fn legacy_remove_pane_from_layout(
    node: &serde_json::Value,
    pane_id: &str,
) -> Option<serde_json::Value> {
    let node_type = node.get("type")?.as_str()?;
    match node_type {
        "leaf" => {
            if node.get("paneId")?.as_str()? == pane_id {
                None
            } else {
                Some(node.clone())
            }
        }
        "split" => {
            let children = node.get("children")?.as_array()?;
            let new_children: Vec<serde_json::Value> = children
                .iter()
                .filter_map(|c| legacy_remove_pane_from_layout(c, pane_id))
                .collect();
            match new_children.len() {
                0 => None,
                _ if new_children.len() == children.len() => {
                    // Children count unchanged - but a child may have changed internally
                    // (e.g. a nested split collapsed). Always use the updated children.
                    let mut result = node.clone();
                    result["children"] = serde_json::Value::Array(new_children);
                    Some(result)
                }
                1 => {
                    // Single-child split is degenerate - collapse by returning the child directly
                    Some(
                        new_children
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| unreachable!("checked len == 1")),
                    )
                }
                _ => {
                    let mut result = node.clone();
                    result["children"] = serde_json::Value::Array(new_children);
                    // Rebalance ratios evenly
                    let n = result["children"]
                        .as_array()
                        .unwrap_or_else(|| unreachable!("just assigned as array"))
                        .len();
                    #[allow(clippy::cast_precision_loss)]
                    let ratio = 1.0 / f64::from(u32::try_from(n).unwrap_or(1));
                    result["ratios"] = serde_json::Value::Array(
                        (0..n).map(|_| serde_json::Value::from(ratio)).collect(),
                    );
                    Some(result)
                }
            }
        }
        _ => Some(node.clone()),
    }
}

/// Normalizes a split `direction` field to `"horizontal"` / `"vertical"`.
///
/// Frontend's `SplitContainer` and `SplitDivider` only handle these two values.
/// Legacy callers (cross-tab merge, non-terminal pane insertion) pass
/// `"left"` / `"right"` / `"top"` / `"bottom"` to express position; that
/// position is used to decide child ordering, but the stored `direction`
/// field must be the axis. This helper also tolerates `"horizontal"` /
/// `"vertical"` inputs so callers can pass either form.
fn normalize_split_direction(direction: &str) -> &'static str {
    match direction {
        "top" | "bottom" | "vertical" => "vertical",
        _ => "horizontal",
    }
}

/// Insert a new pane into the layout tree by splitting the target pane.
/// Returns the updated layout, or None if the target pane was not found.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub(super) fn legacy_insert_pane_into_layout(
    layout: &serde_json::Value,
    target_pane_id: &str,
    direction: &str,
    new_pane_id: &str,
) -> Option<serde_json::Value> {
    insert_pane_into_layout_inner(layout, target_pane_id, direction, new_pane_id, None, None)
}

/// Insert a subtree (split or leaf) into the layout by splitting the target
/// pane. The target leaf is wrapped in a new split node containing
/// `[subtree, target]` when `direction=left|top` (subtree first), or
/// `[target, subtree]` otherwise. The subtree's internal structure is
/// preserved as-is. Used for "drag whole tab as subtree" (mode A).
///
/// When the parent split has the same `direction` as the new split, the new
/// split's children are flattened into the parent (mirrors
/// `insert_pane_into_layout_inner` behavior).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub(super) fn legacy_insert_subtree_into_layout(
    layout: &serde_json::Value,
    target_pane_id: &str,
    direction: &str,
    subtree: serde_json::Value,
) -> Option<serde_json::Value> {
    let node_type = layout.get("type")?.as_str()?;
    match node_type {
        "leaf" => {
            let pane_id = layout.get("paneId")?.as_str()?;
            if pane_id == target_pane_id {
                let existing_leaf = layout.clone();
                let split_id = uuid::Uuid::new_v4().to_string();
                let (first, second) = match direction {
                    "left" | "top" => (subtree, existing_leaf),
                    _ => (existing_leaf, subtree),
                };
                Some(serde_json::json!({
                    "type": "split",
                    "id": split_id,
                    "direction": normalize_split_direction(direction),
                    "children": [first, second],
                    "ratios": [0.5, 0.5],
                }))
            } else {
                Some(layout.clone())
            }
        }
        "split" => {
            let parent_dir = layout.get("direction")?.as_str()?;
            let parent_dir_axis = normalize_split_direction(parent_dir);
            let children = layout.get("children")?.as_array()?;
            let mut new_children: Vec<serde_json::Value> = Vec::new();
            let mut found = false;
            for child in children {
                if let Some(updated) = legacy_insert_subtree_into_layout(
                    child,
                    target_pane_id,
                    direction,
                    subtree.clone(),
                ) {
                    let changed = found || updated != *child;
                    if changed {
                        found = true;
                    }
                    // Flatten: if the updated child became a split with the same
                    // direction as the parent, splice its children into the parent.
                    if changed
                        && updated.get("type").and_then(|t| t.as_str()) == Some("split")
                        && updated
                            .get("direction")
                            .and_then(|d| d.as_str())
                            .map(normalize_split_direction)
                            == Some(parent_dir_axis)
                    {
                        if let Some(inner_children) =
                            updated.get("children").and_then(|c| c.as_array())
                        {
                            new_children.extend(inner_children.iter().cloned());
                            continue;
                        }
                    }
                    new_children.push(updated);
                }
            }
            if !found {
                return Some(layout.clone());
            }
            let mut result = layout.clone();
            let n = new_children.len();
            let ratio = 1.0 / f64::from(u32::try_from(n).unwrap_or(1));
            for child in &mut new_children {
                if let Some(obj) = child.as_object_mut() {
                    obj.insert("ratio".to_string(), serde_json::json!(ratio));
                }
            }
            result["children"] = serde_json::Value::Array(new_children);
            let ratios: Vec<serde_json::Value> = (0..n).map(|_| serde_json::json!(ratio)).collect();
            result["ratios"] = serde_json::json!(ratios);
            Some(result)
        }
        _ => Some(layout.clone()),
    }
}

/// Like `insert_pane_into_layout` but allows specifying `title` and `shell_type` for the new leaf.
#[must_use]
pub(super) fn legacy_insert_pane_into_layout_with_info(
    layout: &serde_json::Value,
    target_pane_id: &str,
    direction: &str,
    new_pane_id: &str,
    title: &str,
    shell_type: &str,
) -> Option<serde_json::Value> {
    insert_pane_into_layout_inner(
        layout,
        target_pane_id,
        direction,
        new_pane_id,
        Some(title),
        Some(shell_type),
    )
}

fn insert_pane_into_layout_inner(
    layout: &serde_json::Value,
    target_pane_id: &str,
    direction: &str,
    new_pane_id: &str,
    title: Option<&str>,
    shell_type: Option<&str>,
) -> Option<serde_json::Value> {
    let node_type = layout.get("type")?.as_str()?;
    match node_type {
        "leaf" => {
            let pane_id = layout.get("paneId")?.as_str()?;
            if pane_id == target_pane_id {
                // Found the target - wrap in a new split node
                let mut new_leaf = serde_json::json!({
                    "type": "leaf",
                    "paneId": new_pane_id,
                    "title": title.unwrap_or("Terminal"),
                    "ratio": 1,
                    "zoomed": false,
                });
                if let Some(st) = shell_type {
                    new_leaf["shell_type"] = serde_json::json!(st);
                }
                let existing_leaf = layout.clone();
                let split_id = uuid::Uuid::new_v4().to_string();
                Some(serde_json::json!({
                    "type": "split",
                    "id": split_id,
                    "direction": direction,
                    "children": [existing_leaf, new_leaf],
                    "ratios": [0.5, 0.5],
                }))
            } else {
                Some(layout.clone())
            }
        }
        "split" => {
            let parent_dir = layout.get("direction")?.as_str()?;
            let parent_dir_axis = normalize_split_direction(parent_dir);
            let children = layout.get("children")?.as_array()?;
            let mut new_children: Vec<serde_json::Value> = Vec::new();
            let mut found = false;
            for child in children {
                if let Some(updated) = insert_pane_into_layout_inner(
                    child,
                    target_pane_id,
                    direction,
                    new_pane_id,
                    title,
                    shell_type,
                ) {
                    let changed = found || updated != *child;
                    if changed {
                        found = true;
                    }
                    // If the child became a split with the same direction, flatten it
                    // (insert its children as siblings instead of nesting)
                    if changed
                        && updated.get("type").and_then(|t| t.as_str()) == Some("split")
                        && updated
                            .get("direction")
                            .and_then(|d| d.as_str())
                            .map(normalize_split_direction)
                            == Some(parent_dir_axis)
                    {
                        if let Some(inner_children) =
                            updated.get("children").and_then(|c| c.as_array())
                        {
                            new_children.extend(inner_children.iter().cloned());
                            continue;
                        }
                    }
                    new_children.push(updated);
                }
            }
            if !found {
                return Some(layout.clone());
            }
            let mut result = layout.clone();
            // Redistribute ratios equally among all children after insertion
            let n = new_children.len();
            let ratio = 1.0 / f64::from(u32::try_from(n).unwrap_or(1));
            for child in &mut new_children {
                if let Some(obj) = child.as_object_mut() {
                    obj.insert("ratio".to_string(), serde_json::json!(ratio));
                }
            }
            result["children"] = serde_json::Value::Array(new_children);
            let ratios: Vec<serde_json::Value> = (0..n).map(|_| serde_json::json!(ratio)).collect();
            result["ratios"] = serde_json::json!(ratios);
            Some(result)
        }
        _ => Some(layout.clone()),
    }
}
