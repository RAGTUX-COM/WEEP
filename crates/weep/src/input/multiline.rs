use super::*;
use crate::scrollbar;
use crate::text_rows::{line_rows, Row};
use gpui::{ScrollHandle, WrappedLine};

const MAX_ROWS: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq, gpui::Action)]
#[action(namespace = input, no_json)]
pub(super) struct MoveRow {
    to: Destination,
    select: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    Up,
    Down,
    Start,
    End,
}

pub(super) fn bind_keys(cx: &mut App) {
    use Destination::*;
    let ctx = Some("Multiline");
    let motion = |key, to, select| KeyBinding::new(key, MoveRow { to, select }, ctx);
    cx.bind_keys([
        motion("up", Up, false),
        motion("down", Down, false),
        motion("shift-up", Up, true),
        motion("shift-down", Down, true),
        motion("home", Start, false),
        motion("end", End, false),
        motion("shift-home", Start, true),
        motion("shift-end", End, true),
    ]);
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            motion("cmd-left", Start, false),
            motion("cmd-right", End, false),
            motion("cmd-shift-left", Start, true),
            motion("cmd-shift-right", End, true),
            KeyBinding::new("cmd-up", InputHome, ctx),
            KeyBinding::new("cmd-down", InputEnd, ctx),
            KeyBinding::new("cmd-shift-up", InputSelectHome, ctx),
            KeyBinding::new("cmd-shift-down", InputSelectEnd, ctx),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-home", InputHome, ctx),
            KeyBinding::new("ctrl-end", InputEnd, ctx),
            KeyBinding::new("ctrl-shift-home", InputSelectHome, ctx),
            KeyBinding::new("ctrl-shift-end", InputSelectEnd, ctx),
        ]);
    }
}

impl TextInput {
    pub fn multiline(mut self) -> Self {
        self.multiline = Some(Box::default());
        self
    }

    pub fn is_multiline(&self) -> bool {
        self.multiline.is_some() && !self.masked
    }

    pub fn visible_lines(&self) -> usize {
        self.multiline
            .as_ref()
            .filter(|_| !self.masked)
            .map_or(1, |state| state.visible_lines())
    }

    pub(super) fn reset_motion(&mut self) {
        if let Some(state) = self.multiline.as_mut() {
            state.reset_motion();
        }
    }

    // Typing invalidates the rows immediately. A click or another key can
    // arrive before paint, so resolve it against the new text at the same width.
    pub(super) fn ensure_rows(&mut self, window: &Window, cx: &App) {
        if self.masked
            || self.content.is_empty()
            || self.multiline.as_ref().is_none_or(|s| !s.rows.is_empty())
        {
            return;
        }
        let (text, run, font_size, _) = self.display(window, cx, px(0.));
        let state = self.multiline.as_mut().unwrap();
        let width = (state.width > px(0.)).then_some(state.width);
        let _ = state.shape(text, run, font_size, width, window);
    }

    pub(super) fn move_row(
        &mut self,
        motion: &MoveRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ensure_rows(window, cx);
        let Some(state) = self.multiline.as_ref() else {
            return;
        };
        let Some((at, wrap_side, preferred_x)) = state.destination(self.cursor_offset(), motion.to)
        else {
            return;
        };
        if motion.select {
            self.select_to(at, cx);
        } else {
            self.move_to(at, cx);
        }
        if let Some(state) = self.multiline.as_mut() {
            state.wrap_side = wrap_side;
            state.preferred_x = preferred_x;
        }
    }

