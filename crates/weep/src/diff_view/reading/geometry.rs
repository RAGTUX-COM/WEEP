use super::{
    find::Matches, DiffView, DisplayLine, Metrics, Pane, Reader, Row, TextEditor, Viewport,
};
use crate::{
    editor::{
        self,
        selection_shape::{self, Span},
    },
    skin,
    theme::Theme,
};
use gpui::{
    canvas, fill, point, prelude::*, px, size, Bounds, FocusHandle, Pixels, Point, ScrollHandle,
    TextLayout, Window,
};
use std::{ops::Range, rc::Rc};
use weep_text::Buffer;

fn expanded_line(buffer: &Buffer, row: usize) -> Option<DisplayLine> {
    buffer
        .rope()
        .line(row)
        .chunks()
        .any(|chunk| chunk.contains('\t'))
        .then(|| DisplayLine::new(&buffer.line(row)))
}

fn display_byte(buffer: &Buffer, row: usize) -> impl Fn(usize) -> usize + '_ {
    let source = buffer.rope().line(row);
    let expanded = expanded_line(buffer, row);
    let ascii = source.len_bytes() == source.len_chars();
    move |column| match &expanded {
        Some(line) => line.display_byte_for_char(column),
        None if ascii => column,
        None => source.char_to_byte(column),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    line: usize,
    byte: usize,
}

impl Position {
    fn new(text: &TextEditor, offset: usize) -> Self {
        let p = text.buffer.offset_to_point(offset);
        let byte = display_byte(&text.buffer, p.row);
        Self {
            line: p.row,
            byte: byte(p.column),
        }
    }
}

struct Selection {
    pane: Pane,
    anchor: Position,
    head: Position,
    focus: FocusHandle,
    matches: Option<Matches>,
}

impl Matches {
    pub(super) fn line(&self, row: usize, mut mark: impl FnMut(usize, usize, bool)) {
        let start = self.buffer.line_to_char(row);
        let end = start + self.buffer.line_len(row);
        let first = self.ranges.partition_point(|r| r.end <= start);
        let hits = &self.ranges[first..];
        if hits.first().is_none_or(|r| r.start > end) {
            return;
        }
        let byte = display_byte(&self.buffer, row);
        for hit in hits.iter().take_while(|r| r.start <= end) {
            mark(
                byte(hit.start.saturating_sub(start)),
                byte(hit.end.min(end) - start),
                hit.end > end,
            );
        }
    }
}

impl Reader {
    fn selection(&self, matches: Option<Matches>) -> Selection {
        let s = self.text.selection();
        let head = Position::new(&self.text, s.head);
        Selection {
            pane: self.pane,
            anchor: if s.is_empty() {
                head
            } else {
                Position::new(&self.text, s.anchor)
            },
            head,
            focus: self.focus.clone(),
            matches,
        }
    }
}

pub(super) struct Hit {
    pub row: Row,
    byte: usize,
}

impl Hit {
    pub fn offset(&self, text: &TextEditor) -> usize {
        let row = self.row.line.min(text.buffer.line_count() - 1);
        let col = if let Some(line) = expanded_line(&text.buffer, row) {
            line.char_for_display_byte(self.byte)
        } else {
            let source = text.buffer.rope().line(row);
            source
                .byte_to_char(self.byte.min(source.len_bytes()))
                .min(text.buffer.line_len(row))
        };
        text.buffer.line_to_char(row) + col
    }
}

struct Line {
    row: Row,
    bounds: Bounds<Pixels>,
    origin: Pixels,
    layout: TextLayout,
    span: Option<Span>,
    hits: Vec<Span>,
    caret: Option<Pixels>,
}

impl Line {
    fn hit(&self, x: Pixels) -> Hit {
        let byte = self.layout.line_layout_for_index(0).map_or(0, |line| {
            crate::text_rows::closest_byte(&line.unwrapped_layout, x - self.origin)
        });
        Hit {
            row: self.row,
            byte,
        }
    }

    fn select(&mut self, s: &Selection, space: Pixels, window: &Window) {
        if self.row.pane != s.pane {
            return;
        }
        let row = self.row.line;
        let (start, end) = (s.anchor.min(s.head), s.anchor.max(s.head));
        let selected = start.line <= row && row <= end.line;
        if !selected && s.matches.is_none() {
            return;
        }
        let line = self.layout.line_layout_for_index(0);
        let x = |byte: usize| {
            self.origin
                + line
                    .as_ref()
                    .map_or(px(0.), |l| l.unwrapped_layout.x_for_index(byte))
        };
        if let Some(matches) = &s.matches {
            matches.line(row, |a, b, newline| {
                let right = x(b) + if newline { space } else { px(0.) };
                self.hits.push(Span {
                    left: skin::snap(window, x(a).into()),
                    right: skin::snap(window, right.into()),
                });
            });
        }
        if !selected {
            return;
        }
        if row == s.head.line {
            self.caret = Some(x(s.head.byte));
        }
        let a = if row == start.line {
            x(start.byte)
        } else {
            self.origin
        };
        let b = if row == end.line {
            x(end.byte)
        } else {
            x(self.layout.len()) + space
        };
        let left = skin::snap(window, a.into());
        let right = skin::snap(window, b.into());
        self.span = (left < right).then_some(Span { left, right });
    }
}

