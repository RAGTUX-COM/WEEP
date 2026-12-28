use super::{App, CardRows, Context, DiffRow, DiffView, Pane, Reader, Row, SplitRows, Window};
use crate::keymap::hint_for;
use weep_text::Point;

impl SplitRows {
    pub(super) fn has_preview(&self, edit: usize) -> bool {
        self.previews.iter().any(|p| p.edit == edit)
    }

    fn adjacent_pane(&self, from: Pane, forward: bool) -> Option<Pane> {
        let changes = self.paired.iter().filter_map(|row| match row {
            DiffRow::Pair {
                marker: Some(m), ..
            } if m.opens() => Some(Pane::Index(m.edit)),
            _ => None,
        });
        let mut previous = None;
        for pane in [Pane::Old, Pane::New].into_iter().chain(changes) {
            if forward && previous == Some(from) && pane != from {
                return Some(pane);
            }
            if !forward && pane == from {
                return previous;
            }
            previous = Some(pane);
        }
        None
    }

    fn destination(&self, pane: Pane, from: Option<Row>) -> usize {
        if !pane.in_file() {
            return 0;
        }
        let mut at = 0;
        for row in &self.paired {
            match row {
                DiffRow::Pair {
                    old,
                    new,
                    marker,
                    changed,
                    ..
                } => {
                    let matched = match from {
                        None => *changed,
                        Some(Row {
                            pane: Pane::Index(edit),
                            ..
                        }) => marker.is_some_and(|m| m.edit == edit),
                        Some(src) => src
                            .pane
                            .side(old, new)
                            .is_some_and(|s| s.number == src.line + 1),
                    };
                    if matched {
                        return at;
                    }
                    if let Some(side) = pane.side(old, new) {
                        at = side.number;
                    }
                }
                DiffRow::Fold(fold) => {
                    let (start, other) = if pane.right() {
                        (fold.new, fold.old)
                    } else {
                        (fold.old, fold.new)
                    };
                    if let Some(Row { line, .. }) = from.filter(|r| r.pane.in_file()) {
                        if (other..other + fold.len).contains(&line) {
                            return start + (line - other);
                        }
                    }
                    at = start + fold.len;
                }
            }
        }
        0
    }
}

impl DiffView {
    pub(in super::super) fn pane_hint(&self, rows: &CardRows, cx: &App) -> Option<String> {
        let CardRows::Split(rows) = rows else {
            return None;
        };
        let pane = self.reading.as_ref()?.pane;
        let label = match rows.adjacent_pane(pane, true)? {
            Pane::New => "right side",
            Pane::Index(_) => "staged lines",
            Pane::Old => return None,
        };
        hint_for(cx, "focus-next").map(|key| format!("{key} for {label}"))
    }

    pub(in super::super) fn read_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stops.split.is_focused(window) {
            self.focus_text(Pane::Old, None, window, cx);
        }
    }

    fn focus_text(
        &mut self,
        pane: Pane,
        from: Option<(Row, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let card = self.cursor?;
        let key = self.cursor_key()?;
        let CardRows::Split(rows) = self.rows.get(&key)? else {
            return None;
        };
        let row = rows.destination(pane, from.map(|p| p.0));
        let column = from
            .filter(|(r, _)| r.pane.in_file() && pane.in_file())
            .map_or(0, |(_, c)| c);
        let reader = Reader::new(&key, pane, rows, cx)?;
        self.enter_card(card, None);
        reader.focus.focus(window, cx);
        self.reading = Some(reader);
        self.move_reader(
            |text, _| text.set_cursor(text.buffer.point_to_offset(Point::new(row, column))),
            cx,
        );
        Some(())
    }

    pub(super) fn step_text(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.switch_text(forward, window, cx).is_none() {
            self.exit_text(forward, window, cx);
        }
    }

    fn switch_text(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let reader = self.reading.as_ref()?;
        let CardRows::Split(rows) = self.rows.get(&reader.key)? else {
            return None;
        };
        let from = (reader.row(), reader.text.cursor_point().column);
        let next = rows.adjacent_pane(reader.pane, forward)?;
        if let Pane::Index(edit) = next {
            if !rows.has_preview(edit) {
                self.toggle_index(self.cursor?, edit)?;
            }
        }
        self.focus_text(next, Some(from), window, cx)
    }

    pub(super) fn leave_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .reading
            .as_ref()
            .is_some_and(|r| !r.text.selection().is_empty())
        {
            self.move_reader(|text, _| text.set_cursor(text.cursor()), cx);
            return;
        }
        self.exit_text(false, window, cx);
    }

    fn exit_text(&mut self, to_list: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.reading = None;
        self.docs.current = None;
        if to_list {
            self.focus_handle.focus(window, cx);
        } else {
            self.stops.split.focus(window, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::rows;
    use super::*;
    use crate::diff_view::gutter::{Mark, Marker};

    #[test]
    fn tab_follows_the_pair_across_a_gap_and_into_folded_context() {
        let old: String = (0..100).map(|i| format!("row {i}\n")).collect();
        let new = old.replace("row 36\n", "fee\nrow 36\n");
        let rows = rows(&old, &new);
        assert_eq!(rows.destination(Pane::Old, None), 36);
        for line in [1, 35, 36, 37, 45, 98] {
            let other = line + usize::from(line >= 36);
            assert_eq!(
                rows.destination(
                    Pane::New,
                    Some(Row {
                        pane: Pane::Old,
                        line
                    })
                ),
                other
            );
            assert_eq!(
                rows.destination(
                    Pane::Old,
                    Some(Row {
                        pane: Pane::New,
                        line: other
                    })
                ),
                line
            );
        }
        assert_eq!(
            rows.destination(
                Pane::Old,
                Some(Row {
                    pane: Pane::New,
                    line: 36
                })
            ),
            36
        );
    }

    #[test]
    fn each_staged_block_gets_one_stop_even_when_it_spans_several_rows() {
        use Pane::*;
        let mut rows = rows("a\nb\nc\nd", "a\nb\nc\nd");
        let mut lines = rows.paired.iter_mut();
        for (i, edit) in [0, 0, 1, 2].into_iter().enumerate() {
            let Some(DiffRow::Pair { marker, .. }) = lines.next() else {
                panic!()
            };
            *marker = Some(Marker {
                edit,
                style: Mark::Line {
                    added: edit == 1,
                    first: i != 1,
                    last: i != 0,
                },
            });
        }
        let stops = [Old, New, Index(0), Index(2)];
        assert_eq!(rows.adjacent_pane(Old, false), None);
        assert_eq!(rows.adjacent_pane(Index(2), true), None);
        for pair in stops.windows(2) {
            assert_eq!(rows.adjacent_pane(pair[0], true), Some(pair[1]));
            assert_eq!(rows.adjacent_pane(pair[1], false), Some(pair[0]));
        }
        assert_eq!(
            rows.destination(
                New,
                Some(Row {
                    pane: Index(2),
                    line: 0
                })
            ),
            3
        );
    }
}
