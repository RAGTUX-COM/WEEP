//! Selected text dragged with the mouse (WEEP's own
//! `weep.editor.dragAndDrop`, on by default; the owner's request of
//! 2026-12-21 after a recording of RustRover, VS Code's `editor.dragAndDrop`):
//! a press on a selection holds it, a drag past a few pixels carries it with
//! a caret where it would land, the release moves it there (copies it with
//! Ctrl, Option on macOS) as one undo step and leaves it selected. A press
//! let go without a drag is a click: the caret goes there. Escape lets go.

use std::ops::Range;

use gpui::{Context, Pixels, Point};

use super::EditorView;

/// How far the pointer moves from its press before the text is carried
/// (an estimate, `docs/fleet-probe.md`).
const SLOP: f32 = 4.;

/// A press on selected text, and the drag it became.
pub(super) struct TextDrag {
    /// The selection pressed on, char offsets.
    range: Range<usize>,
    /// Where the press was: in the window, and in the text.
    press: Point<Pixels>,
    at: usize,
    /// The pointer left the press: the text is carried.
    moved: bool,
    /// Where it would land.
    drop: Option<usize>,
}

/// A drop's replacements and the dropped text's range after them.
pub(super) type Drop = (Vec<(Range<usize>, String)>, Range<usize>);

/// What a drop does: the replacements (one undo step) and the dropped
/// text's range afterwards. None where nothing changes: a move dropped on
/// its own selection (ends included), a copy dropped strictly inside it.
pub(super) fn drop_edits(
    range: &Range<usize>,
    text: &str,
    drop: usize,
    copy: bool,
) -> Option<Drop> {
    let len = text.chars().count();
    if range.is_empty() || len == 0 {
        return None;
    }
    if copy {
        if drop > range.start && drop < range.end {
            return None;
        }
        return Some((vec![(drop..drop, text.to_string())], drop..drop + len));
    }
    if (range.start..=range.end).contains(&drop) {
        return None;
    }
    let start = if drop > range.end { drop - len } else { drop };
    Some((
        vec![
            (range.clone(), String::new()),
            (drop..drop, text.to_string()),
        ],
        start..start + len,
    ))
}

/// Whether a drop with these keys held copies: Ctrl, Option on macOS.
pub(super) fn copies(modifiers: &gpui::Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.alt
    } else {
        modifiers.control
    }
}

/// Whether the pointer has left its press far enough to carry the text.
pub(super) fn carried(dx: f32, dy: f32) -> bool {
    dx.abs() > SLOP || dy.abs() > SLOP
}

impl EditorView {
    /// A plain press at `offset`: held as a text drag when it is on a
    /// selection. True when it was taken.
    pub(super) fn press_selection(
        &mut self,
        offset: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only
            || !cx
                .global::<crate::settings::AppSettings>()
                .settings
                .weep_editor_drag_and_drop()
        {
            return false;
        }
        let range = self.with_buffer(cx, |c, _| {
            c.selections()
                .into_iter()
                .map(|s| s.range())
                .find(|r| !r.is_empty() && r.start <= offset && offset < r.end)
        });
        let Some(range) = range else {
            return false;
        };
        self.text_drag = Some(TextDrag {
            range,
            press: position,
            at: offset,
            moved: false,
            drop: None,
        });
        true
    }

    /// The pointer moved with a selection held. True while one is.
    pub(super) fn drag_selection(
        &mut self,
        position: Point<Pixels>,
        over: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(drag) = &mut self.text_drag else {
            return false;
        };
        if !drag.moved {
            drag.moved = carried(
                f32::from(position.x - drag.press.x),
                f32::from(position.y - drag.press.y),
            );
        }
        if drag.moved {
            if let Some(over) = over {
                drag.drop = Some(over);
            }
            cx.notify();
        }
        true
    }

    /// The button let go with a selection held: the drop, or the click.
    /// True when one was held.
    pub(super) fn drop_selection(&mut self, copy: bool, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.text_drag.take() else {
            return false;
        };
        if !drag.moved {
            // A click on the selection: the caret goes there.
            self.go(cx, |c, b| c.set_cursor(b, drag.at));
            self.restart_blink(cx);
            return true;
        }
        let Some(drop) = drag.drop else {
            return true;
        };
        // The selection as it is now (the text may have changed under a
        // held press).
        let text = self.with_buffer(cx, |_, b| {
            (drag.range.end <= b.len_chars()).then(|| b.slice(drag.range.clone()))
        });
        let Some(text) = text else {
            return true;
        };
        if let Some((edits, landed)) = drop_edits(&drag.range, &text, drop, copy) {
            self.edit(cx, |c, b| {
                c.replace_ranges(b, edits);
                c.select(b, landed.start, landed.end);
            });
            self.restart_blink(cx);
        }
        true
    }

    /// Escape lets a held selection go. True when one was held.
    pub(super) fn cancel_text_drag(&mut self) -> bool {
        self.text_drag.take().is_some()
    }

    /// Where the carried text would land, for the caret drawn there.
    pub(super) fn text_drop(&self) -> Option<usize> {
        self.text_drag
            .as_ref()
            .filter(|d| d.moved)
            .and_then(|d| d.drop)
    }

    /// Whether text is being carried (the pointer's look, the caret's shape).
    pub(super) fn carries_text(&self) -> bool {
        self.text_drag.as_ref().is_some_and(|d| d.moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_takes_the_text_out_and_puts_it_at_the_drop() {
        // "abcdef": "cd" (2..4) dropped at the end.
        let (edits, landed) = drop_edits(&(2..4), "cd", 6, false).unwrap();
        assert_eq!(edits, vec![(2..4, String::new()), (6..6, "cd".to_string())]);
        assert_eq!(landed, 4..6, "after the text before it went");
        // Dropped before itself: its range starts at the drop.
        let (_, landed) = drop_edits(&(2..4), "cd", 0, false).unwrap();
        assert_eq!(landed, 0..2);
    }

    #[test]
    fn a_move_onto_itself_changes_nothing() {
        for drop in 2..=4 {
            assert_eq!(drop_edits(&(2..4), "cd", drop, false), None);
        }
        assert_eq!(drop_edits(&(2..2), "", 5, false), None, "nothing selected");
    }

    #[test]
    fn a_copy_leaves_the_text_and_selects_the_new_one() {
        let (edits, landed) = drop_edits(&(2..4), "cd", 6, true).unwrap();
        assert_eq!(edits, vec![(6..6, "cd".to_string())]);
        assert_eq!(landed, 6..8);
        // At its own ends a copy doubles it; strictly inside nothing.
        assert!(drop_edits(&(2..4), "cd", 2, true).is_some());
        assert!(drop_edits(&(2..4), "cd", 4, true).is_some());
        assert_eq!(drop_edits(&(2..4), "cd", 3, true), None);
    }

    #[test]
    fn the_text_is_carried_past_a_few_pixels() {
        assert!(!carried(0., 0.) && !carried(4., -4.));
        assert!(carried(5., 0.) && carried(0., -4.5));
    }
}
