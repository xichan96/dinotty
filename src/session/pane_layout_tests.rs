//! Golden samples and differential tests for the typed layout tree.
//!
//! The typed operations in `pane_layout` exist to replace the JSON functions
//! in `layout` without changing what reaches clients. These tests hold the two
//! implementations side by side: for every sample and every operation the JSON
//! result and the typed result must agree, once the differences normalisation
//! is allowed to make are masked out by [`canonical`].
//!
//! The JSON writers in `layout` are no longer what callers get: those forward
//! to the typed operations. The JSON ones are kept as the reference these
//! tests check against, and `the_public_writers_agree_with_the_json_ones`
//! checks the forwarders themselves.

use serde_json::{json, Value};

use super::layout::{
    collect_leaf_pane_ids, collect_terminal_leaf_pane_ids, extract_leaf_from_layout, first_leaf_id,
    insert_pane_into_layout, insert_pane_into_layout_with_info, insert_subtree_into_layout,
    layout_has_pane, legacy_insert_pane_into_layout, legacy_insert_pane_into_layout_with_info,
    legacy_insert_subtree_into_layout, legacy_remove_pane_from_layout, remove_pane_from_layout,
};
use super::pane_layout::{
    InsertSide, LeafPane, PaneKind, PaneLayout, SplitDirection, StoredTabLayout, WireLayout,
};

const NEW_LEAF: &str = "new-pane";
const DIRECTIONS: [&str; 4] = ["left", "right", "top", "bottom"];

/// A layout from `testdata/layouts/`.
#[derive(Clone)]
struct Sample {
    name: &'static str,
    json: Value,
    /// Whether `PaneLayout::from_raw` accepts it.
    parsed: bool,
    /// Already normalized, so both implementations start from the same tree.
    /// A sample with repairable damage is round-tripped but left out of the
    /// operation matrix: normalisation would differ from the JSON functions
    /// before any operation runs.
    clean: bool,
}

fn sample(name: &'static str, text: &str, parsed: bool, clean: bool) -> Sample {
    Sample {
        name,
        json: serde_json::from_str(text).expect("golden sample is valid JSON"),
        parsed,
        clean,
    }
}

fn samples() -> Vec<Sample> {
    vec![
        sample("leaf_terminal", include_str!("testdata/layouts/leaf_terminal.json"), true, true),
        sample("leaf_plugin", include_str!("testdata/layouts/leaf_plugin.json"), true, true),
        sample("leaf_files", include_str!("testdata/layouts/leaf_files.json"), true, true),
        sample("leaf_web", include_str!("testdata/layouts/leaf_web.json"), true, true),
        sample("split_nested", include_str!("testdata/layouts/split_nested.json"), true, true),
        sample(
            "split_legacy_direction",
            include_str!("testdata/layouts/split_legacy_direction.json"),
            true,
            true,
        ),
        sample(
            "split_missing_id",
            include_str!("testdata/layouts/split_missing_id.json"),
            true,
            false,
        ),
        sample(
            "split_siblings_same_axis",
            include_str!("testdata/layouts/split_siblings_same_axis.json"),
            true,
            true,
        ),
        sample(
            "split_three_children",
            include_str!("testdata/layouts/split_three_children.json"),
            true,
            true,
        ),
        sample("unknown_kind", include_str!("testdata/layouts/unknown_kind.json"), true, true),
        sample(
            "unknown_node_type",
            include_str!("testdata/layouts/unknown_node_type.json"),
            false,
            false,
        ),
        sample(
            "template_extra_fields",
            include_str!("testdata/layouts/template_extra_fields.json"),
            true,
            true,
        ),
    ]
}

fn sample_named(name: &str) -> Sample {
    samples().into_iter().find(|s| s.name == name).expect("sample exists")
}

fn json_of(layout: &PaneLayout) -> Value {
    serde_json::to_value(layout).expect("a typed layout always serializes")
}

/// Optional fields that hand-written JSON writes as `null` and the typed form
/// leaves out.
const OMITTED_WHEN_EMPTY: &[&str] =
    &["kind", "id", "shell_type", "pluginId", "path", "url", "sourcePaneId", "cwd"];

