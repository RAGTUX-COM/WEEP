use super::*;
use crate::text_rows::drag_step;

#[derive(Clone, Copy)]
pub(super) enum SelectionDrag {
    Linear,
    Column {
        row: usize,
        x: Pixels,
        pending: Option<Point<Pixels>>,
    },
}

impl DisplayMap {
    fn column_selections(
        &self,
        buffer: &Buffer,
        start: usize,
        end: usize,
        mut hits: impl FnMut(&DisplayLine, TextPoint) -> [usize; 2],
    ) -> (Vec<Selection>, usize) {
        let mut selections = Vec::new();
        let stop = start.max(end).saturating_add(1).min(self.total);
        for d in start.min(end)..stop {
            if self.is_gap(d) {
                continue;
            }
            let (row, seg) = self.at(d);
            let cols = self.shown_cols(buffer, row, seg);
            let line = self.display_line(buffer, row, &buffer.line(row), &cols);
            let base = buffer.line_to_char(row);
            let continues = self.continues(row, seg);
            let [anchor, head] = hits(&line, TextPoint::new(row, cols.start))
                .map(|byte| line.clicked_column(byte, &cols, continues));
            selections.push(if anchor == head {
                Selection::caret(base + head.min(inlay::last_column(&cols, continues)))
            } else {
                Selection {
                    anchor: base + anchor,
                    head: base + head,
                }
            });
        }
        if selections.iter().any(|s| !s.is_empty()) {
            selections.retain(|s| !s.is_empty());
        }
        let primary = if end < start {
            0
        } else {
            selections.len().saturating_sub(1)
        };
        (selections, primary)
    }
}

impl EditorView {
    pub(super) fn selecting_columns(&self) -> bool {
        matches!(self.dragging, Some(SelectionDrag::Column { .. }))
    }

    fn column_area(&self) -> Bounds<Pixels> {
        let (left, width) = self.text_area();
        let bounds = self.last_bounds;
        let top = self.top_inset + self.line_height() * self.sticky_rows.len() as f32;
        Bounds::new(
            bounds.origin + point(left, top),
            size(width, (bounds.size.height - top).max(px(0.))),
        )
    }

    pub(super) fn start_columns(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let area = self.column_area();
        if self.tm.cell.is_some()
            || self.goto_preview
            || !area.contains(&at)
            || self.on_bar(at, cx)
            || self.on_hbar(at, cx)
            || self.text_drag.is_some()
        {
            return;
        }
        self.helix_flush(cx);
        self.sync_map(cx);
        let row = self
            .map
            .row_at(at.y - self.last_bounds.top() + self.scroll_y);
        if row >= self.map.total || self.map.is_gap(row) {
            return;
        }
        self.focus_handle.focus(window, cx);
        self.close_macro_expansion(cx);
        self.wheel = None;
        self.dragging = Some(SelectionDrag::Column {
            row,
            x: at.x - area.left() + self.scroll_x,
            pending: None,
        });
        self.select_columns(at, window, cx);
        self.expand_last = None;
        self.restart_blink(cx);
        cx.notify();
    }