    pub(super) fn multiline_element(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.multiline.as_ref().unwrap();
        let m = cx.global::<Metrics>();
        let theme = cx.global::<Theme>();
        let tui = (Skin::current(cx) == Skin::Tui).then(|| Cell::current(cx));
        let height = tui.map_or_else(|| multiline_line_height(m), |cell| cell.h);
        let input = cx.entity();
        let canvas = gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                input.update(cx, |input, cx| {
                    input.paint_rows(bounds, px(height), window, cx)
                });
            },
        )
        .size_full()
        .min_h(px(height * state.count.max(1) as f32))
        .flex_shrink_0();
        let field = div().id("input-rows").size_full().child(canvas);
        scrollbar::scrolling_list(field, &state.scroll)
            .size_full()
            .child(scrollbar::scrollbar(
                "input-scrollbar",
                &state.scroll,
                m.scrollbar_thumb,
                theme,
                m,
            ))
    }
}

impl Row {
    fn hit(&self, x: Pixels) -> (usize, WrapSide) {
        let x = self.left + x;
        let index = crate::text_rows::closest_byte(&self.line, x);
        let at = (self.line_start + index).clamp(self.bytes.start, self.bytes.end);
        let side = if at == self.bytes.end {
            WrapSide::PreviousRow
        } else {
            WrapSide::NextRow
        };
        (at, side)
    }
}

#[derive(Default)]
pub(super) struct Multiline {
    scroll: ScrollHandle,
    count: usize,
    rows: Vec<Row>,
    origin: Point<Pixels>,
    width: Pixels,
    height: Pixels,
    extent: Pixels,
    preferred_x: Option<Pixels>,
    pub(super) wrap_side: WrapSide,
    reveal: bool,
}

impl Multiline {
    fn visible_lines(&self) -> usize {
        self.count.clamp(1, MAX_ROWS)
    }

    pub(super) fn invalidate(&mut self, text: &str) {
        let wrapped = self
            .rows
            .iter()
            .any(|row| row.bytes.start != row.line_start);
        self.rows.clear();
        let hard = text.split('\n').count();
        self.count = if wrapped && !text.is_empty() {
            self.count.max(hard)
        } else {
            hard
        };
        self.reset_motion();
    }

    fn reset_motion(&mut self) {
        self.preferred_x = None;
        self.wrap_side = WrapSide::NextRow;
        self.reveal = true;
    }

    fn shape(
        &mut self,
        text: SharedString,
        run: TextRun,
        font_size: f32,
        width: Option<Pixels>,
        window: &Window,
    ) -> Option<impl IntoIterator<Item = WrappedLine>> {
        let lines = window
            .text_system()
            .shape_text(text, px(font_size), &[run], width, None)
            .ok()?;
        self.rows.clear();
        let mut offset = 0;
        for line in &lines {
            self.rows.extend(line_rows(line, offset));
            offset += line.len() + 1;
        }
        Some(lines)
    }

    fn row_at(&self, at: usize, wrap_side: WrapSide) -> usize {
        let row = self
            .rows
            .partition_point(|r| r.bytes.start <= at)
            .saturating_sub(1);
        if wrap_side == WrapSide::PreviousRow && row > 0 && self.rows[row - 1].bytes.end == at {
            row - 1
        } else {
            row
        }
    }

    fn destination(&self, at: usize, to: Destination) -> Option<(usize, WrapSide, Option<Pixels>)> {
        use Destination::*;
        let i = self.row_at(at, self.wrap_side);
        let row = self.rows.get(i)?;
        Some(match to {
            Start => (row.bytes.start, WrapSide::NextRow, None),
            End => (row.bytes.end, WrapSide::PreviousRow, None),
            Up | Down => {
                let x = self.preferred_x.unwrap_or_else(|| row.x(at));
                let next = if to == Up {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                };
                let (at, wrap_side) = match next.and_then(|n| self.rows.get(n)) {
                    Some(next) => next.hit(x),
                    None if to == Up => (0, WrapSide::NextRow),
                    None => (row.bytes.end, WrapSide::PreviousRow),
                };
                (at, wrap_side, Some(x))
            }
        })
    }

