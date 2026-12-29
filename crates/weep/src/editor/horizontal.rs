use super::{
    laid_text_width, shape_display_line, EditorView, LaidOutRow, Theme,
    EDITOR_SCROLL_MARGIN_COLUMNS,
};
use gpui::{px, App, Pixels, Window};

pub(super) fn columns<'a>(chunks: impl IntoIterator<Item = &'a str>, tab: usize) -> usize {
    let tab = tab.max(1);
    let mut col = 0;
    for chunk in chunks {
        let mut text = chunk.trim_end_matches('\n');
        while let Some((before, after)) = text.split_once('\t') {
            col += before.chars().count();
            col += tab - col % tab;
            text = after;
        }
        col += text.chars().count();
    }
    col
}

pub(crate) fn scroll_x_to_show(prev: f32, caret: f32, view: f32, margin: f32) -> f32 {
    reveal_line(prev, caret, caret, f32::INFINITY, view, margin)
}

fn reveal_line(prev: f32, head: f32, anchor: f32, end: f32, view: f32, margin: f32) -> f32 {
    if view <= 0. {
        return prev;
    }
    if end <= view {
        return 0.;
    }
    let (left, right) = if (head - anchor).abs() <= view {
        (head.min(anchor), head.max(anchor))
    } else {
        (head, head)
    };
    let padding = margin.min(view * 0.25).min((view - (right - left)) / 2.);
    if left - padding < prev && right + padding <= view {
        return 0.;
    }
    prev.max(right + padding - view)
        .min(left - padding)
        .min(end + margin - view)
        .max(0.)
}

fn scroll_limit(text: Pixels, view: Pixels, caret: Pixels, margin: Pixels) -> Pixels {
    let remaining = (view - caret).max(px(0.));
    if text <= remaining {
        return px(0.);
    }
    text - remaining + margin.min(remaining * 0.25)
}

impl EditorView {
    pub(super) fn measure_width(
        &mut self,
        rows: &[LaidOutRow],
        complete: bool,
        window: &mut Window,
    ) {
        if !self.scrolls_sideways() {
            return;
        }
        let space = self.space_width();
        if !complete {
            self.text_width = self.text_width.max(space * self.map.wide_cols as f32);
        }
        for row in rows {
            let end = px(row.wrap_x) + laid_text_width(row, space, &self.tm);
            self.text_width = self.text_width.max(end);
        }
        let max = self.max_scroll_x();
        if self.scroll_x > max {
            self.scroll_x = max;
            window.request_animation_frame();
        }
    }

    pub(super) fn max_scroll_x(&self) -> Pixels {
        if !self.scrolls_sideways() {
            return px(0.);
        }
        let space = self.space_width();
        let width = self.text_width.max(space * self.status_columns() as f32);
        let limit = scroll_limit(
            width,
            self.text_area().1,
            px(self.tm.caret_width),
            space * EDITOR_SCROLL_MARGIN_COLUMNS,
        );
        match self.tm.cell {
            Some(cell) => px(cell.w) * (limit / px(cell.w)).ceil(),
            None => limit,
        }
    }

    pub(super) fn reveal_caret_x(&mut self, window: &mut Window, cx: &App) {
        let at = self.cursor_position(cx);
        let doc = self.document.read(cx);
        let theme = cx.global::<Theme>();
        let (line, column) = self.map.display_line_at(&doc.buffer, at);
        let shaped =
            shape_display_line(&line, &[], theme, self.tm.font_size, &self.options, window);
        let indent = self.wrap_x_at(at);
        let x = |col| f32::from(shaped.x_for_index(line.display_byte_for_char(col)) + indent);
        let head = x(column);
        let sel = self.cursor.selection;
        let mut anchor = head;
        if !sel.is_empty() {
            let from = doc.buffer.offset_to_point(sel.anchor);
            if from.row == at.row
                && self.map.segment_of(at.row, at.column)
                    == self.map.segment_of(from.row, from.column)
            {
                anchor = x(from.column.saturating_sub(at.column - column));
            }
        }
        let view = self.text_area().1 - px(self.tm.caret_width);
        self.scroll_x = px(reveal_line(
            self.scroll_x.into(),
            head,
            anchor,
            (shaped.width + indent).into(),
            view.into(),
            f32::from(self.space_width()) * EDITOR_SCROLL_MARGIN_COLUMNS,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_stops_with_the_last_column_in_reach() {
        let limit = |text, view| scroll_limit(px(text), px(view), px(2.), px(40.));
        assert_eq!(limit(30., 176.), px(0.));
        assert_eq!(limit(174., 176.), px(0.));
        assert_eq!(limit(930., 176.), px(796.));
        assert_eq!(limit(305., 38.), px(278.));
        assert_eq!(limit(930., 950.), px(0.));
    }

    #[test]
    fn the_view_scrolls_sideways_only_as_far_as_the_caret_needs() {
        // In view with its margins: nothing moves.
        assert_eq!(scroll_x_to_show(0., 100., 400., 30.), 0.);
        assert_eq!(scroll_x_to_show(50., 200., 400., 30.), 50.);
        // Typed past the right edge: the caret keeps the margin there.
        assert_eq!(scroll_x_to_show(0., 390., 400., 30.), 20.);
        assert_eq!(scroll_x_to_show(0., 1000., 400., 30.), 630.);
        // Back to the left: the margin on that side, the line's start at most.
        assert_eq!(scroll_x_to_show(630., 500., 400., 30.), 470.);
        assert_eq!(scroll_x_to_show(630., 10., 400., 30.), 0.);
        assert_eq!(scroll_x_to_show(630., 200., 400., 30.), 0.);
        // A view narrower than its margins still shows the caret.
        assert_eq!(scroll_x_to_show(0., 100., 40., 30.), 70.);
        assert_eq!(scroll_x_to_show(0., 100., 0., 30.), 0.);
    }

    #[test]
    fn short_lines_keep_their_start_in_a_narrow_pane() {
        for prev in [0., 7.3, 92., 4210.] {
            assert_eq!(reveal_line(prev, 139.5, 69.7, 139.5, 173., 56.), 0.);
            assert_eq!(reveal_line(prev, 125.5, 55.8, 125.5, 173., 56.), 0.);
        }
    }

    #[test]
    fn the_whole_match_wins_over_the_caret_margin_in_either_direction() {
        for (start, end) in [(0., 170.), (167., 307.), (123., 296.), (309., 325.)] {
            for (head, anchor) in [(start, end), (end, start)] {
                for prev in [0., 7., 123., 305., 900.] {
                    let x = reveal_line(prev, head, anchor, 500., 173., 56.);
                    assert!(
                        x >= 0. && x <= start && end <= x + 173.,
                        "{start}..{end} at {x}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_wide_selection_follows_its_moving_end() {
        assert_eq!(reveal_line(0., 700., 10., 900., 400., 30.), 330.);
        assert_eq!(reveal_line(330., 10., 700., 900., 400., 30.), 0.);
        assert_eq!(reveal_line(150., 10., 700., 900., 0., 30.), 150.);
        assert_eq!(reveal_line(330., 626., 626., 626., 400., 30.), 256.);
    }
}
