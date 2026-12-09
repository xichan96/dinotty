//! Typed pane layout: the single Rust representation of the frontend's
//! `PaneLayout` tree.
//!
//! The wire shape is unchanged from the historical untyped JSON: leaves are
//! `{"type":"leaf",...}`, splits are `{"type":"split",...}`. Parsing accepts
//! legacy forms (missing `kind`, `direction` values `left/right/top/bottom`,
//! missing split ids or ratios) and normalizes them in place. Unknown node
//! types or invalid trees are kept as [`StoredTabLayout::Unparsed`] so a write
//! never drops data it did not understand.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::layout::remove_pane_from_layout;

/// Leaf payload kind. `Terminal` is the historical default when `kind` is
/// absent; `Other` preserves forward-compatible kinds we do not understand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Terminal,
    Plugin,
    Files,
    Web,
    Other(String),
}

impl PaneKind {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Terminal => "terminal",
            Self::Plugin => "plugin",
            Self::Files => "files",
            Self::Web => "web",
            Self::Other(raw) => raw,
        }
    }

    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Terminal)
    }
}

impl Serialize for PaneKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PaneKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "terminal" => Self::Terminal,
            "plugin" => Self::Plugin,
            "files" => Self::Files,
            "web" => Self::Web,
            other => Self::Other(other.to_owned()),
        })
    }
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaneLayout {
    Leaf(LeafPane),
    Split(SplitPane),
}

fn unit_ratio() -> f64 {
    1.0
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LeafPane {
    /// Defaults to terminal on read and is always `Some` after normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional, type = "string"))]
    pub kind: Option<PaneKind>,

    #[serde(rename = "paneId")]
    pub pane_id: String,

    #[serde(default)]
    pub title: String,

    /// `"ssh"` or a local shell name. Wire uses `snake_case` here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub shell_type: Option<String>,

    #[serde(default = "unit_ratio")]
    pub ratio: f64,

    #[serde(default)]
    pub zoomed: bool,

    #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional, rename = "pluginId"))]
    pub plugin_id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub path: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub url: Option<String>,

    #[serde(rename = "sourcePaneId", default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional, rename = "sourcePaneId"))]
    pub source_pane_id: Option<String>,

    /// Injected by the server when writing a snapshot (live session cwd).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub cwd: Option<String>,

    /// Template fields and future client decorations we do not interpret.
    #[serde(flatten)]
    #[cfg_attr(feature = "typegen", ts(skip))]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

impl<'de> Deserialize<'de> for SplitDirection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "vertical" | "top" | "bottom" => Self::Vertical,
            // Matches the frontend's normalizeDirection: unknown values fall
            // back to horizontal rather than failing the whole layout.
            _ => Self::Horizontal,
        })
    }
}

#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export, export_to = "../frontend/src/types/generated/"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitPane {
    /// Legacy splits may have no id; normalization assigns one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub id: Option<String>,

    pub direction: SplitDirection,

    pub children: Vec<PaneLayout>,

    /// Legacy splits may omit ratios or have a mismatched length.
    #[serde(default)]
    pub ratios: Vec<f64>,

    #[serde(flatten)]
    #[cfg_attr(feature = "typegen", ts(skip))]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutError {
    Parse(String),
    UnsupportedNode { node_type: Option<String> },
    EmptyRoot,
    DuplicatePaneId(String),
    InvalidRatio,
    MultipleZoomed,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(message) => write!(f, "layout parse failed: {message}"),
            Self::UnsupportedNode { node_type } => {
                write!(f, "unsupported layout node type: {node_type:?}")
            }
            Self::EmptyRoot => f.write_str("layout split has no children"),
            Self::DuplicatePaneId(id) => write!(f, "duplicate pane id: {id}"),
            Self::InvalidRatio => f.write_str("layout ratios do not match children"),
            Self::MultipleZoomed => f.write_str("more than one leaf is zoomed"),
        }
    }
}

impl std::error::Error for LayoutError {}

impl PaneLayout {
    /// Parse and normalize a raw layout. Every snapshot/REST/WS read should go
    /// through this entry point.
    ///
    /// # Errors
    /// Returns [`LayoutError`] when the JSON does not match the layout shape or
    /// the normalized tree violates an invariant (duplicate pane ids, empty
    /// split, ratio mismatch, multiple zoomed leaves).
    pub fn from_raw(raw: serde_json::Value) -> Result<Self, LayoutError> {
        let mut layout: Self =
            serde_json::from_value(raw).map_err(|e| LayoutError::Parse(e.to_string()))?;
        layout.normalize();
        layout.validate()?;
        Ok(layout)
    }

