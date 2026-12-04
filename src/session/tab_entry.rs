//! What the session manager keeps for one tab.
//!
//! A tab used to be a JSON object with `layout`, `active_pane_id` and `title`
//! keys, and every reader picked those keys out by name. This is the same data
//! with the names checked by the compiler. The layout is a
//! [`StoredTabLayout`], so a tree the parser cannot read is still kept verbatim
//! instead of being dropped.

use serde_json::{json, Map, Value};

use super::layout::{collect_leaf_pane_ids, first_leaf_id, layout_has_pane};
use super::pane_layout::StoredTabLayout;

const LAYOUT: &str = "layout";
const ACTIVE_PANE_ID: &str = "active_pane_id";
const TITLE: &str = "title";

/// One tab as the session manager stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct TabLayoutEntry {
    /// `None` when the tab was registered without a layout.
    pub layout: Option<StoredTabLayout>,
    /// The leaf the tab last focused.
    pub active_pane_id: Option<String>,
    /// A title set with `rename_tab`, when the client gave one.
    pub title: Option<String>,
    /// Any other key the entry carried, passed through untouched.
    extra: Map<String, Value>,
}

impl TabLayoutEntry {
    /// Reads the entry the way the JSON readers always did: a missing `layout`
    /// key is `None`, a `layout` that is not a tree is kept as it is, and a
    /// `active_pane_id` or `title` that is not a string counts as absent.
    /// Whatever else the object carried is passed through in `extra`.
    #[must_use]
    pub fn from_value(value: Value) -> Self {
        let Value::Object(mut object) = value else {
            return Self { layout: None, active_pane_id: None, title: None, extra: Map::new() };
        };
        Self {
            layout: object.remove(LAYOUT).map(StoredTabLayout::from_value),
            active_pane_id: object.remove(ACTIVE_PANE_ID).as_ref().and_then(string_of),
            title: object.remove(TITLE).as_ref().and_then(string_of),
            extra: object,
        }
    }

    /// The entry back as the JSON object it used to be. The layout comes back
    /// normalized when it could be parsed; see [`StoredTabLayout::to_value`].
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut out = self.extra.clone();
        if let Some(layout) = &self.layout {
            out.insert(LAYOUT.to_owned(), layout.to_value());
        }
        out.insert(ACTIVE_PANE_ID.to_owned(), json!(self.active_pane_id));
        if let Some(title) = &self.title {
            out.insert(TITLE.to_owned(), json!(title));
        }
        Value::Object(out)
    }

    /// The same tab with another layout and active pane. The title and every
    /// other key the entry carries stay as they are.
    #[must_use]
    pub fn with_layout(&self, layout: StoredTabLayout, active_pane_id: Option<String>) -> Self {
        Self { layout: Some(layout), active_pane_id, ..self.clone() }
    }

    /// The layout as JSON, or `None` when the tab has none.
    #[must_use]
    pub fn layout_json(&self) -> Option<Value> {
        self.layout.as_ref().map(StoredTabLayout::to_value)
    }

    /// The leaf `activate` should focus: the stored active pane when there is
    /// one, else the first leaf.
    #[must_use]
    pub fn focus_pane(&self) -> Option<String> {
        self.active_pane_id.clone().or_else(|| {
            self.layout.as_ref().map_or_else(
                || None,
                |layout| layout.read(|tree| tree.first_leaf_id().map(str::to_owned), first_leaf_id),
            )
        })
    }

    /// Every leaf's pane id in display order. Empty when there is no layout.
    #[must_use]
    pub fn leaf_ids(&self) -> Vec<String> {
        self.layout.as_ref().map_or_else(Vec::new, |layout| {
            layout.read(
                |tree| tree.leaves().into_iter().map(|leaf| leaf.pane_id.clone()).collect(),
                collect_leaf_pane_ids,
            )
        })
    }

    /// The leaves that own a PTY, in display order.
    #[must_use]
    pub fn terminal_leaf_ids(&self) -> Vec<String> {
        self.layout.as_ref().map_or_else(Vec::new, |layout| {
            layout.read(
                |tree| {
                    tree.terminal_leaves().into_iter().map(|leaf| leaf.pane_id.clone()).collect()
                },
                super::layout::collect_terminal_leaf_pane_ids,
            )
        })
    }

    /// Whether a leaf of this tab carries `pane_id`.
    #[must_use]
    pub fn has_pane(&self, pane_id: &str) -> bool {
        self.layout.as_ref().is_some_and(|layout| {
            layout.read(|tree| tree.has_pane(pane_id), |raw| layout_has_pane(raw, pane_id))
        })
    }
}

