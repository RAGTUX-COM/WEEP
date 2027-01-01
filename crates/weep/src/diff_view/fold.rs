use super::{CardRows, DiffRow, DiffView, Line, Side, Span, SplitRows};
use gpui::{canvas, div, point, prelude::*, px, AnyElement, AvailableSpace, Context, ElementId};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fold {
    pub old: usize,
    pub new: usize,
    pub len: usize,
    pub open: bool,
}

fn visible(len: usize, top: f32, bottom: f32, height: f32) -> Range<usize> {
    (top / height).floor() as usize..len.min((bottom / height).ceil() as usize)
}

pub(super) struct Snapshot {
    pub text: Box<str>,
    ranges: Vec<Range<usize>>,
    spans: Vec<Span>,
}

impl Snapshot {
    pub fn new(text: &str, lines: &[Line], spans: Vec<Span>) -> Self {
        Self {
            text: text.into(),
            ranges: lines.iter().map(|line| line.start..line.end).collect(),
            spans,
        }
    }

    fn line(&self, row: usize) -> Line<'_> {
        let Range { start, end } = self.ranges[row];
        Line {
            text: &self.text[start..end],
            start,
            end,
        }
    }
}

pub(super) struct ContextLines {
    pub old: Snapshot,
    pub new: Snapshot,
}

impl ContextLines {
    fn row(&self, old: usize, new: usize) -> DiffRow {
        DiffRow::context((
            Some(Side::new(&self.old.line(old), &self.old.spans, old)),
            Some(Side::new(&self.new.line(new), &self.new.spans, new)),
        ))
    }
}

impl DiffRow {
    pub(super) fn height(&self) -> usize {
        match self {
            Self::Fold(f) if f.open => f.len,
            _ => 1,
        }
    }

    pub(super) fn context((old, new): (Option<Side>, Option<Side>)) -> Self {
        Self::Pair {
            old,
            new,
            hunk: None,
            changed: false,
            marker: None,
            look: None,
        }
    }
}

pub(super) fn height(rows: &[DiffRow]) -> usize {
    rows.iter().map(DiffRow::height).sum::<usize>().max(1)
}

impl SplitRows {
    // A staged insertion deleted again on disk has no HEAD-to-disk row.
    // Keep an anchor outside the fold so its index text remains reachable.
    pub(super) fn expose_deletions(&mut self, hunks: &[weep_git::PatchHunk]) {
        let Some(lines) = self.context.as_deref() else {
            return;
        };
        let mut anchors = hunks
            .iter()
            .filter(|h| h.new_len == 0)
            .map(|h| h.new_start)
            .peekable();
        if anchors.peek().is_none() {
            return;
        }
        let mut paired = Vec::with_capacity(self.paired.len());
        for row in self.paired.drain(..) {
            let DiffRow::Fold(mut fold) = row else {
                paired.push(row);
                continue;
            };
            let end = fold.new + fold.len;
            while let Some(at) = anchors.next_if(|&n| n < end) {
                if at < fold.new {
                    continue;
                }
                let skip = at - fold.new;
                if skip == 1 {
                    paired.push(lines.row(fold.old, fold.new));
                } else if skip != 0 {
                    paired.push(DiffRow::Fold(Fold { len: skip, ..fold }));
                }
                paired.push(lines.row(fold.old + skip, at));
                fold.new = at + 1;
                fold.old += skip + 1;
                fold.len -= skip + 1;
            }
            if fold.len == 1 {
                paired.push(lines.row(fold.old, fold.new));
            } else if fold.len != 0 {
                paired.push(DiffRow::Fold(fold));
            }
        }
        self.paired = paired;
    }

    pub(super) fn keep_open(&mut self, prior: &Self) {
        for (now, before) in self.paired.iter_mut().zip(&prior.paired) {
            if let (DiffRow::Fold(fold), DiffRow::Fold(old)) = (now, before) {
                fold.open |=
                    old.open && (fold.old, fold.new, fold.len) == (old.old, old.new, old.len);
            }
        }
    }