    /// Checks a layout that arrived from a client before it is stored or
    /// broadcast. The caller keeps storing the client's own JSON; this only
    /// answers whether the typed parser would accept it, so legacy shapes
    /// (no `kind`, `left`/`top` directions, missing ratios) still pass.
    ///
    /// # Errors
    /// Returns [`LayoutError`] for the same conditions as [`Self::from_raw`].
    pub fn validate_input(layout: &serde_json::Value) -> Result<(), LayoutError> {
        Self::from_raw(layout.clone()).map(drop)
    }

    /// Idempotent repair: fill kind, split ids, valid ratios, and at most one zoom.
    #[expect(
        clippy::cast_precision_loss,
        reason = "layout child counts are small, UI-bounded values"
    )]
    pub fn normalize(&mut self) {
        match self {
            Self::Leaf(leaf) => {
                if leaf.kind.is_none() {
                    leaf.kind = Some(PaneKind::Terminal);
                }
                if !leaf.ratio.is_finite() || leaf.ratio <= 0.0 {
                    leaf.ratio = 1.0;
                }
            }
            Self::Split(split) => {
                if split.id.as_deref().is_none_or(str::is_empty) {
                    split.id = Some(uuid::Uuid::new_v4().to_string());
                }
                for child in &mut split.children {
                    child.normalize();
                }
                let repaired = split.ratios.len() != split.children.len()
                    || split.ratios.iter().any(|r| !r.is_finite() || *r <= 0.0);
                if repaired {
                    let ratio = 1.0 / split.children.len() as f64;
                    split.ratios = vec![ratio; split.children.len()];
                    for child in &mut split.children {
                        if let Self::Leaf(leaf) = child {
                            leaf.ratio = ratio;
                        }
                    }
                }
            }
        }
    }

    /// Structural checks. Callers decide whether to reject (new writes) or
    /// keep the raw JSON (legacy snapshots).
    ///
    /// # Errors
    /// Returns [`LayoutError`] for duplicate pane ids, empty splits, or a
    /// ratio/children length mismatch.
    pub fn validate(&self) -> Result<(), LayoutError> {
        let mut pane_ids = HashSet::new();
        let mut zoomed = 0_usize;
        self.walk(&mut |node| {
            match node {
                Self::Leaf(leaf) => {
                    if !pane_ids.insert(leaf.pane_id.clone()) {
                        return Err(LayoutError::DuplicatePaneId(leaf.pane_id.clone()));
                    }
                    if leaf.zoomed {
                        zoomed += 1;
                    }
                }
                Self::Split(split) => {
                    if split.children.is_empty() {
                        return Err(LayoutError::EmptyRoot);
                    }
                    if split.ratios.len() != split.children.len() {
                        return Err(LayoutError::InvalidRatio);
                    }
                }
            }
            Ok(())
        })?;
        if zoomed > 1 {
            return Err(LayoutError::MultipleZoomed);
        }
        Ok(())
    }

    /// Depth-first walk; the callback can stop the traversal with an error.
    ///
    /// # Errors
    /// Returns the first error produced by `f`.
    pub fn walk<'a>(
        &'a self,
        f: &mut impl FnMut(&'a Self) -> Result<(), LayoutError>,
    ) -> Result<(), LayoutError> {
        f(self)?;
        if let Self::Split(split) = self {
            for child in &split.children {
                child.walk(f)?;
            }
        }
        Ok(())
    }

    /// Every leaf in display order.
    #[must_use]
    pub fn leaves(&self) -> Vec<&LeafPane> {
        let mut out = Vec::new();
        self.collect_leaves(&mut out);
        out
    }

    fn collect_leaves<'a>(&'a self, out: &mut Vec<&'a LeafPane>) {
        match self {
            Self::Leaf(leaf) => out.push(leaf),
            Self::Split(split) => split.children.iter().for_each(|child| child.collect_leaves(out)),
        }
    }

    /// The leaves that own a PTY: `kind` is `terminal` or absent.
    #[must_use]
    pub fn terminal_leaves(&self) -> Vec<&LeafPane> {
        self.leaves().into_iter().filter(|leaf| leaf.is_terminal()).collect()
    }

    /// The first leaf's pane id in display order.
    #[must_use]
    pub fn first_leaf_id(&self) -> Option<&str> {
        match self {
            Self::Leaf(leaf) => Some(&leaf.pane_id),
            Self::Split(split) => split.children.iter().find_map(Self::first_leaf_id),
        }
    }

    /// Whether any leaf carries `pane_id`. A split never has one of its own,
    /// but a stray `paneId` kept in its passthrough fields still counts, as it
    /// did when the tree was plain JSON.
    #[must_use]
    pub fn has_pane(&self, pane_id: &str) -> bool {
        match self {
            Self::Leaf(leaf) => leaf.pane_id == pane_id,
            Self::Split(split) => {
                split.extra.get("paneId").and_then(serde_json::Value::as_str) == Some(pane_id)
                    || split.children.iter().any(|child| child.has_pane(pane_id))
            }
        }
    }

    /// The leaf with `pane_id`, if present.
    #[must_use]
    pub fn find_leaf(&self, pane_id: &str) -> Option<&LeafPane> {
        self.leaves().into_iter().find(|leaf| leaf.pane_id == pane_id)
    }

    /// A copy of the leaf with `pane_id`, as a whole node so that it can be
    /// inserted somewhere else. It is a [`PaneLayout`] and not a bare
    /// [`LeafPane`] because the `type` tag lives on this enum: serializing the
    /// struct on its own would produce a node no client can recognise.
    #[must_use]
    pub fn extract_leaf(&self, pane_id: &str) -> Option<Self> {
        self.find_leaf(pane_id).cloned().map(Self::Leaf)
    }

    /// Removes `pane_id` from this subtree. Returns `None` when nothing is
    /// left, which happens when the removed leaf was the whole tree.
    ///
    /// A split left with one child collapses to that child. A split that keeps
    /// at least two children has its `ratios` divided evenly, but the leaves'
    /// own `ratio` fields are not updated; and when a nested split collapses,
    /// the parent's child count does not change, so its `ratios` are kept.
    /// Both match the JSON implementation this replaces.
    #[must_use]
    pub fn remove(self, pane_id: &str) -> Option<Self> {
        match self {
            Self::Leaf(leaf) => (leaf.pane_id != pane_id).then_some(Self::Leaf(leaf)),
            Self::Split(split) => {
                let previous_len = split.children.len();
                let children: Vec<Self> =
                    split.children.into_iter().filter_map(|child| child.remove(pane_id)).collect();
                let len = children.len();
                match len {
                    0 => None,
                    // Same count: a nested split may have collapsed, so the
                    // children are replaced but the ratios are kept.
                    len if len == previous_len => {
                        Some(Self::Split(SplitPane { children, ..split }))
                    }
                    // A single child is a degenerate split: collapse to it.
                    1 => children.into_iter().next(),
                    _ => {
                        let ratio = equal_ratio(len);
                        Some(Self::Split(SplitPane { children, ratios: vec![ratio; len], ..split }))
                    }
                }
            }
        }
    }

    /// Splits the target leaf in two and puts `new_leaf` after it, returning
    /// whether the target was found. An absent target leaves the tree as it
    /// was, which is also what the JSON implementation did.
    pub fn insert_leaf(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        new_leaf: LeafPane,
    ) -> bool {
        self.insert(target_pane_id, direction, InsertSide::After, Self::Leaf(new_leaf))
    }

    /// Splits the target leaf in two and puts `subtree` on the given side of
    /// it, keeping the subtree's inner structure. Returns whether the target
    /// was found; an absent target leaves the tree as it was.
    pub fn insert_subtree(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        side: InsertSide,
        subtree: Self,
    ) -> bool {
        self.insert(target_pane_id, direction, side, subtree)
    }

    fn insert(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        side: InsertSide,
        node: Self,
    ) -> bool {
        match self {
            Self::Leaf(leaf) => {
                if leaf.pane_id != target_pane_id {
                    return false;
                }
                let existing = Self::Leaf(leaf.clone());
                let (first, second) = match side {
                    InsertSide::Before => (node, existing),
                    InsertSide::After => (existing, node),
                };
                *self = Self::Split(SplitPane::pair(direction, first, second));
                true
            }
            Self::Split(split) => split.insert_descendant(target_pane_id, direction, side, &node),
        }
    }

    /// Writes the share of the parent that a child takes up. The JSON
    /// implementation set a `ratio` key on every child, split or leaf; a
    /// split's copy lands in its passthrough fields.
    fn set_ratio_field(&mut self, ratio: f64) {
        match self {
            Self::Leaf(leaf) => leaf.ratio = ratio,
            Self::Split(split) => {
                split.extra.insert("ratio".to_owned(), serde_json::Value::from(ratio));
            }
        }
    }
}