#[derive(Default)]
pub(in super::super) struct Screen {
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
    lines: [Vec<Line>; 2],
    height: Pixels,
    selection: Option<Selection>,
    focused: bool,
    radius: f32,
    caret_width: Pixels,
}

impl Screen {
    pub(super) fn limit_drag(&self, dy: Pixels) -> Pixels {
        dy.clamp(
            (self.bounds.top() - self.clip.top()).min(px(0.)),
            (self.bounds.bottom() - self.clip.bottom()).max(px(0.)),
        )
    }

    pub(super) fn page(&self) -> usize {
        (f32::from(self.clip.size.height) / f32::from(self.height).max(1.)).max(1.) as usize
    }

    pub(super) fn at(&self, p: Point<Pixels>) -> Option<(Hit, bool)> {
        self.lines
            .iter()
            .flatten()
            .find(|line| line.bounds.contains(&p))
            .map(|line| {
                let x = f32::from(p.x);
                let inside = line.span.is_some_and(|s| s.left <= x && x < s.right);
                (line.hit(p.x), inside)
            })
    }

    pub(super) fn near(&self, pane: Pane, p: Point<Pixels>) -> Option<(Hit, Bounds<Pixels>)> {
        let lines = &self.lines[usize::from(pane.right())];
        let line = lines
            .iter()
            .filter(|l| l.row.pane == pane)
            .min_by_key(|l| (p.y - l.bounds.center().y).abs())?;
        Some((line.hit(p.x), line.bounds))
    }

    fn paint(&self, column: usize, index: usize, theme: &Theme, window: &mut Window) {
        let lines = &self.lines[column];
        let line = &lines[index];
        let y = line.bounds.top();
        for hit in &line.hits {
            let bounds = Bounds::new(
                point(px(hit.left), y),
                size(px(hit.right - hit.left), self.height),
            );
            window.paint_quad(fill(bounds, theme.search_result_bg));
        }
        if let Some(span) = line.span {
            let neighbor = |i| -> Option<Span> {
                let other: &Line = lines.get(i)?;
                let s = other.span?;
                let (above, below) = if i < index {
                    (other, line)
                } else {
                    (line, other)
                };
                (window.pixel_snap(above.bounds.bottom()) == window.pixel_snap(below.bounds.top())
                    && s.left <= span.right
                    && span.left <= s.right)
                    .then_some(s)
            };
            let piece = selection_shape::between(
                span,
                index.checked_sub(1).and_then(neighbor),
                neighbor(index + 1),
                self.radius,
                self.height.into(),
            );
            let color =
                if self.focused || self.selection.as_ref().is_some_and(|s| s.matches.is_some()) {
                    theme.selection_focused
                } else {
                    theme.selection
                };
            editor::paint_selection_piece(&piece, y, self.height, color, window);
        }
        if let Some(x) = line.caret.filter(|_| self.focused) {
            let x = px(skin::snap(window, x.into()));
            let caret = Bounds::new(point(x, y), size(self.caret_width, self.height));
            window.paint_quad(fill(caret, theme.editor_caret));
        }
    }
}

