use super::{Metrics, Theme, Tone};
use crate::editor::selection_shape::{between, Piece, Span};
use crate::{editor, skin, text_rows};
use gpui::{
    canvas, div, fill, point, prelude::*, px, Bounds, Corners, Div, Hsla, StyledText, TextAlign,
    Window,
};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// One side of one card. All cells finish prepaint before the first
/// background is painted, so both neighbours have their final wrap positions.
#[derive(Default)]
pub(super) struct Column(Rc<RefCell<Vec<Vec<Word>>>>);

#[derive(Clone, Copy)]
struct Word {
    change: usize,
    tone: Tone,
    color: Hsla,
    span: Span,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Copy)]
struct Radii {
    outer: f32,
    inner: f32,
}

impl Column {
    pub(super) fn continuation(&self, change: usize, m: &Metrics) -> Div {
        let radii = Radii {
            outer: m.diff_word_corner,
            inner: m.diff_word_radius,
        };
        let measure = self.0.clone();
        let paint = self.0.clone();
        let index = measure.borrow().len();
        measure.borrow_mut().push(Vec::new());
        div().child(
            canvas(
                move |bounds, window, _| {
                    let mut lines = measure.borrow_mut();
                    let (above, current) = lines.split_at_mut(index);
                    let top = skin::snap(window, f32::from(bounds.top()));
                    let bottom = skin::snap(window, f32::from(bounds.bottom()));
                    current[0].clear();
                    if let Some(prior) = above.last() {
                        current[0].extend(
                            prior
                                .iter()
                                .filter(|w| w.change == change && w.bottom == top)
                                .map(|w| Word { top, bottom, ..*w }),
                        );
                    }
                },
                move |_, _, window, _| {
                    let lines = paint.borrow();
                    for word in &lines[index] {
                        word.paint(word.piece(&lines, index, radii), window);
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn cell(
        &self,
        cell: Div,
        text: StyledText,
        change: usize,
        words: &[(Range<usize>, Tone)],
        theme: &Theme,
        m: &Metrics,
    ) -> Div {
        let radii = Radii {
            outer: m.diff_word_corner,
            inner: m.diff_word_radius,
        };
        let layout = text.layout().clone();
        let point_width = px(m.diff_marker_width);
        let ranges = words
            .iter()
            .map(|(range, tone)| (range.clone(), (*tone, tone.word(theme))))
            .collect::<Vec<_>>();
        let measure = self.0.clone();
        let paint = self.0.clone();
        let index = measure.borrow().len();
        measure.borrow_mut().push(Vec::new());
        let background = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let clip = window.content_mask().bounds;
                if !bounds.intersects(&clip) {
                    return;
                }
                let lines = paint.borrow();
                for word in &lines[index] {
                    if px(word.top) < clip.bottom() && px(word.bottom) > clip.top() {
                        word.paint(word.piece(&lines, index, radii), window);
                    }
                }
            },
        );
        cell.child(background.absolute().size_full())
            .child(text)
            .on_children_prepainted(move |_, window, _| {
                let mut lines = measure.borrow_mut();
                let line = &mut lines[index];
                line.clear();
                let snap = |p| skin::snap(window, f32::from(p));
                text_rows::highlight_boxes(
                    &layout,
                    TextAlign::Left,
                    &ranges,
                    point_width,
                    |rect, &(tone, color)| {
                        let left = snap(rect.left());
                        let right = snap(rect.right());
                        if left < right {
                            line.push(Word {
                                change,
                                tone,
                                color,
                                span: Span { left, right },
                                top: snap(rect.top()),
                                bottom: snap(rect.bottom()),
                            });
                        }
                    },
                );
            })
    }
}

impl Word {
    fn paint(&self, piece: Piece, window: &mut Window) {
        if piece.concave == [0.; 4] {
            let bounds = Bounds::from_corners(
                point(px(piece.left), px(self.top)),
                point(px(piece.right), px(self.bottom)),
            );
            let [top_left, top_right, bottom_right, bottom_left] = piece.convex.map(px);
            window.paint_quad(fill(bounds, self.color).corner_radii(Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            }));
        } else {
            editor::paint_selection_piece(
                &piece,
                px(self.top),
                px(self.bottom - self.top),
                self.color,
                window,
            );
        }
    }

    fn piece(&self, lines: &[Vec<Word>], index: usize, radii: Radii) -> Piece {
        let neighbour = |y, edge: fn(&Word) -> f32, lines: &[Vec<Word>]| {
            let mut extent: Option<Span> = None;
            for line in lines {
                let start = line.partition_point(|w| {
                    edge(w) < y || (edge(w) == y && w.span.right < self.span.left)
                });
                for w in &line[start..] {
                    if edge(w) != y || w.span.left > self.span.right {
                        break;
                    }
                    if w.change == self.change && w.tone == self.tone {
                        extent.get_or_insert(w.span).right = w.span.right;
                    }
                }
            }
            extent
        };
        let above = neighbour(
            self.top,
            |w| w.bottom,
            &lines[index.saturating_sub(1)..=index],
        );
        let below = neighbour(
            self.bottom,
            |w| w.top,
            &lines[index..lines.len().min(index + 2)],
        );
        let mut piece = between(self.span, above, below, radii.inner, self.bottom - self.top);
        piece.convex = piece.convex.map(|r| r.min(radii.outer));
        piece
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RADII: Radii = Radii {
        outer: 3.,
        inner: 4.,
    };

    fn word(left: f32, right: f32, row: u32) -> Word {
        let top = row as f32 * 28.;
        Word {
            change: 0,
            tone: Tone::Modified,
            color: Hsla::default(),
            span: Span { left, right },
            top,
            bottom: top + 28.,
        }
    }

    #[test]
    fn diagonal_digits_join_in_either_direction() {
        let lines = [
            vec![word(10., 20., 0)],
            vec![word(0., 10., 1)],
            vec![word(10., 20., 2)],
        ];
        let first = lines[0][0].piece(&lines, 0, RADII);
        let middle = lines[1][0].piece(&lines, 1, RADII);
        let last = lines[2][0].piece(&lines, 2, RADII);
        assert_eq!(first.concave, [0., 0., 0., 4.]);
        assert_eq!(middle.convex, [3., 0., 0., 3.]);
        assert_eq!(middle.concave, [0., 4., 4., 0.]);
        assert_eq!(last.concave, [4., 0., 0., 0.]);
    }

    #[test]
    fn separate_changes_gaps_and_other_tones_do_not_join() {
        for next in [
            word(0., 9., 1),
            word(10., 20., 2),
            Word {
                change: 1,
                ..word(10., 20., 1)
            },
            Word {
                tone: Tone::Added,
                ..word(10., 20., 1)
            },
        ] {
            let lines = [vec![word(10., 20., 0)], vec![next]];
            for (i, line) in lines.iter().enumerate() {
                assert_eq!(line[0].piece(&lines, i, RADII).convex, [3.; 4]);
            }
        }
    }

    #[test]
    fn a_wrapped_range_meets_the_next_line_only_at_its_last_row() {
        let lines = [
            vec![word(20., 60., 0), word(0., 40., 1)],
            vec![word(0., 10., 2), word(30., 40., 2)],
        ];
        let middle = lines[0][1].piece(&lines, 0, RADII);
        assert_eq!(middle.convex, [3., 0., 0., 0.]);
        assert_eq!(middle.concave, [0., 4., 0., 0.]);
        assert_eq!(
            lines[1][0].piece(&lines, 1, RADII).concave,
            [0., 4., 0., 0.]
        );
        assert_eq!(
            lines[1][1].piece(&lines, 1, RADII).concave,
            [4., 0., 0., 0.]
        );
    }
}