/// Reduces a layout to the meaning both implementations must agree on.
///
/// Masked out, because normalisation is allowed to change them: a `kind` of
/// `terminal` (filled in), a split `id` (randomly assigned when missing), a
/// split `direction` (stored as the axis), `null` in an optional field
/// (omitted), `1` versus `1.0`, and the leaf defaults for `title`, `zoomed`
/// and `ratio`. Everything else has to match exactly.
fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let node_type = map.get("type").and_then(Value::as_str);
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                let masked = match (node_type, key.as_str(), value) {
                    (_, "kind", Value::String(kind)) if kind == "terminal" => true,
                    (Some("split"), "id", _) => true,
                    _ => false,
                };
                if masked {
                    continue;
                }
                if value.is_null() && OMITTED_WHEN_EMPTY.contains(&key.as_str()) {
                    continue;
                }
                if node_type == Some("split") && key == "direction" {
                    let axis = if matches!(value.as_str(), Some("top" | "bottom" | "vertical")) {
                        "vertical"
                    } else {
                        "horizontal"
                    };
                    out.insert(key.clone(), json!(axis));
                    continue;
                }
                out.insert(key.clone(), canonical(value));
            }
            if node_type == Some("leaf") {
                out.entry("title").or_insert_with(|| json!(""));
                out.entry("zoomed").or_insert_with(|| json!(false));
                out.entry("ratio").or_insert_with(|| json!(1.0));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Number(number) => number.as_f64().map_or_else(|| value.clone(), Value::from),
        other => other.clone(),
    }
}

/// Asserts that both implementations produced the same tree, printing both
/// when they did not.
fn assert_same(context: &str, from_json: Option<Value>, from_typed: Option<Value>) {
    let left = from_json.as_ref().map(canonical);
    let right = from_typed.as_ref().map(canonical);
    assert_eq!(left, right, "{context}\njson impl: {from_json:#?}\ntyped impl: {from_typed:#?}");
}

/// Every leaf of every clean sample, plus an id no sample contains.
fn targets() -> Vec<(Sample, String)> {
    let mut pairs = Vec::new();
    for sample in samples().into_iter().filter(|s| s.clean) {
        for pane_id in collect_leaf_pane_ids(&sample.json) {
            pairs.push((sample.clone(), pane_id));
        }
        pairs.push((sample, "missing".to_owned()));
    }
    pairs
}

/// Guards the corpus against quietly shrinking: every clean sample is in the
/// matrix, each of its leaves is a target, and each sample also gets a target
/// that is not in it. With four directions and two subtrees that is 31
/// removals, 31 extractions, 124 leaf insertions and 248 subtree insertions.
#[test]
fn the_matrix_covers_every_leaf_of_every_clean_sample() {
    let clean = samples().iter().filter(|s| s.clean).count();
    let leaves: usize =
        samples().iter().filter(|s| s.clean).map(|s| collect_leaf_pane_ids(&s.json).len()).sum();
    assert_eq!((clean, leaves), (10, 21));
    assert_eq!(targets().len(), leaves + clean);
}

fn parsed(sample: &Sample) -> PaneLayout {
    PaneLayout::from_raw(sample.json.clone())
        .unwrap_or_else(|e| panic!("{} parses: {e}", sample.name))
}

// ── round trip ───────────────────────────────────────────────────

/// A clean sample comes back with nothing but the masked fields changed. A
/// sample with repairable damage is supposed to change, and
/// `normalization_makes_exactly_the_documented_changes` says exactly how.
#[test]
fn clean_samples_round_trip_without_changing() {
    for sample in samples().into_iter().filter(|s| s.clean) {
        let round_tripped = json_of(&parsed(&sample));
        assert_eq!(canonical(&sample.json), canonical(&round_tripped), "{}", sample.name);
    }
}

