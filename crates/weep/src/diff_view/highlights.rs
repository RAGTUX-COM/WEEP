use super::{Metrics, Theme, WordSpan};
use crate::{
    diff_words::{Radii, Word},
    skin, text_rows,
};
use gpui::{canvas, div, prelude::*, px, Div, TextAlign, TextLayout};
use std::{cell::RefCell, rc::Rc};

/// One side of one card. All cells finish prepaint before the first
/// background is painted, so both neighbours have their final wrap positions.
#[derive(Default)]
pub(super) struct Column(Rc<RefCell<Vec<Vec<Word>>>>);

impl Column {
    pub(super) fn continuation(&self, change: usize, m: &Metrics) -> Div {
        let radii = Radii::from(m);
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
                                .filter_map(|w| w.continue_at(change, top, bottom)),
                        );
                    }
                },
                move |_, _, window, _| {
                    let lines = paint.borrow();
                    Word::paint_row(&lines, index, radii, window);
                },
            )
            .absolute()
            .inset_0(),
        )
    }

    pub(super) fn cell(
        &self,
        cell: Div,
        layout: TextLayout,
        change: usize,
        words: &[WordSpan],
        theme: &Theme,
        m: &Metrics,
    ) -> Div {
        let radii = Radii::from(m);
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
                Word::paint_row(&lines, index, radii, window);
            },
        );
        cell.child(background.absolute().size_full())
            .on_children_prepainted(move |_, window, _| {
                let mut lines = measure.borrow_mut();
                let line = &mut lines[index];
                line.clear();
                text_rows::highlight_boxes(
                    &layout,
                    TextAlign::Left,
                    &ranges,
                    point_width,
                    |rect, &(tone, color)| {
                        if let Some(word) = Word::at(change, tone, color, rect, window) {
                            line.push(word);
                        }
                    },
                );
            })
    }
}