impl LeafPane {
    /// A terminal leaf as [`PaneLayout::insert_leaf`] creates one. It carries
    /// no `kind`, matching the leaves the JSON implementation wrote.
    #[must_use]
    pub fn new_terminal(
        pane_id: impl Into<String>,
        title: impl Into<String>,
        shell_type: Option<String>,
    ) -> Self {
        Self {
            kind: None,
            pane_id: pane_id.into(),
            title: title.into(),
            shell_type,
            ratio: 1.0,
            zoomed: false,
            plugin_id: None,
            path: None,
            url: None,
            source_pane_id: None,
            cwd: None,
            extra: serde_json::Map::new(),
        }
    }

    /// Whether the leaf owns a PTY: `kind` is `terminal` or absent.
    #[must_use]
    pub fn is_terminal(&self) -> bool {
        self.kind.as_ref().is_none_or(PaneKind::is_terminal)
    }
}

impl SplitPane {
    /// A new two-child split with even ratios and a fresh id.
    #[must_use]
    fn pair(direction: SplitDirection, first: PaneLayout, second: PaneLayout) -> Self {
        Self {
            id: Some(uuid::Uuid::new_v4().to_string()),
            direction,
            children: vec![first, second],
            ratios: vec![0.5, 0.5],
            extra: serde_json::Map::new(),
        }
    }