impl DiffView {
    pub(in super::super) fn start_screen(
        &self,
        view: &Rc<Viewport>,
        m: &Metrics,
        cx: &gpui::App,
    ) -> impl IntoElement + use<> {
        let view = view.clone();
        let selection = self
            .reading
            .as_ref()
            .filter(|r| Rc::ptr_eq(&r.viewport, &view))
            .map(|r| r.selection(self.find.highlights(r, cx)));
        let height = px(m.diff_row);
        let radius = m.selection_radius;
        let caret_width = px(m.caret_width);
        canvas(
            move |bounds, window, _| {
                let mut screen = view.screen.borrow_mut();
                for lines in &mut screen.lines {
                    lines.clear();
                }
                screen.bounds = bounds;
                screen.clip = window.content_mask().bounds.intersect(&bounds);
                screen.height = height;
                screen.radius = radius;
                screen.caret_width = caret_width;
                screen.focused = selection
                    .as_ref()
                    .is_some_and(|s| s.focus.is_focused(window));
                screen.selection = selection;
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
    }
}

fn hunk_offset(rows: Range<usize>, height: Pixels, room: Pixels) -> Pixels {
    let gap = (room - height * rows.len() as f32).max(px(0.)) / 2.;
    (height * rows.start as f32 - gap).max(px(0.))
}

impl Viewport {
    pub(in super::super) fn finish_screen(
        &self,
        scroll: &ScrollHandle,
        margin: Pixels,
        m: &Metrics,
        window: &mut Window,
    ) {
        let mut screen = self.screen.borrow_mut();
        let Screen {
            lines,
            selection,
            bounds,
            height,
            ..
        } = &mut *screen;
        if let Some(rows) = self.hunk.take() {
            self.reveal.take();
            let header = px(m.diff_card_header + m.diff_strip + m.diff_card_padding);
            let view = scroll.bounds();
            let top = bounds.top() - header + hunk_offset(rows, *height, view.size.height - header);
            let before = scroll.offset();
            let y = (before.y + view.top() - top).clamp(-scroll.max_offset().y, px(0.));
            if before.y != y {
                scroll.set_offset(point(before.x, y));
                window.request_animation_frame();
            }
        }
        let Some(s) = selection.as_ref() else { return };
        let space = px(self.advance.get());
        let column = &mut lines[usize::from(s.pane.right())];
        for line in column.iter_mut() {
            line.select(s, space, window);
        }
        let Some(rows) = self.reveal.take() else {
            return;
        };
        let top = bounds.top() + *height * rows.start as f32 - px(m.diff_card_header);
        let bottom = bounds.top() + *height * rows.end as f32;
        let strip = px(m.diff_strip);
        let room = (scroll.bounds().size.height - strip * 2.).max(px(0.));
        let before = scroll.offset();
        editor::follow_in(scroll, top, bottom.min(top + room), strip);
        if scroll.offset() != before {
            self.reveal.set(Some(rows));
            window.request_animation_frame();
        }
        if let Some((line, caret)) = column.iter().find_map(|l| Some((l, l.caret?))) {
            let x = editor::scroll_x_to_show(
                self.offset.get().into(),
                (caret - line.origin).into(),
                line.bounds.size.width.into(),
                margin.into(),
            );
            if self.scroll(px(x)) {
                window.request_animation_frame();
            }
        }
    }

    pub(in super::super) fn surface(
        self: &Rc<Self>,
        row: Row,
        layout: TextLayout,
    ) -> impl IntoElement + use<> {
        let collect = self.clone();
        let paint = self.clone();
        let column = usize::from(row.pane.right());
        canvas(
            move |bounds, window, _| {
                let clip = window.content_mask().bounds;
                if bounds.bottom() <= clip.top()
                    || bounds.top() >= clip.bottom()
                    || clip.size.width <= px(0.)
                    || clip.size.height <= px(0.)
                {
                    return None;
                }
                let mut screen = collect.screen.borrow_mut();
                let lines = &mut screen.lines[column];
                let index = lines.len();
                lines.push(Line {
                    row,
                    bounds: Bounds::new(
                        point(clip.left(), bounds.top()),
                        size(clip.size.width, bounds.size.height),
                    ),
                    origin: bounds.left(),
                    layout,
                    span: None,
                    hits: Vec::new(),
                    caret: None,
                });
                Some(index)
            },
            move |_, index, window, cx| {
                if let Some(index) = index {
                    paint
                        .screen
                        .borrow()
                        .paint(column, index, cx.global::<Theme>(), window);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hunk_centers_below_the_header_without_showing_an_earlier_card() {
        let offset = |rows| hunk_offset(rows, px(20.), px(200.));
        assert_eq!(offset(0..1), px(0.));
        assert_eq!(offset(3..6), px(0.));
        assert_eq!(offset(20..22), px(320.));
        assert_eq!(offset(20..35), px(400.));
    }

    #[test]
    fn source_columns_round_trip_through_expanded_tabs_and_multibyte_glyphs() {
        let text = TextEditor::new("a\r\n\t🍎\tКазань Cafe\u{301}\t\n🍎 Cafe\u{301}\n");
        for i in 0..=text.buffer.len_chars() {
            let p = Position::new(&text, i);
            let hit = Hit {
                row: Row {
                    pane: Pane::New,
                    line: p.line,
                },
                byte: p.byte,
            };
            assert_eq!(hit.offset(&text), i);
        }
    }

    #[test]
    fn hits_inside_a_glyph_and_past_a_long_line_stay_on_that_line() {
        let prefix = "x".repeat(8192);
        let text = TextEditor::new(&format!("я\n{prefix}🍎\nnext"));
        let row = Row {
            pane: Pane::New,
            line: 1,
        };
        let hit = |byte| Hit { row, byte }.offset(&text);
        let apple = text.buffer.line_to_char(1) + prefix.len();
        assert_eq!(Position::new(&text, apple + 1).byte, prefix.len() + 4);
        assert_eq!(hit(prefix.len() + 2), apple);
        assert_eq!(hit(usize::MAX), apple + 1);
    }
}