#[test]
fn normalization_makes_exactly_the_documented_changes() {
    // A leaf without `kind` is tagged terminal and otherwise untouched.
    let terminal = parsed(&sample_named("leaf_terminal"));
    let PaneLayout::Leaf(leaf) = &terminal else { panic!("a leaf stays a leaf") };
    assert_eq!(leaf.kind, Some(PaneKind::Terminal));
    assert_eq!(leaf.cwd.as_deref(), Some("/home/me/project"));
    assert_eq!(leaf.shell_type.as_deref(), Some("zsh"));

    // Positional directions are stored as the axis.
    let legacy = json_of(&parsed(&sample_named("split_legacy_direction")));
    assert_eq!(legacy["direction"], "vertical");
    assert_eq!(legacy["children"][1]["direction"], "horizontal");

    // A missing split id and missing ratios are filled in, and the leaves
    // take the repaired share.
    let repaired = parsed(&sample_named("split_missing_id"));
    let PaneLayout::Split(split) = &repaired else { panic!("a split stays a split") };
    assert!(split.id.as_deref().is_some_and(|id| !id.is_empty()));
    assert_eq!(split.ratios, vec![0.5, 0.5]);
    assert!(split.children.iter().all(|child| matches!(child,
            PaneLayout::Leaf(leaf) if (leaf.ratio - 0.5).abs() < f64::EPSILON)));

    // An unknown kind is kept as-is and does not claim a PTY.
    let future = parsed(&sample_named("unknown_kind"));
    let PaneLayout::Leaf(leaf) = &future else { panic!("a leaf stays a leaf") };
    assert_eq!(leaf.kind, Some(PaneKind::Other("terminal-v2".to_owned())));
    assert!(matches!(future.terminal_leaves().as_slice(), []), "no leaf claims a PTY");
    assert_eq!(json_of(&future)["kind"], "terminal-v2");

    // Fields the server does not interpret survive on both node kinds.
    let extras = json_of(&parsed(&sample_named("template_extra_fields")));
    assert_eq!(extras["ratio"], 0.5, "a stray ratio on a split is kept");
    assert_eq!(extras["children"][0]["startup_command"], "claude --resume");
    assert_eq!(extras["children"][0]["load_error"], "plugin not installed");
    assert_eq!(extras["children"][1]["plugin_options"]["refresh_ms"], 1000);
}

#[test]
fn an_unknown_node_is_kept_verbatim_and_never_parsed() {
    let raw = sample_named("unknown_node_type").json;
    let stored = StoredTabLayout::from_value(raw.clone());
    assert!(stored.parsed().is_none());
    assert!(PaneLayout::from_raw(raw.clone()).is_err());
    assert_eq!(stored.to_value(), raw);
}

#[test]
fn a_wire_layout_sends_an_unparsable_tree_verbatim() {
    let raw = sample_named("unknown_node_type").json;
    let wire = WireLayout::from_value(raw.clone());
    assert!(wire.parsed().is_none());
    assert_eq!(serde_json::to_value(&wire).expect("serializable"), raw);
}

#[test]
fn a_wire_layout_sends_a_parsed_tree_normalized() {
    let wire = WireLayout::from_value(sample_named("split_legacy_direction").json);
    let value = serde_json::to_value(&wire).expect("serializable");
    assert_eq!(value["direction"], "vertical", "position becomes the axis");
    assert_eq!(value["children"][0]["kind"], "terminal", "legacy leaf gains its kind");
}

#[test]
fn a_legacy_leaf_gains_its_kind_on_the_wire() {
    let wire = WireLayout::from_value(serde_json::json!({
        "type": "leaf", "paneId": "p", "title": "t", "ratio": 1, "zoomed": false
    }));
    assert_eq!(serde_json::to_value(&wire).expect("serializable")["kind"], "terminal");
}

// ── differential: readers ────────────────────────────────────────

#[test]
fn typed_readers_match_the_json_readers() {
    for sample in samples().into_iter().filter(|s| s.parsed) {
        let layout = parsed(&sample);
        let leaves: Vec<String> =
            layout.leaves().into_iter().map(|leaf| leaf.pane_id.clone()).collect();
        assert_eq!(leaves, collect_leaf_pane_ids(&sample.json), "{}", sample.name);

        let terminals: Vec<String> =
            layout.terminal_leaves().into_iter().map(|leaf| leaf.pane_id.clone()).collect();
        assert_eq!(terminals, collect_terminal_leaf_pane_ids(&sample.json), "{}", sample.name);

        assert_eq!(
            layout.first_leaf_id(),
            first_leaf_id(&sample.json).as_deref(),
            "{}",
            sample.name
        );

        let missing = String::from("no-such-pane");
        for pane_id in leaves.iter().chain(std::iter::once(&missing)) {
            assert_eq!(
                layout.has_pane(pane_id),
                layout_has_pane(&sample.json, pane_id),
                "{}: {pane_id}",
                sample.name
            );
        }
    }
}

