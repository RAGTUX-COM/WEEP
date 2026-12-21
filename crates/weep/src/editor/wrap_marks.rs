//! Marks at a soft wrap (`weep.editor.softWrapMarks`, WEEP's own): a
//! wrapped row ends in a mark after its last glyph ("goes on below"), and
//! its continuation row starts with one before its text. The JetBrains IDEs
//! draw such marks (a live look at RustRover, the owner's request
//! 2026-12-20); Fleet draws none. Their behaviour only: the arrows are
//! WEEP's own drawings (`icons/weep/wrap-end.svg`, `wrap-start.svg`; on the
//! tui grid `↩` and `↪` in cells), in `editor.whitespaceIndicator`.
//!
//! They are decorations: no char is under them, so the caret never stops on
//! one and a selection neither covers nor copies one. Their room is kept
//! whenever they are not `off` (in `caretLine` too, so the rows wrap alike as
//! the caret moves): the continuation row's text starts one column further
//! in (the wrap indent grows by a column, and every mapping that reads the
//! indent, the caret's x, a click, a selection's shape, the hints, follows),
//! and the wrap width loses that column, plus at the right whatever the
//! wrap's free width cannot hold of the end mark.

use std::ops::Range;

use gpui::{point, px, size, Hsla, Pixels, SharedString, Window};

/// `weep.editor.softWrapMarks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WrapMarks {
    /// Every wrapped line's rows.
    All,
    /// The rows of the lines a caret is on or a selection touches (the
    /// default; the IDEs' "Show soft wrap
    /// indicators for current line only").
    CaretLine,
    Off,
}

impl WrapMarks {
    /// The setting's value; `weep-settings` makes an unknown one `caretLine`.
    pub(super) fn from_setting(value: &str) -> WrapMarks {
        match value {
            "all" => WrapMarks::All,
            "off" => WrapMarks::Off,
            _ => WrapMarks::CaretLine,
        }
    }
}

/// The room the marks take, in pixels: `start` before a continuation row's
/// text, `end` taken from the wrap width at the right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Room {
    pub start: f32,
    pub end: f32,
}

/// The marks' room for a view whose column is `cell` wide: a column at the
/// start; at the end a column less what the wrap's free width (`reserve`,
/// `wrap_reserve`) holds beside the scrollbar's strip (`thumb`: the zone its thumb and marks
/// are drawn in). None while
/// the view does not wrap or the marks are off.
pub(super) fn room(marks: WrapMarks, soft_wrap: bool, cell: f32, reserve: f32, thumb: f32) -> Room {
    if !soft_wrap || marks == WrapMarks::Off || cell <= 0. {
        return Room::default();
    }
    let free = (reserve - thumb).max(0.);
    Room {
        start: cell,
        end: (cell - free).max(0.),
    }
}

/// The columns a row wraps at by a guide (`editor.guideToSoftWrapBy`): with
/// the start mark's room, a column less, so no row's text passes the guide.
pub(super) fn guide_columns(guide: usize, start_room: f32) -> usize {
    if start_room > 0. {
        guide.saturating_sub(1).max(1)
    } else {
        guide.max(1)
    }
}

/// The marks a display row shows, `(start, end)`: the start mark on a
/// continuation row, the end mark on a row the line goes on from; with
/// `caretLine`, only on a caret's line.
pub(super) fn row_marks(
    marks: WrapMarks,
    continuation: bool,
    continues: bool,
    caret_line: bool,
) -> (bool, bool) {
    let shown = match marks {
        WrapMarks::All => true,
        WrapMarks::CaretLine => caret_line,
        WrapMarks::Off => false,
    };
    (shown && continuation, shown && continues)
}

/// Whether a selection from `anchor`'s row to `head`'s touches `row`: its
/// caret's line and every line it selects text on.
pub(super) fn touches(anchor: usize, head: usize, row: usize) -> bool {
    (anchor.min(head)..=anchor.max(head)).contains(&row)
}

/// How far left of a row's text a selection's fill starts: over the start
/// mark's room (`mark`) on a continuation row the selection comes into from
/// the row before (`crosses`), so a wholly selected line is filled whole.
pub(super) fn selection_lead(continuation: bool, crosses: bool, mark: f32) -> f32 {
    if continuation && crosses {
        mark
    } else {
        0.
    }
}