    pub(super) fn queue_column_drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Middle) {
            self.dragging = None;
        } else if let Some(SelectionDrag::Column { pending, .. }) = &mut self.dragging {
            *pending = Some(event.position);
        }
        cx.notify();
    }

    pub(super) fn select_columns(&mut self, at: Point<Pixels>, window: &mut Window, cx: &App) {
        let Some(SelectionDrag::Column {
            row, x: anchor_x, ..
        }) = self.dragging
        else {
            return;
        };
        self.sync_map(cx);
        let area = self.column_area();
        let at = at.clamp(&area.origin, &area.bottom_right());
        let y = at.y - self.last_bounds.top() + self.scroll_y;
        let mut end = self.map.row_at(y);
        if at.y == area.bottom() && self.map.top(end) == y {
            end = end.saturating_sub(1);
        }
        let head_x = at.x - area.left() + self.scroll_x;
        let buffer = &self.document.read(cx).buffer;
        let theme = cx.global::<Theme>();
        let (selections, primary) = self.map.column_selections(buffer, row, end, |line, start| {
            let indent = self.wrap_x_at(start);
            let shaped =
                shape_display_line(line, &[], theme, self.tm.font_size, &self.options, window);
            [anchor_x, head_x]
                .map(|x| crate::text_rows::closest_byte(&shaped, (x - indent).max(px(0.))))
        });
        self.go(cx, |c, b| c.set_selections(b, selections, primary));
    }

    pub(super) fn advance_column_drag(&mut self, max_y: Pixels, window: &mut Window, cx: &App) {
        let Some(SelectionDrag::Column { row, x, pending }) = self.dragging else {
            return;
        };
        if !self.focus_handle.is_focused(window) {
            self.dragging = None;
            return;
        }
        let Some(pointer) = pending else {
            return;
        };
        let area = self.column_area();
        let past = pointer - pointer.clamp(&area.origin, &area.bottom_right());
        let before = (self.scroll_x, self.scroll_y);
        if past.x != px(0.) && self.scrolls_sideways() {
            self.scroll_x = (self.scroll_x + drag_step(past.x))
                .clamp(px(0.), self.content_width(cx) - area.size.width);
        }
        if past.y != px(0.) {
            let last = self.map.top(self.map.total) - self.last_bounds.size.height;
            let limit = max_y.min(last.max(self.scroll_y));
            self.scroll_y = (self.scroll_y + drag_step(past.y)).clamp(self.min_scroll_y(), limit);
        }
        self.select_columns(pointer, window, cx);
        if before != (self.scroll_x, self.scroll_y) {
            window.request_animation_frame();
        } else {
            self.dragging = Some(SelectionDrag::Column {
                row,
                x,
                pending: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(buffer: &Buffer, map: &DisplayMap, from: (usize, usize), to: (usize, usize)) -> Cursor {
        let (ranges, primary) = map.column_selections(buffer, from.0, to.0, |line, _| {
            [from.1, to.1].map(|cell| {
                line.text
                    .char_indices()
                    .nth(cell)
                    .map_or(line.text.len(), |(byte, _)| byte)
            })
        });
        let mut cursor = Cursor::new(buffer);
        cursor.set_selections(buffer, ranges, primary);
        cursor
    }

    #[test]
    fn dragging_backwards_copies_in_file_order_and_replaces_only_the_rectangle() {
        let text = "    абвг\n\tXYZ\nx\n\n    к\n    7890";
        let mut buffer = Buffer::new(text);
        buffer.set_indent(weep_text::Indent::tabs(4));
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, None);
        let mut cursor = drag(&buffer, &map, (5, 7), (0, 4));
        assert_eq!(cursor.selection, Selection { anchor: 7, head: 4 });
        assert!(cursor.selections().iter().all(|s| s.head < s.anchor));
        assert_eq!(cursor.selected_or_line(&buffer), "абв\nXYZ\nк\n789");
        cursor.insert(&mut buffer, "!");
        assert_eq!(buffer.text(), "    !г\n\t!\nx\n\n    !\n    !0");
        cursor.undo(&mut buffer);
        assert_eq!(buffer.text(), text);
        cursor.paste(&mut buffer, "1\n2\n3\n4");
        assert_eq!(buffer.text(), "    1г\n\t2\nx\n\n    3\n    40");
    }

    #[test]
    fn a_vertical_drag_keeps_carets_on_short_and_empty_rows() {
        let mut buffer = Buffer::new("\tд\nx\n\n..y");
        buffer.set_indent(weep_text::Indent::tabs(2));
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, None);
        let mut cursor = drag(&buffer, &map, (0, 2), (3, 2));
        assert_eq!(cursor.cursor_point(&buffer), TextPoint::new(3, 2));
        cursor.insert(&mut buffer, "X");
        assert_eq!(buffer.text(), "\tXд\nxX\nX\n..Xy");
    }

    #[test]
    fn short_first_and_last_rows_leave_the_inside_columns_in_place() {
        let buffer = Buffer::new("x\n012345\n\nабвгде\nz");
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, None);
        let cursor = drag(&buffer, &map, (0, 3), (4, 5));
        assert_eq!(cursor.selected_or_line(&buffer), "34\nгд");
        assert_eq!(cursor.cursor_point(&buffer), TextPoint::new(3, 5));
    }

    #[test]
    fn a_wrapped_line_supplies_one_range_per_display_row() {
        let buffer = Buffer::new("abcdefghijkl\n12.34");
        let mut map = DisplayMap::default();
        map.rebuild(&buffer, Some(6));
        let cursor = drag(&buffer, &map, (0, 2), (2, 4));
        assert_eq!(cursor.selected_or_line(&buffer), "cd\nij\n.3");
        let cursor = drag(&buffer, &map, (0, 8), (1, 8));
        assert_eq!(
            cursor.selections(),
            [Selection::caret(5), Selection::caret(12)]
        );
    }

    #[test]
    fn a_rectangle_leaves_folded_text_and_interline_blocks_alone() {
        let mut buffer = Buffer::new("abc {\nprivate\n} ok\nxyz");
        let mut map = DisplayMap {
            folds: vec![Folded {
                start_row: 0,
                end_row: 2,
                inner: 5..14,
            }],
            lenses: vec![0, 3],
            blocks: vec![(0, 2)],
            ..Default::default()
        };
        map.rebuild(&buffer, None);
        let mut cursor = drag(&buffer, &map, (1, 1), (map.total - 1, 14));
        assert_eq!(cursor.selected_or_line(&buffer), "bc {\nyz");
        cursor.insert(&mut buffer, "!");
        assert_eq!(buffer.text(), "a!\nprivate\n} ok\nx!");
    }
}