#[test]
fn typed_extract_matches_the_json_implementation() {
    for (sample, target) in targets() {
        let from_json = extract_leaf_from_layout(&sample.json, &target);
        let from_typed = parsed(&sample).extract_leaf(&target).map(|node| json_of(&node));
        assert_same(&format!("extract {target} from {}", sample.name), from_json, from_typed);
    }
}

/// The extracted node is what a move or extract handler inserts somewhere
/// else, so it has to carry the `type` tag a client dispatches on.
#[test]
fn an_extracted_leaf_is_a_whole_node() {
    let extracted =
        json_of(&parsed(&sample_named("leaf_plugin")).extract_leaf("pane-plugin").expect("found"));
    assert_eq!(extracted["type"], "leaf");
    assert_eq!(extracted["kind"], "plugin");
    assert_eq!(extracted["pluginId"], "monitor");
}

// ── differential: writers ────────────────────────────────────────

#[test]
fn typed_remove_matches_the_json_implementation() {
    for (sample, target) in targets() {
        let from_json = legacy_remove_pane_from_layout(&sample.json, &target);
        let from_typed = parsed(&sample).remove(&target).map(|layout| json_of(&layout));
        assert_same(&format!("remove {target} from {}", sample.name), from_json, from_typed);
    }
}

#[test]
fn typed_insert_leaf_matches_the_json_implementation() {
    for (sample, target) in targets() {
        for direction in DIRECTIONS {
            let from_json =
                legacy_insert_pane_into_layout(&sample.json, &target, direction, NEW_LEAF);
            let mut typed = parsed(&sample);
            typed.insert_leaf(
                &target,
                SplitDirection::from_position(direction),
                LeafPane::new_terminal(NEW_LEAF, "Terminal", None),
            );
            assert_same(
                &format!("insert a leaf {direction} of {target} in {}", sample.name),
                from_json,
                Some(json_of(&typed)),
            );
        }
    }
}

#[test]
fn typed_insert_subtree_matches_the_json_implementation() {
    let subtrees = [
        (
            "a split",
            json!({
                "type": "split",
                "id": "s-sub",
                "direction": "vertical",
                "children": [
                    {"type": "leaf", "paneId": "sub-x", "title": "x", "ratio": 0.5, "zoomed": false},
                    {"type": "leaf", "paneId": "sub-y", "title": "y", "ratio": 0.5, "zoomed": false}
                ],
                "ratios": [0.5, 0.5]
            }),
        ),
        (
            "a plugin leaf",
            json!({
                "type": "leaf",
                "kind": "plugin",
                "paneId": "sub-plugin",
                "title": "Plugin",
                "ratio": 1,
                "zoomed": false,
                "pluginId": "monitor"
            }),
        ),
    ];
    for (sample, target) in targets() {
        for direction in DIRECTIONS {
            for (what, subtree) in &subtrees {
                let from_json = legacy_insert_subtree_into_layout(
                    &sample.json,
                    &target,
                    direction,
                    subtree.clone(),
                );
                let mut typed = parsed(&sample);
                let inserted = PaneLayout::from_raw(subtree.clone()).expect("subtree parses");
                typed.insert_subtree(
                    &target,
                    SplitDirection::from_position(direction),
                    SplitDirection::side_for(direction),
                    inserted,
                );
                assert_same(
                    &format!("insert {what} {direction} of {target} in {}", sample.name),
                    from_json,
                    Some(json_of(&typed)),
                );
            }
        }
    }
}

// ── the forwarders callers actually use ──────────────────────────

