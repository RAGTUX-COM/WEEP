use super::{App, CardRows, Context, DiffRow, DiffView, Pane, Reader, Row, SplitRows, Window};
use crate::keymap::hint_for;
use weep_text::Point;

impl SplitRows {
    fn adjacent_pane(&self, from: Pane, forward: bool) -> Option<Pane> {
        let pos = self.panes.binary_search(&from).ok()?;
        let next = if forward {
            pos + 1
        } else {
            pos.checked_sub(1)?
        };
        self.panes.get(next).copied()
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
            self.focus_text(None, window, cx);
        }
    }

    fn focus_text(
        &mut self,
        step: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let card = self.cursor?;
        let key = self.cursor_key()?;
        let CardRows::Split(rows) = self.rows.get(&key)? else {
            return None;
        };
        let (pane, from) = if let Some(forward) = step {
            let reader = self.reading.as_ref().filter(|r| r.owns(rows))?;
            let next = rows.adjacent_pane(reader.pane, forward)?;
            let from = (reader.row(), reader.text.cursor_point().column);
            (next, Some(from))
        } else {
            (*rows.panes.first()?, None)
        };
        let row = rows.destination(pane, from.map(|p| p.0));
        let column = from
            .filter(|(r, _)| r.pane.in_file() && pane.in_file())
            .map_or(0, |(_, c)| c);
        if let Pane::Index(edit) = pane {
            if rows.preview(edit).is_none() {
                self.toggle_index(card, edit)?;
            }
        }
        let CardRows::Split(rows) = self.rows.get(&key)? else {
            return None;
        };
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
        if self.focus_text(Some(forward), window, cx).is_none() {
            self.exit_text(forward, window, cx);
        }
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
    use crate::diff_view::gutter;
    use weep_git::{parse_patches, IndexDiff};

    #[test]
    fn enter_and_tab_skip_an_empty_file_but_keep_blank_lines() {
        use Pane::*;
        for (old, new, pane) in [("", "start only", New), ("start only", "", Old)] {
            let rows = rows(old, new);
            assert_eq!(rows.panes.first(), Some(&pane));
            let mut text = weep_text::TextEditor::new(&rows.source(pane).unwrap());
            let line = rows.destination(pane, None);
            text.set_cursor(text.buffer.point_to_offset(Point::new(line, 0)));
            text.move_line_end(true);
            assert_eq!(text.selected_text(), "start only");
            assert_eq!(rows.adjacent_pane(pane, true), None);
            assert_eq!(rows.adjacent_pane(pane, false), None);
        }
        assert!(rows("", "").panes.is_empty());
        let rows = rows("\n", "\r\n");
        assert_eq!(rows.panes.first(), Some(&Old));
        assert_eq!(rows.adjacent_pane(Old, true), Some(New));
        assert_eq!(rows.adjacent_pane(New, false), Some(Old));
    }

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
        let text = "a\nb\nc\nd";
        let mut rows = rows(text, text);
        let patch = b"diff --git a/x b/x\n\
            @@ -1,2 +1,2 @@\n-A\n-B\n+a\n+b\n\
            @@ -2,0 +3 @@\n+c\n\
            @@ -3 +4 @@\n-D\n+d\n";
        let index = IndexDiff {
            unstaged: parse_patches(patch).pop(),
            ..IndexDiff::default()
        };
        gutter::mark_rows(&mut rows, &[], &index, Some(text), Some(text));
        let stops = [Old, New, Index(0), Index(2)];
        assert_eq!(rows.panes, stops);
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