    /// The split-level half shared by both insert operations.
    fn insert_descendant(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        side: InsertSide,
        node: &PaneLayout,
    ) -> bool {
        let parent_axis = self.direction;
        let mut children = Vec::with_capacity(self.children.len());
        let mut found = false;
        for mut child in std::mem::take(&mut self.children) {
            // Every child is searched, including the ones after the hit.
            let child_changed = child.insert(target_pane_id, direction, side, node.clone());
            let changed = found || child_changed;
            found |= changed;
            // A child that became a split along the parent's axis is spliced
            // into the parent instead of nesting one level deeper. Because
            // `changed` is sticky, a same-axis sibling after the hit is
            // spliced too even though it was not touched. The JSON
            // implementation behaved the same way, and this keeps the two
            // equivalent while call sites move over.
            match child {
                PaneLayout::Split(inner) if changed && inner.direction == parent_axis => {
                    children.extend(inner.children);
                }
                other => children.push(other),
            }
        }
        if !found {
            self.children = children;
            return false;
        }
        let len = children.len();
        let ratio = equal_ratio(len);
        for child in &mut children {
            child.set_ratio_field(ratio);
        }
        self.children = children;
        self.ratios = vec![ratio; len];
        true
    }
}

impl SplitDirection {
    /// Reads the axis from the positional word a client sends. Unknown words
    /// fall back to horizontal, as the JSON implementation did.
    #[must_use]
    pub fn from_position(position: &str) -> Self {
        match position {
            "top" | "bottom" | "vertical" => Self::Vertical,
            _ => Self::Horizontal,
        }
    }

    /// Reads which side of the target a positional word puts a node on.
    #[must_use]
    pub fn side_for(position: &str) -> InsertSide {
        match position {
            "left" | "top" => InsertSide::Before,
            _ => InsertSide::After,
        }
    }
}

/// An even share for `len` children, computed the way the JSON implementation
/// did so the resulting numbers are identical.
fn equal_ratio(len: usize) -> f64 {
    1.0 / f64::from(u32::try_from(len).unwrap_or(1))
}

/// Where an inserted node goes relative to the target leaf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertSide {
    /// `left` / `top`.
    Before,
    /// `right` / `bottom`.
    After,
}

/// Snapshot storage wrapper: typed when parseable, otherwise the original JSON
/// is preserved verbatim so a write never drops unknown data.
/// What taking a pane out of a layout amounts to.
pub(crate) enum Removal {
    /// The layout never held the pane and is left as it is.
    Untouched,
    /// The pane was the whole layout; nothing is left.
    Emptied,
    /// The layout without the pane.
    Replaced(Box<StoredTabLayout>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum StoredTabLayout {
    Parsed(PaneLayout),
    Unparsed { raw: serde_json::Value, error: LayoutError },
}

/// A layout on the wire.
///
/// A layout the server could parse is sent as the normalized tree; one it could
/// not (a legacy/unknown node type kept verbatim in `tab_layouts`) is sent as
/// the stored JSON unchanged. Messages therefore never lose a tab's layout, and
/// the TypeScript side still sees a `PaneLayout` for the common case; the
/// frontend's parse boundary handles the rare raw value exactly as it handles
/// any layout from the server.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "typegen",
    ts(export, export_to = "../frontend/src/types/generated/", as = "PaneLayout")
)]
// `PaneLayout` is the common case; boxing it would add an allocation to every
// broadcast for a value that is immediately serialized and dropped.
#[allow(clippy::large_enum_variant)]
pub enum WireLayout {
    Parsed(PaneLayout),
    Raw(serde_json::Value),
}