/// The writers in `layout` hand back the typed tree, so over the same matrix
/// they may differ from the JSON ones by normalisation and by nothing else.
#[test]
fn the_public_writers_agree_with_the_json_ones() {
    let subtree = json!({
        "type": "split",
        "id": "s-sub",
        "direction": "vertical",
        "children": [
            {"type": "leaf", "paneId": "sub-x", "title": "x", "ratio": 0.5, "zoomed": false},
            {"type": "leaf", "paneId": "sub-y", "title": "y", "ratio": 0.5, "zoomed": false}
        ],
        "ratios": [0.5, 0.5]
    });
    for (sample, target) in targets() {
        let name = sample.name;
        assert_same(
            &format!("remove {target} from {name}"),
            legacy_remove_pane_from_layout(&sample.json, &target),
            remove_pane_from_layout(&sample.json, &target),
        );
        for direction in DIRECTIONS {
            assert_same(
                &format!("insert a leaf {direction} of {target} in {name}"),
                legacy_insert_pane_into_layout(&sample.json, &target, direction, NEW_LEAF),
                insert_pane_into_layout(&sample.json, &target, direction, NEW_LEAF),
            );
            assert_same(
                &format!("insert an ssh leaf {direction} of {target} in {name}"),
                legacy_insert_pane_into_layout_with_info(
                    &sample.json,
                    &target,
                    direction,
                    NEW_LEAF,
                    "dev box",
                    "ssh",
                ),
                insert_pane_into_layout_with_info(
                    &sample.json,
                    &target,
                    direction,
                    NEW_LEAF,
                    "dev box",
                    "ssh",
                ),
            );
            assert_same(
                &format!("insert a subtree {direction} of {target} in {name}"),
                legacy_insert_subtree_into_layout(
                    &sample.json,
                    &target,
                    direction,
                    subtree.clone(),
                ),
                insert_subtree_into_layout(&sample.json, &target, direction, subtree.clone()),
            );
        }
    }
}

/// A write that finds nothing to change gives the layout back byte for byte,
/// not normalized. `purge_pane_from_layouts_locked` decides whether a tab
/// changed by comparing what it stored with what a removal returns, so a
/// normalized no-op would make every untouched tab look changed: it would be
/// rewritten (losing its title) and broadcast to every client.
#[test]
fn a_write_that_changes_nothing_gives_the_layout_back_untouched() {
    let bare = json!({"type": "leaf", "paneId": "p1", "title": "zsh", "ratio": 1, "zoomed": false});
    let subtree =
        json!({"type": "leaf", "paneId": "sub", "title": "sub", "ratio": 1, "zoomed": false});

    assert_eq!(remove_pane_from_layout(&bare, "not-there"), Some(bare.clone()));
    assert_eq!(insert_pane_into_layout(&bare, "not-there", "right", "new"), Some(bare.clone()));
    assert_eq!(
        insert_pane_into_layout_with_info(&bare, "not-there", "right", "new", "t", "zsh"),
        Some(bare.clone())
    );
    assert_eq!(insert_subtree_into_layout(&bare, "not-there", "left", subtree), Some(bare.clone()));
    // The input really is unnormalized: no kind, and an integer ratio.
    assert!(bare.get("kind").is_none());
    assert!(bare["ratio"].is_u64());
}

/// A layout the parser refuses is changed exactly as it used to be: nothing
/// is normalized, and a tree the JSON writer passes through comes back as it
/// went in.
#[test]
fn an_unreadable_layout_keeps_the_json_behaviour() {
    let duplicated = json!({
        "type": "split",
        "id": "s",
        "direction": "left",
        "children": [{"type": "leaf", "paneId": "p1", "ratio": 1}, {"type": "leaf", "paneId": "p1", "ratio": 1}],
        "ratios": [0.5, 0.5]
    });
    assert!(PaneLayout::from_raw(duplicated.clone()).is_err(), "the parser refuses it");
    let removed = remove_pane_from_layout(&duplicated, "not-there").expect("a tree comes back");
    assert_eq!(removed, duplicated, "not even a missing kind or a positional direction is touched");

    let unknown = json!({"type": "grid", "cells": ["a", "b"]});
    let kept = insert_pane_into_layout(&unknown, "a", "right", "new").expect("a tree comes back");
    assert_eq!(kept, unknown);

    // A readable layout with a subtree that is not stays on the JSON path.
    let clean = sample_named("split_nested").json;
    let result = insert_subtree_into_layout(&clean, "p1", "right", unknown.clone())
        .expect("a tree comes back");
    assert_eq!(Some(result), legacy_insert_subtree_into_layout(&clean, "p1", "right", unknown));
}

// ── the behaviours both implementations keep ─────────────────────
//
// The JSON implementation had a few habits that look accidental. They are
// reproduced on purpose so that switching call sites changes nothing; each
// one is fixed separately, on its own, with a behaviour change in its own PR.