fn string_of(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(layout: Value) -> Value {
        json!({ "layout": layout, "active_pane_id": "p2" })
    }

    #[test]
    fn a_tab_without_a_layout_key_has_no_layout() {
        let bare = TabLayoutEntry::from_value(json!({ "active_pane_id": "p1" }));
        assert!(bare.layout.is_none());
        assert!(bare.layout_json().is_none());
        assert_eq!(bare.active_pane_id.as_deref(), Some("p1"));
        assert_eq!(bare.focus_pane().as_deref(), Some("p1"), "the active pane needs no layout");
        assert!(matches!(bare.leaf_ids().as_slice(), []));
        assert!(!bare.has_pane("p1"), "a pane is looked up in leaves, not in the active pane");

        let nothing = TabLayoutEntry::from_value(json!({ "active_pane_id": null }));
        assert_eq!(nothing.focus_pane(), None, "no active pane and no layout to fall back to");
    }

    #[test]
    fn the_active_pane_wins_over_the_first_leaf() {
        let typed = TabLayoutEntry::from_value(entry(json!({
            "type": "split", "id": "s", "direction": "horizontal",
            "children": [{"type": "leaf", "paneId": "p1"}, {"type": "leaf", "paneId": "p2"}],
            "ratios": [0.5, 0.5]
        })));
        assert_eq!(typed.focus_pane().as_deref(), Some("p2"));
        assert_eq!(typed.leaf_ids(), ["p1", "p2"]);
        assert!(typed.has_pane("p2"));
        assert!(!typed.has_pane("p9"));
    }

    /// An older client may leave `active_pane_id` out; the first leaf is used.
    #[test]
    fn without_an_active_pane_the_first_leaf_is_the_focus() {
        let typed = TabLayoutEntry::from_value(json!({
            "layout": {"type": "leaf", "paneId": "p1"}, "active_pane_id": null
        }));
        assert_eq!(typed.active_pane_id, None);
        assert_eq!(typed.focus_pane().as_deref(), Some("p1"));
    }

    /// A layout the parser cannot read still answers its leaves, off the JSON.
    #[test]
    fn an_unreadable_layout_is_still_searched() {
        let duplicated = json!({
            "type": "split", "direction": "horizontal",
            "children": [{"type": "leaf", "paneId": "p1"}, {"type": "leaf", "paneId": "p1"}],
            "ratios": [0.5, 0.5]
        });
        let typed = TabLayoutEntry::from_value(entry(duplicated));
        assert!(typed.layout.as_ref().is_some_and(|layout| layout.parsed().is_none()));
        assert_eq!(typed.leaf_ids(), ["p1", "p1"]);
        assert_eq!(typed.focus_pane().as_deref(), Some("p2"));
    }

    #[test]
    fn a_title_is_kept_and_a_missing_one_stays_absent() {
        let named = TabLayoutEntry::from_value(json!({ "layout": {}, "title": "build" }));
        assert_eq!(named.title.as_deref(), Some("build"));
        assert_eq!(named.to_value()["title"], "build");

        let nameless = TabLayoutEntry::from_value(json!({ "layout": {} }));
        assert_eq!(nameless.title, None);
        assert!(nameless.to_value().get("title").is_none());
    }

    /// Keys this type does not know about survive the round trip.
    #[test]
    fn unknown_keys_are_passed_through() {
        let raw = json!({ "layout": {"type": "leaf", "paneId": "p1"}, "future": [1, 2] });
        let round = TabLayoutEntry::from_value(raw).to_value();
        assert_eq!(round["future"], json!([1, 2]));
        assert_eq!(round["layout"]["paneId"], "p1");
    }

    /// Only terminal leaves own a PTY, so only they are restored or closed as
    /// sessions.
    #[test]
    fn terminal_leaves_leave_out_plugin_panes() {
        let typed = TabLayoutEntry::from_value(entry(json!({
            "type": "split", "id": "s", "direction": "vertical",
            "children": [
                {"type": "leaf", "paneId": "term"},
                {"type": "leaf", "kind": "plugin", "paneId": "plug", "pluginId": "monitor"}
            ],
            "ratios": [0.5, 0.5]
        })));
        assert_eq!(typed.terminal_leaf_ids(), ["term"]);
    }
}