    pub(super) fn hit(&self, point: Point<Pixels>) -> Option<(usize, WrapSide)> {
        let i = ((point.y - self.origin.y) / self.height) as usize;
        let row = self.rows.get(i).or_else(|| self.rows.last())?;
        Some(row.hit(point.x - self.origin.x))
    }

    fn rect(&self, i: usize, from: usize, to: usize) -> Bounds<Pixels> {
        let row = &self.rows[i];
        let x = row.x(from);
        Bounds::new(
            self.origin + point(x, self.height * i as f32),
            size((row.x(to) - x).max(px(0.)), self.height),
        )
    }

    fn selection_rect(
        &self,
        i: usize,
        selection: &Range<usize>,
        newline: Pixels,
    ) -> Option<Bounds<Pixels>> {
        let row = &self.rows[i];
        let hard = row.bytes.end == row.line_start + row.line.len;
        let start = selection.start.max(row.bytes.start);
        let end = selection.end.min(row.bytes.end + usize::from(hard));
        if start >= end {
            return None;
        }
        let mut rect = self.rect(i, start, end);
        if end > row.bytes.end {
            rect.size.width += newline;
        }
        Some(rect)
    }

    pub(super) fn bounds_for_range(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let i = self.row_at(
            range.start,
            if range.is_empty() {
                self.wrap_side
            } else {
                WrapSide::NextRow
            },
        );
        self.rows.get(i)?;
        Some(self.rect(i, range.start, range.end))
    }
}

fn reveal_offset(offset: Pixels, row: usize, h: Pixels, extent: Pixels) -> Pixels {
    let y = h * row as f32;
    offset.max(-y).min((extent - h).max(px(0.)) - y).min(px(0.))
}

