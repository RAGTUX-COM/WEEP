use super::{DiffView, DisplayLine, Metrics, Pane, Reader, Row, TextEditor, Viewport};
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
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    line: usize,
    byte: usize,
}

impl Position {
    fn new(text: &TextEditor, offset: usize) -> Self {
        let p = text.buffer.offset_to_point(offset);
        let line = DisplayLine::new(&text.buffer.line(p.row));
        Self {
            line: p.row,
            byte: line.display_byte_for_char(p.column),
        }
    }
}

struct Selection {
    pane: Pane,
    anchor: Position,
    head: Position,
    focus: FocusHandle,
}

impl Reader {
    fn selection(&self) -> Selection {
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
        let col = DisplayLine::new(&text.buffer.line(row)).char_for_display_byte(self.byte);
        text.buffer.line_to_char(row) + col
    }
}

struct Line {
    row: Row,
    bounds: Bounds<Pixels>,
    origin: Pixels,
    layout: TextLayout,
    span: Option<Span>,
    caret: Option<Pixels>,
}

impl Line {
    fn hit(&self, x: Pixels) -> Hit {
        let byte = self.layout.line_layout_for_index(0).map_or(0, |line| {
            line.unwrapped_layout.closest_index_for_x(x - self.origin)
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
        if row < start.line || row > end.line {
            return;
        }
        let line = self.layout.line_layout_for_index(0);
        let x = |byte: usize| {
            self.origin
                + line
                    .as_ref()
                    .map_or(px(0.), |l| l.unwrapped_layout.x_for_index(byte))
        };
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
            let color = if self.focused {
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
    ) -> impl IntoElement + use<> {
        let view = view.clone();
        let selection = self
            .reading
            .as_ref()
            .filter(|r| Rc::ptr_eq(&r.viewport, &view))
            .map(Reader::selection);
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
        let Some(s) = selection.as_ref() else { return };
        let space = px(self.advance.get());
        let column = &mut lines[usize::from(s.pane.right())];
        for line in column.iter_mut() {
            line.select(s, space, window);
        }
        let Some(row) = self.reveal.take() else {
            return;
        };
        let y = bounds.top() + *height * row as f32;
        let before = scroll.offset();
        editor::follow_in(
            scroll,
            y - px(m.diff_card_header),
            y + *height,
            px(m.diff_strip),
        );
        if scroll.offset() != before {
            self.reveal.set(Some(row));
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
    fn source_columns_round_trip_through_expanded_tabs_and_multibyte_glyphs() {
        let text = TextEditor::new("a\r\n\t🍎\tКазань Cafe\u{301}\n");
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
}