/// The whitespace shown at display byte `at` of a row: all of it with
/// `editor.renderWhitespace`, else, with `weep.editor.whitespaceInSelection`,
/// what lies in one of the row's `selected` display ranges.
pub(super) fn whitespace_shown(
    all: bool,
    in_selection: bool,
    selected: &[Range<usize>],
    at: usize,
) -> bool {
    all || (in_selection && selected.iter().any(|r| r.contains(&at)))
}

/// The left of a row's marks' cells: the start mark's the column before the
/// row's text (`text_x`, already past the mark's room), the end mark's
/// right after the row's last glyph (`text_width` from `text_x`).
pub(super) fn mark_lefts(text_x: f32, text_width: f32, cell: f32) -> (f32, f32) {
    (text_x - cell, text_x + text_width)
}

/// The Fleet skin's arrow in a mark's cell at `left` on a row at `top`:
/// the cell's width, twice as tall (the icons' 8 x 16 box), centred on the
/// row. `(x, y, width, height)`.
pub(super) fn icon_box(left: f32, top: f32, cell: f32, line_height: f32) -> (f32, f32, f32, f32) {
    let h = (cell * 2.).min(line_height);
    (left, top + (line_height - h) / 2., h / 2., h)
}

pub(super) const END_ICON: &str = "icons/weep/wrap-end.svg";
pub(super) const START_ICON: &str = "icons/weep/wrap-start.svg";
/// The tui skin's marks, a cell each (JetBrains Mono has both).
pub(super) const TUI_END: &str = "↩";
pub(super) const TUI_START: &str = "↪";

/// A row's marks: whether each shows, the row's text left and width.
pub(super) struct RowMarks {
    pub start: bool,
    pub end: bool,
    pub text_x: Pixels,
    pub text_width: Pixels,
    pub y: Pixels,
    pub line_height: Pixels,
    pub cell: Pixels,
    pub color: Hsla,
}

/// The Fleet skin's marks of a row, as WEEP's arrow icons.
pub(super) fn paint_fleet(marks: &RowMarks, window: &mut Window, cx: &mut gpui::App) {
    let (start_x, end_x) = mark_lefts(
        f32::from(marks.text_x),
        f32::from(marks.text_width),
        f32::from(marks.cell),
    );
    for (shown, left, path) in [
        (marks.start, start_x, START_ICON),
        (marks.end, end_x, END_ICON),
    ] {
        if !shown {
            continue;
        }
        let (x, y, w, h) = icon_box(
            left,
            f32::from(marks.y),
            f32::from(marks.cell),
            f32::from(marks.line_height),
        );
        let _ = window.paint_svg(
            gpui::Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            SharedString::from(path),
            None,
            gpui::TransformationMatrix::unit(),
            marks.color,
            cx,
        );
    }
}