#[test]
fn remove_keeps_the_parent_ratios_when_a_nested_split_collapses() {
    // split_nested: the vertical split holds p2 and a horizontal split. Taking
    // p2 out leaves one child, so the vertical split collapses to it. The root
    // still has two children, so its ratios stay as they were.
    let removed = parsed(&sample_named("split_nested")).remove("p2").expect("the root survives");
    let PaneLayout::Split(root) = &removed else { panic!("the root stays a split") };
    assert_eq!(root.ratios, vec![0.25, 0.75]);
    let PaneLayout::Split(collapsed) = &root.children[1] else {
        panic!("collapsed to the inner split")
    };
    assert_eq!(collapsed.id.as_deref(), Some("s-inner-2"));
}

#[test]
fn remove_divides_the_ratios_evenly_but_leaves_each_leaf_ratio_alone() {
    // split_three_children: 0.5 / 0.2 / 0.3. Taking the middle leaf out halves
    // the split's ratios, while p1 and p3 keep the ratios they had.
    let removed =
        parsed(&sample_named("split_three_children")).remove("p2").expect("the root survives");
    let PaneLayout::Split(split) = &removed else { panic!("the root stays a split") };
    assert_eq!(split.ratios, vec![0.5, 0.5]);
    let ratios: Vec<f64> = split
        .children
        .iter()
        .map(|child| json_of(child)["ratio"].as_f64().expect("number"))
        .collect();
    assert_eq!(ratios, vec![0.5, 0.3]);
}

#[test]
fn insert_splices_untouched_same_axis_siblings_after_the_hit() {
    // split_siblings_same_axis: two horizontal splits inside a horizontal
    // root. Splitting p1 flattens the first nested split into the root, and
    // because the hit makes every later sibling count as changed, the second
    // nested split is flattened too although nothing in it moved.
    let mut typed = parsed(&sample_named("split_siblings_same_axis"));
    assert!(typed.insert_leaf(
        "p1",
        SplitDirection::Horizontal,
        LeafPane::new_terminal(NEW_LEAF, "Terminal", None)
    ));

    let leaves: Vec<&str> = typed.leaves().into_iter().map(|leaf| leaf.pane_id.as_str()).collect();
    assert_eq!(leaves, ["p1", NEW_LEAF, "p2", "p3", "p4"]);
    let PaneLayout::Split(root) = &typed else { panic!("the root stays a split") };
    assert_eq!(root.ratios, vec![0.2; 5]);
}

#[test]
fn a_missing_target_leaves_the_tree_as_it_was() {
    let before = parsed(&sample_named("split_nested"));
    let mut typed = before.clone();
    assert!(!typed.insert_leaf(
        "missing",
        SplitDirection::Vertical,
        LeafPane::new_terminal(NEW_LEAF, "Terminal", None)
    ));
    assert!(!typed.insert_subtree(
        "missing",
        SplitDirection::Vertical,
        InsertSide::Before,
        PaneLayout::Leaf(LeafPane::new_terminal("other", "x", None))
    ));
    assert_eq!(typed, before);
}

#[test]
fn the_new_split_of_an_insert_takes_the_position_word_as_its_axis() {
    let words = [
        ("left", SplitDirection::Horizontal, InsertSide::Before),
        ("right", SplitDirection::Horizontal, InsertSide::After),
        ("top", SplitDirection::Vertical, InsertSide::Before),
        ("bottom", SplitDirection::Vertical, InsertSide::After),
    ];
    for (word, axis, side) in words {
        assert_eq!(SplitDirection::from_position(word), axis, "{word}");
        assert_eq!(SplitDirection::side_for(word), side, "{word}");
    }
    assert_eq!(SplitDirection::from_position("sideways"), SplitDirection::Horizontal);

    // A bare leaf is split in two with even ratios, the existing leaf first.
    let mut typed = parsed(&sample_named("leaf_terminal"));
    typed.insert_subtree(
        "pane-terminal",
        SplitDirection::Vertical,
        InsertSide::Before,
        PaneLayout::Leaf(LeafPane::new_terminal("below", "y", None)),
    );
    let PaneLayout::Split(split) = typed else { panic!("split") };
    assert_eq!(split.direction, SplitDirection::Vertical);
    assert_eq!(split.ratios, vec![0.5, 0.5]);
    let order: Vec<&str> = split.children.iter().filter_map(PaneLayout::first_leaf_id).collect();
    assert_eq!(order, ["below", "pane-terminal"]);
}
