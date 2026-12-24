//! Screen-tail classification shared by all Dinotty consumers.
//!
//! One server-side classifier decides whether the bottom of a pane's visible
//! screen is waiting on something that needs attention (an approval prompt, a
//! queued-message editor). The PTY/SSH readers use it for edge-triggered
//! `PaneAttention` events and the input guard uses it to refuse blind writes.
//! Keeping a single implementation guarantees that "wait says approval" and
//! "input refuses to write" can never disagree.
//!
//! Only the last [`TAIL_LINES`] visible lines are considered, after trailing
//! empty rows are dropped, so an old prompt that scrolled into history does not
//! trigger again.

/// Number of visible lines at the bottom of the screen that are classified.
pub const TAIL_LINES: usize = 20;

/// Approval prompts emitted by the supported interactive agents. Kept in sync
/// with the historical `dinotty wait` markers (`cli/src/wait.rs` before the
/// event-driven rewrite).
pub const APPROVAL_MARKERS: &[&str] =
    &["to proceed?", "do you want to", "would you like to", "allow this"];

const QUEUE_EDIT_MARKERS: &[&str] = &["press up to edit queued messages"];

/// Whether the conservative numbered-selector heuristic is active.
///
/// Disabled in v1: false positives would make the input guard reject ordinary
/// writes to an idle composer. The classification code stays in place so the
/// fixtures can be validated before turning it on.
pub const SELECTOR_CLASSIFICATION_ENABLED: bool = false;

/// Why a pane needs attention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionKind {
    Approval,
    Question,
    Queue,
}

impl AttentionKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Question => "question",
            Self::Queue => "queue",
        }
    }
}

/// Classification of the visible screen tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenState {
    Clear,
    NeedsAttention { kind: AttentionKind, marker: &'static str },
}

impl ScreenState {
    #[must_use]
    pub const fn needs_attention(self) -> bool {
        matches!(self, Self::NeedsAttention { .. })
    }
}

/// Last [`TAIL_LINES`] non-trailing-empty lines of a plain snapshot.
#[must_use]
pub fn tail_lines(snapshot: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = snapshot.lines().collect();
    let end = lines.iter().rposition(|line| !line.trim().is_empty()).map_or(0, |index| index + 1);
    lines.truncate(end);
    let start = lines.len().saturating_sub(TAIL_LINES);
    lines[start..].to_vec()
}

/// Classify the tail of a plain screen snapshot.
#[must_use]
pub fn classify_snapshot(snapshot: &str) -> ScreenState {
    let lines = tail_lines(snapshot);
    classify_screen_tail(&lines)
}

/// Classify already-extracted tail lines (see [`tail_lines`]).
#[must_use]
pub fn classify_screen_tail(lines: &[&str]) -> ScreenState {
    let lower: Vec<String> = lines.iter().map(|line| line.to_ascii_lowercase()).collect();

    if let Some(marker) = APPROVAL_MARKERS
        .iter()
        .copied()
        .find(|marker| lower.iter().any(|line| line.contains(marker)))
    {
        return ScreenState::NeedsAttention { kind: AttentionKind::Approval, marker };
    }

    if let Some(marker) = QUEUE_EDIT_MARKERS
        .iter()
        .copied()
        .find(|marker| lower.iter().any(|line| line.contains(marker)))
    {
        return ScreenState::NeedsAttention { kind: AttentionKind::Queue, marker };
    }

    if SELECTOR_CLASSIFICATION_ENABLED {
        if let Some(marker) = selector_marker(lines) {
            return ScreenState::NeedsAttention { kind: AttentionKind::Question, marker };
        }
    }

    ScreenState::Clear
}

/// Conservative numbered-selector heuristic: a cursor-prefixed option list with
/// at least two numbered choices. Kept off by default (see
/// [`SELECTOR_CLASSIFICATION_ENABLED`]).
fn selector_marker(lines: &[&str]) -> Option<&'static str> {
    let cursor_index = lines.iter().rposition(|line| line.trim_start().starts_with('❯'))?;
    let options = lines[cursor_index..]
        .iter()
        .filter(|line| {
            let text = line.trim().trim_start_matches('❯').trim();
            text.split_once('.').is_some_and(|(number, _)| {
                !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit())
            })
        })
        .count();
    (options >= 2).then_some("numbered option list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_each_approval_marker_case_insensitively() {
        for &marker in APPROVAL_MARKERS {
            let screen = format!("some output\n{}\n", marker.to_uppercase());
            assert_eq!(
                classify_snapshot(&screen),
                ScreenState::NeedsAttention {
                    kind: AttentionKind::Approval,
                    marker,
                },
                "marker {marker:?} must classify as approval"
            );
        }
    }

    #[test]
    fn detects_queue_edit_state() {
        let screen = "working...\nPress up to edit queued messages\n";
        assert_eq!(
            classify_snapshot(screen),
            ScreenState::NeedsAttention {
                kind: AttentionKind::Queue,
                marker: "press up to edit queued messages",
            }
        );
    }

    #[test]
    fn ignores_prompts_that_scrolled_out_of_the_tail() {
        let mut lines = vec!["Do you want to proceed?".to_string()];
        lines.extend((0..TAIL_LINES + 5).map(|index| format!("line {index}")));
        let screen = lines.join("\n");
        assert_eq!(classify_snapshot(&screen), ScreenState::Clear);
    }

    #[test]
    fn trailing_empty_rows_do_not_hide_the_prompt() {
        let mut screen = String::from("output\nallow this\n");
        screen.push_str(&"\n".repeat(30));
        assert_eq!(
            classify_snapshot(&screen),
            ScreenState::NeedsAttention { kind: AttentionKind::Approval, marker: "allow this" }
        );
    }

    #[test]
    fn selector_heuristic_requires_a_cursor_and_two_numbered_options() {
        let selectors = ["❯ 1. Yes\n  2. No", "  ❯ 1. Yes\n    2. No\n    3. Always"];
        for case in selectors {
            let lines: Vec<&str> = case.lines().collect();
            assert_eq!(selector_marker(&lines), Some("numbered option list"), "case {case:?}");
        }
        // An idle composer has a bare prompt but no numbered options.
        assert_eq!(selector_marker(&["❯ "]), None);
        // A single numbered line is not a selector.
        assert_eq!(selector_marker(&["❯ 1. Yes"]), None);
        // Classification stays Clear while the heuristic is disabled.
        assert_eq!(
            classify_snapshot("❯ 1. Yes\n  2. No"),
            ScreenState::Clear
        );
    }
}