    fn reveal(&mut self, row: usize, fold: Fold) -> bool {
        let Some(DiffRow::Fold(current)) = self.paired.get_mut(row) else {
            return false;
        };
        if *current != fold || current.open {
            return false;
        }
        current.open = true;
        true
    }
}

impl DiffView {
    pub(super) fn fold_row(
        &self,
        id: ElementId,
        card: usize,
        row: usize,
        fold: Fold,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let generation = self.load_generation;
        div()
            .id(id)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                if generation != this.load_generation {
                    return;
                }
                let Some(source) = this.sources.get(card) else {
                    return;
                };
                let Some(CardRows::Split(rows)) = this.rows.get_mut(&source.key) else {
                    return;
                };
                if rows.reveal(row, fold) {
                    this.focus_handle.focus(window, cx);
                    this.enter_card(card, None);
                    cx.notify();
                }
            }))
    }

    pub(super) fn fold_lines(
        &self,
        id: ElementId,
        card: usize,
        fold: Fold,
        h: f32,
        cx: &Context<Self>,
        render: impl Fn(&Self, usize, &DiffRow, &Context<Self>) -> AnyElement + 'static,
    ) -> AnyElement {
        self.visible_lines(id, card, fold.len, h, cx, move |this, rows, visible, cx| {
            let CardRows::Split(rows) = rows else {
                return None;
            };
            let lines = rows.context.as_deref()?;
            Some(
                visible
                    .map(|i| {
                        let row = lines.row(fold.old + i, fold.new + i);
                        render(this, i, &row, cx)
                    })
                    .collect(),
            )
        })
    }

    pub(super) fn visible_lines(
        &self,
        id: ElementId,
        card: usize,
        len: usize,
        h: f32,
        cx: &Context<Self>,
        render: impl Fn(&Self, &CardRows, Range<usize>, &mut Context<Self>) -> Option<Vec<AnyElement>>
            + 'static,
    ) -> AnyElement {
        let view = cx.entity();
        let generation = self.load_generation;
        let key = self.sources[card].key.clone();
        let lines = canvas(
            move |bounds, window, cx| {
                let clip = window.content_mask().bounds;
                if !bounds.intersects(&clip) {
                    return None;
                }
                let visible = visible(
                    len,
                    f32::from(clip.top() - bounds.top()),
                    f32::from(clip.bottom() - bounds.top()),
                    h,
                );
                let origin = point(bounds.left(), bounds.top() + px(h * visible.start as f32));
                let mut rows = view.update(cx, |this, cx| {
                    if generation != this.load_generation || this.sources.get(card)?.key != key {
                        return None;
                    }
                    let children = render(this, this.rows.get(&key)?, visible, cx)?;
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .w(bounds.size.width)
                            .whitespace_nowrap()
                            .children(children)
                            .into_any_element(),
                    )
                })?;
                rows.prepaint_as_root(
                    origin,
                    bounds.size.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                Some(rows)
            },
            |_, rows, window, cx| {
                if let Some(mut rows) = rows {
                    rows.paint(window, cx)
                }
            },
        );
        div()
            .id(id)
            .h(px(len as f32 * h))
            .flex_shrink_0()
            .child(lines.size_full())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::{build_rows, lines, Skin};
    use weep_git::LineOp::{Add, Keep, Remove};

    #[test]
    fn unchanged_files_keep_all_lines_without_building_each_row() {
        let text = "kiwi\n".repeat(150_000);
        let (rows, changes) = DiffView::split_rows(
            Some(&text),
            Some(&text),
            Some(&[]),
            vec![],
            vec![],
            Skin::Fleet,
        );
        assert!(changes.is_empty());
        assert_eq!(height(&rows.paired), 150_001);
        assert!(rows.paired.len() <= 3);
    }

    #[test]
    fn a_fold_must_save_at_least_one_row() {
        for (prefix, hidden) in [(0, None), (3, None), (4, None), (5, None), (6, Some(2))] {
            let text = "a\n".repeat(prefix);
            let added = format!("{text}b");
            let (mut rows, _) =
                DiffView::split_rows(Some(&text), Some(&added), None, vec![], vec![], Skin::Fleet);
            let fold = rows.paired.iter().find_map(|r| match r {
                DiffRow::Fold(f) => Some(*f),
                _ => None,
            });
            assert_eq!(fold.map(|f| f.len), hidden, "prefix {prefix}");
            if let Some(f) = fold {
                assert_eq!((f.old, f.new), (1, 1));
                assert_eq!(height(&rows.paired), 7);
                assert!(rows.reveal(1, f));
            }
            assert_eq!(rows.context.is_some(), hidden.is_some());
            assert_eq!(
                height(&rows.paired),
                if prefix == 0 { 1 } else { prefix + 2 }
            );
        }
    }

    #[test]
    fn one_unchanged_line_between_two_runs_of_context_is_visible() {
        let mut ops = (0..16).map(|i| Keep(i, i)).collect::<Vec<_>>();
        ops[0] = Remove(0);
        ops[9] = Remove(9);
        let rows = build_rows(&ops, Skin::Fleet, |_| (None, None));
        assert!(rows.iter().all(|r| matches!(r, DiffRow::Pair { .. })));
    }

    #[test]
    fn opening_the_middle_fold_keeps_both_changes_and_the_other_folds() {
        let mut ops = (0..10).map(|i| Keep(i, i)).collect::<Vec<_>>();
        ops.push(Add(10));
        ops.extend((10..31).map(|i| Keep(i, i + 1)));
        ops.push(Remove(31));
        ops.extend((32..46).map(|i| Keep(i, i)));
        let build = || SplitRows {
            viewport: Default::default(),
            new_lines: 46,
            panes: Vec::new(),
            previews: Vec::new(),
            paired: build_rows(&ops, Skin::Fleet, |_| (None, None)),
            context: None,
        };
        let folds = |r: &SplitRows| {
            r.paired
                .iter()
                .enumerate()
                .filter_map(|(i, row)| match row {
                    DiffRow::Fold(f) => Some((i, *f)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let mut rows = build();
        let mut expected = folds(&rows);
        assert_eq!(expected.len(), 3);
        let (row, fold) = expected[1];
        assert_eq!((fold.old, fold.new, fold.len), (14, 15, 14));
        assert!(!rows.reveal(row, Fold { len: 13, ..fold }));
        assert!(rows.reveal(row, fold));
        assert!(!rows.reveal(row, fold));
        assert!(!rows.reveal(expected[0].0, fold));
        assert_eq!(height(&rows.paired), rows.paired.len() + 13);
        expected[1].1.open = true;
        assert_eq!(folds(&rows), expected);
        let actions = rows
            .paired
            .iter()
            .filter_map(|r| match r {
                DiffRow::Pair { hunk, .. } => *hunk,
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(actions, [0, 1]);
        let mut refreshed = build();
        refreshed.keep_open(&rows);
        assert_eq!(folds(&refreshed), expected);
    }

    #[test]
    fn partial_rows_at_the_edges_are_visible_even_in_a_long_run() {
        let len = 150_000;
        assert_eq!(visible(len, -16., 45., 28.), 0..2);
        assert_eq!(visible(len, 8540., 9100., 28.), 305..325);
        assert_eq!(visible(len, 4199980., 4200200., 28.), 149999..150000);
        let text = "a\r\nяb\r\n\n中!";
        let snap = Snapshot::new(text, &lines(text), Vec::new());
        assert_eq!(snap.line(1).text, "яb");
        assert_eq!(snap.line(2).text, "");
        assert_eq!(snap.line(3).text, "中!");
    }
}