impl Serialize for WireLayout {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Parsed(layout) => layout.serialize(serializer),
            Self::Raw(raw) => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WireLayout {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::from_value(raw))
    }
}

impl From<PaneLayout> for WireLayout {
    fn from(layout: PaneLayout) -> Self {
        Self::Parsed(layout)
    }
}

impl From<StoredTabLayout> for WireLayout {
    fn from(stored: StoredTabLayout) -> Self {
        match stored {
            StoredTabLayout::Parsed(layout) => Self::Parsed(layout),
            StoredTabLayout::Unparsed { raw, .. } => Self::Raw(raw),
        }
    }
}

impl WireLayout {
    /// Parse a raw value the same way the server stores layouts.
    #[must_use]
    pub fn from_value(raw: serde_json::Value) -> Self {
        StoredTabLayout::from_value(raw).into()
    }

    /// The JSON form messages carried before this type existed.
    #[must_use]
    pub fn to_value(&self) -> serde_json::Value {
        match self {
            Self::Parsed(layout) => serde_json::to_value(layout).unwrap_or(serde_json::Value::Null),
            Self::Raw(raw) => raw.clone(),
        }
    }

    #[must_use]
    pub fn parsed(&self) -> Option<&PaneLayout> {
        match self {
            Self::Parsed(layout) => Some(layout),
            Self::Raw(_) => None,
        }
    }
}

impl StoredTabLayout {
    #[must_use]
    pub fn from_value(raw: serde_json::Value) -> Self {
        match PaneLayout::from_raw(raw.clone()) {
            Ok(layout) => Self::Parsed(layout),
            Err(error) => Self::Unparsed { raw, error },
        }
    }

    #[must_use]
    pub fn to_value(&self) -> serde_json::Value {
        match self {
            Self::Parsed(layout) => serde_json::to_value(layout).unwrap_or(serde_json::Value::Null),
            Self::Unparsed { raw, .. } => raw.clone(),
        }
    }

    #[must_use]
    pub fn parsed(&self) -> Option<&PaneLayout> {
        match self {
            Self::Parsed(layout) => Some(layout),
            Self::Unparsed { .. } => None,
        }
    }

    #[must_use]
    pub fn error(&self) -> Option<&LayoutError> {
        match self {
            Self::Parsed(_) => None,
            Self::Unparsed { error, .. } => Some(error),
        }
    }

    /// Answers a question about the layout with `typed` when there is a typed
    /// tree to ask, and with `raw` on the kept JSON when there is not. Readers
    /// given this way name the same leaves for a layout both can read; see
    /// `pane_layout_tests`.
    pub(crate) fn read<T>(
        &self,
        typed: impl FnOnce(&PaneLayout) -> T,
        raw: impl FnOnce(&serde_json::Value) -> T,
    ) -> T {
        match self {
            Self::Parsed(layout) => typed(layout),
            Self::Unparsed { raw: value, .. } => raw(value),
        }
    }

    /// Takes `pane_id` out of the layout and says which of three things that
    /// amounts to. A layout that never held the pane is reported as untouched
    /// instead of being handed back in another shape, so a caller can tell a
    /// tab that changed from one that did not.
    pub(crate) fn without_pane(&self, pane_id: &str) -> Removal {
        match self {
            Self::Parsed(tree) => {
                if tree.has_pane(pane_id) {
                    tree.clone().remove(pane_id).map_or(Removal::Emptied, |rest| {
                        Removal::Replaced(Box::new(Self::Parsed(rest)))
                    })
                } else {
                    Removal::Untouched
                }
            }
            // A layout the parser cannot read is changed the way it always was.
            // The JSON removal gives a layout that lost nothing back as it came.
            Self::Unparsed { raw, .. } => match remove_pane_from_layout(raw, pane_id) {
                None => Removal::Emptied,
                Some(next) if next == *raw => Removal::Untouched,
                Some(next) => Removal::Replaced(Box::new(Self::from_value(next))),
            },
        }
    }
}

impl From<serde_json::Value> for StoredTabLayout {
    fn from(raw: serde_json::Value) -> Self {
        Self::from_value(raw)
    }
}

impl Serialize for StoredTabLayout {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Parsed(layout) => layout.serialize(serializer),
            Self::Unparsed { raw, .. } => raw.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for StoredTabLayout {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::from_value(raw))
    }
}

#[cfg(test)]
mod tests {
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
}