impl TextInput {
    fn paint_rows(
        &mut self,
        bounds: Bounds<Pixels>,
        h: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let caret = px(m.caret_width / 2.).max(px(1.));
        let (text, run, font_size, tui) = self.display(window, cx, bounds.size.width - caret);
        let head = self.cursor_offset();
        let hint = self.is_empty();
        let focused = self.focus_handle.is_focused(window);
        let state = self.multiline.as_mut().unwrap();
        let viewport = state.scroll.bounds();
        if self.is_selecting {
            // The input div only receives moves inside it. Keep selecting
            // past the viewport edge so revealing the caret scrolls the field.
            let input = cx.entity();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == gpui::DispatchPhase::Capture && !viewport.contains(&event.position) {
                    input.update(cx, |input, cx| input.on_mouse_move(event, window, cx));
                }
            });
        }
        window.handle_input(
            &self.focus_handle,
            ElementInputHandler::new(viewport, cx.entity()),
            cx,
        );
        let gutter = if state.count > MAX_ROWS || state.scroll.max_offset().y > px(0.) {
            px(tui.map_or(m.scrollbar_thumb_hovered, |cell| cell.w))
        } else {
            px(0.)
        };
        let width = (bounds.size.width - gutter - caret).max(px(1.));
        let Some(lines) = state.shape(text, run, font_size, (!hint).then_some(width), window)
        else {
            return;
        };
        let count = state.rows.len();
        if hint {
            if let Some(row) = state.rows.first_mut() {
                row.bytes = 0..0;
            }
        }
        let resized = state.count != count
            || state.width != width
            || state.height != h
            || state.extent != viewport.size.height;
        state.origin = bounds.origin
            + point(
                px(0.),
                ((bounds.size.height - h * count as f32) / 2.).max(px(0.)),
            );
        state.count = count;
        state.width = width;
        state.height = h;
        state.extent = viewport.size.height;
        let mut redraw = resized;
        if state.reveal || resized {
            let at = state.row_at(head, state.wrap_side);
            let current = state.scroll.offset();
            let y = reveal_offset(current.y, at, h, viewport.size.height);
            state.reveal = false;
            if y != current.y {
                state.scroll.set_offset(point(px(0.), y));
                redraw = true;
            }
        }
        if redraw {
            // A notification during paint cannot invalidate the active window.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        window.with_content_mask(Some(ContentMask { bounds: viewport }), |window| {
            if tui.is_some() {
                window.paint_quad(fill(viewport, theme.input_bg));
            }
            if !self.selected_range.is_empty() {
                let first = ((viewport.top() - state.origin.y) / h) as usize;
                let visible = (viewport.size.height / h).ceil() as usize + 1;
                for i in first..(first + visible).min(state.rows.len()) {
                    if let Some(rect) =
                        state.selection_rect(i, &self.selected_range, px(font_size * 0.4))
                    {
                        window.paint_quad(fill(rect, theme.input_selection));
                    }
                }
            }
            let mut at = state.origin;
            for line in lines {
                let bottom = at.y + line.size(h).height;
                if at.y >= viewport.bottom() {
                    break;
                }
                if bottom > viewport.top() {
                    let _ = line.paint(at, h, TextAlign::Left, None, window, cx);
                }
                at.y = bottom;
            }
            if focused {
                if let Some(mut rect) = state.bounds_for_range(head..head) {
                    let color = if self.vim.is_some() {
                        rect.size.width = px(font_size * 0.6);
                        theme.input_caret.opacity(0.5)
                    } else {
                        rect.size.width = caret;
                        theme.input_caret
                    };
                    window.paint_quad(fill(rect, color));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::LineLayout;
    use std::sync::Arc;

    fn rows() -> Multiline {
        rows_with_tail("ab")
    }

    fn rows_with_tail(tail: &str) -> Multiline {
        let line = |text: &str| {
            Arc::new(LineLayout {
                len: text.len(),
                width: px(10. * text.chars().count() as f32),
                runs: vec![gpui::ShapedRun {
                    font_id: gpui::FontId(0),
                    glyphs: gpui::ShapedGlyphs::from_vec(
                        text.char_indices()
                            .enumerate()
                            .map(|(i, (at, _))| gpui::ShapedGlyph {
                                id: gpui::GlyphId(0),
                                position: point(px(i as f32 * 10.), px(0.)),
                                index: at,
                                is_emoji: false,
                            })
                            .collect(),
                    ),
                }],
                ..Default::default()
            })
        };
        let first = line("A🙂ЯB");
        Multiline {
            rows: vec![
                Row {
                    bytes: 0..5,
                    line_start: 0,
                    line: first.clone(),
                    left: px(0.),
                },
                Row {
                    bytes: 5..8,
                    line_start: 0,
                    line: first,
                    left: px(20.),
                },
                Row {
                    bytes: 9..9,
                    line_start: 9,
                    line: line(""),
                    left: px(0.),
                },
                Row {
                    bytes: 10..10 + tail.len(),
                    line_start: 10,
                    line: line(tail),
                    left: px(0.),
                },
            ],
            origin: point(px(7.), px(-18.)),
            height: px(18.),
            count: 4,
            ..Default::default()
        }
    }

    #[test]
    fn wraps_share_one_byte_boundary_but_blank_lines_have_their_own() {
        let mut state = rows();
        assert_eq!(
            state.hit(point(px(17.), px(3.))),
            Some((7, WrapSide::NextRow))
        );
        assert_eq!(
            state.hit(point(px(48.), px(22.))),
            Some((9, WrapSide::PreviousRow))
        );
        assert_eq!(
            state.hit(point(px(48.), px(-5.))),
            Some((5, WrapSide::PreviousRow))
        );
        assert_eq!(
            state.hit(point(px(7.), px(3.))),
            Some((5, WrapSide::NextRow))
        );
        assert_eq!(
            state.bounds_for_range(5..7).unwrap().origin,
            point(px(7.), px(0.))
        );
        state.wrap_side = WrapSide::PreviousRow;
        assert_eq!(
            state.bounds_for_range(5..5).unwrap().origin,
            point(px(27.), px(-18.))
        );
        assert_eq!(state.row_at(9, WrapSide::PreviousRow), 2);
        assert_eq!(state.row_at(10, WrapSide::PreviousRow), 3);
        state.invalidate("");
        assert_eq!(state.count, 1);
        assert_eq!(state.hit(point(px(48.), px(22.))), None);
    }

    #[test]
    fn the_final_glyph_has_a_left_and_right_half_even_when_multibyte() {
        let state = rows_with_tail("🙂");
        let wrapped = &state.rows[1];
        assert_eq!(wrapped.hit(px(11.)), (7, WrapSide::NextRow));
        assert_eq!(wrapped.hit(px(16.)), (8, WrapSide::PreviousRow));
        let single = &state.rows[3];
        assert_eq!(single.hit(px(3.)), (10, WrapSide::NextRow));
        assert_eq!(single.hit(px(7.)), (14, WrapSide::PreviousRow));
    }

    #[test]
    fn a_selection_at_a_wrap_belongs_to_the_next_row_but_a_caret_can_stay_above() {
        let mut state = rows();
        state.wrap_side = WrapSide::PreviousRow;
        let caret = state.bounds_for_range(5..5).unwrap();
        let selection = state.bounds_for_range(5..7).unwrap();
        assert_eq!(caret.origin, point(px(27.), px(-18.)));
        assert_eq!(selection.origin, point(px(7.), px(0.)));
        assert_eq!(selection.size.width, px(10.));
        assert_eq!(state.destination(5, Destination::Start).unwrap().0, 0);
        state.wrap_side = WrapSide::NextRow;
        assert_eq!(state.destination(5, Destination::End).unwrap().0, 8);
    }

    #[test]
    fn only_a_selected_hard_break_paints_extra_width() {
        let state = rows();
        let rect = |row, range| state.selection_rect(row, &range, px(6.));
        assert!(rect(0, 5..7).is_none());
        assert_eq!(rect(0, 1..7).unwrap().size.width, px(10.));
        assert_eq!(rect(1, 7..9).unwrap().size.width, px(16.));
        assert_eq!(rect(2, 9..10).unwrap().size.width, px(6.));
        assert!(rect(3, 9..10).is_none());
    }

    #[test]
    fn vertical_motion_restores_the_column_after_an_empty_line() {
        use Destination::*;
        let mut state = rows();
        assert_eq!(
            state.destination(1, Down),
            Some((7, WrapSide::NextRow, Some(px(10.))))
        );
        let (blank, _, x) = state.destination(7, Down).unwrap();
        assert_eq!(blank, 9);
        state.preferred_x = x;
        assert_eq!(state.destination(blank, Down).unwrap().0, 11);
        assert_eq!(state.destination(blank, Up).unwrap().0, 7);
        assert_eq!(state.destination(7, Start).unwrap().0, 5);
        assert_eq!(state.destination(7, End).unwrap().0, 8);
    }

    #[test]
    fn blank_lines_count_and_the_eighth_row_scrolls() {
        let mut state = Multiline::default();
        assert_eq!(state.visible_lines(), 1);
        state.invalidate("one\n\n");
        assert_eq!(state.visible_lines(), 3);
        state.invalidate("1\n2\n3\n4\n5\n6\n7\n8");
        assert_eq!(state.count, 8);
        assert_eq!(state.visible_lines(), 7);
        state.invalidate("short");
        assert_eq!(state.visible_lines(), 1);
    }

    #[test]
    fn reveal_moves_only_as_far_as_the_caret_needs() {
        let show = |y, i| reveal_offset(px(y), i, px(18.), px(126.));
        assert_eq!(show(0., 6), px(0.));
        assert_eq!(show(0., 7), px(-18.));
        assert_eq!(show(-20., 4), px(-20.));
        assert_eq!(show(-36., 1), px(-18.));
        assert_eq!(reveal_offset(px(0.), 2, px(22.), px(22.)), px(-44.));
    }
}