/// The tui skin's marks of a row: `↪` in the cell before the text, `↩` in
/// the cell after it.
pub(super) fn paint_tui(
    marks: &RowMarks,
    start: &gpui::ShapedLine,
    end: &gpui::ShapedLine,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let (start_x, end_x) = mark_lefts(
        f32::from(marks.text_x),
        f32::from(marks.text_width),
        f32::from(marks.cell),
    );
    for (shown, left, glyph) in [(marks.start, start_x, start), (marks.end, end_x, end)] {
        if shown {
            let _ = glyph.paint(
                point(px(left), marks.y),
                marks.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_reads_its_three_values() {
        assert_eq!(WrapMarks::from_setting("all"), WrapMarks::All);
        assert_eq!(WrapMarks::from_setting("caretLine"), WrapMarks::CaretLine);
        assert_eq!(WrapMarks::from_setting("off"), WrapMarks::Off);
        assert_eq!(WrapMarks::from_setting("bogus"), WrapMarks::CaretLine);
    }

    #[test]
    fn the_room_is_a_column_at_the_start_and_what_the_reserve_lacks_at_the_end() {
        // Fleet's skin at 13 px: a 7.8 column, 15.5 free right of the text
        // with a 6 px thumb: the end mark fits in the free width.
        let r = room(WrapMarks::All, true, 7.8, 15.5, 6.);
        assert_eq!(r.start, 7.8);
        assert_eq!(r.end, 0.);
        // At 16 px (9.6 a column) the free width holds 9.5 of it.
        let r = room(WrapMarks::All, true, 9.6, 15.5, 6.);
        assert!((r.end - 0.1).abs() < 1e-4);
        // The tui grid keeps nothing free: a whole cell each side.
        let r = room(WrapMarks::CaretLine, true, 8., 0., 0.);
        assert_eq!(r, Room { start: 8., end: 8. });
        // Off, or no wrap: no room.
        assert_eq!(room(WrapMarks::Off, true, 8., 0., 0.), Room::default());
        assert_eq!(room(WrapMarks::All, false, 8., 0., 0.), Room::default());
    }

    #[test]
    fn caret_line_keeps_the_room_whatever_row_the_caret_is_on() {
        // The room does not depend on the caret, only on the setting: the
        // rows wrap alike as the caret moves.
        assert_eq!(
            room(WrapMarks::CaretLine, true, 7.8, 15.5, 6.),
            room(WrapMarks::All, true, 7.8, 15.5, 6.)
        );
    }

    #[test]
    fn a_guide_wraps_a_column_sooner_with_the_marks() {
        assert_eq!(guide_columns(80, 7.8), 79);
        assert_eq!(guide_columns(80, 0.), 80);
        assert_eq!(guide_columns(1, 7.8), 1);
        assert_eq!(guide_columns(0, 0.), 1);
    }

    #[test]
    fn each_row_shows_the_marks_of_its_place_in_the_line() {
        use WrapMarks::*;
        // First row of a wrapped line: the end mark only.
        assert_eq!(row_marks(All, false, true, false), (false, true));
        // A middle row: both.
        assert_eq!(row_marks(All, true, true, false), (true, true));
        // The last row: the start mark only.
        assert_eq!(row_marks(All, true, false, false), (true, false));
        // A line that does not wrap: none.
        assert_eq!(row_marks(All, false, false, true), (false, false));
        // caretLine: only on a caret's line.
        assert_eq!(row_marks(CaretLine, true, true, false), (false, false));
        assert_eq!(row_marks(CaretLine, true, true, true), (true, true));
        assert_eq!(row_marks(Off, true, true, true), (false, false));
    }

    #[test]
    fn the_marks_sit_beside_the_text_never_on_it() {
        // Text from 100 (past the start mark's 7.8), 312 wide.
        let (start, end) = mark_lefts(100., 312., 7.8);
        assert!((start - 92.2).abs() < 1e-4);
        assert!(start + 7.8 <= 100. + 1e-4);
        assert_eq!(end, 412.);
    }

    #[test]
    fn the_icon_fills_its_cell_and_is_centred_on_the_row() {
        let (x, y, w, h) = icon_box(10., 100., 7.8, 22.);
        assert_eq!(x, 10.);
        assert!((w - 7.8).abs() < 1e-4);
        assert!((h - 15.6).abs() < 1e-4);
        assert!((y - 103.2).abs() < 1e-4);
        // A row lower than two columns: the row's height, the width half.
        let (_, y, w, h) = icon_box(0., 0., 10., 16.);
        assert_eq!((y, w, h), (0., 8., 16.));
    }

    #[test]
    fn a_selection_touches_every_row_from_its_anchor_to_its_head() {
        assert!(touches(3, 3, 3), "a caret's own line");
        assert!(touches(2, 5, 4) && touches(5, 2, 2) && touches(5, 2, 5));
        assert!(!touches(2, 5, 1) && !touches(2, 5, 6));
    }

    #[test]
    fn whitespace_shows_everywhere_or_in_the_selection() {
        let selected = [4..9];
        assert!(whitespace_shown(true, false, &[], 0), "renderWhitespace on");
        assert!(whitespace_shown(false, true, &selected, 4));
        assert!(whitespace_shown(false, true, &selected, 8));
        assert!(!whitespace_shown(false, true, &selected, 9), "past its end");
        assert!(!whitespace_shown(false, true, &selected, 3));
        assert!(
            !whitespace_shown(false, false, &selected, 5),
            "the setting off"
        );
    }

    #[test]
    fn a_selection_over_a_wrap_covers_the_start_mark() {
        assert_eq!(selection_lead(true, true, 7.8), 7.8);
        assert_eq!(
            selection_lead(true, false, 7.8),
            0.,
            "it starts on this row"
        );
        assert_eq!(selection_lead(false, true, 7.8), 0., "a line's first row");
        assert_eq!(selection_lead(true, true, 0.), 0., "the marks off");
    }
}
