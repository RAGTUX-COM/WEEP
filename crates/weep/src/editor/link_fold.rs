//! A Markdown link's address folded in the editor
//! (`weep.markdown.foldLinks`, WEEP's own): `[GPUI](https://gpui.rs)` is
//! drawn `[GPUI](…)`, as the JetBrains IDEs fold a link's destination (the
//! owner's request of 2026-12-21, a shot of RustRover). The behaviour only:
//! the mark is WEEP's own `…`, one cell, in the address's colour.
//!
//! The buffer is untouched: an address is hidden in the display line alone
//! (`DisplayLine::with_hidden`), its first char drawn as the mark and the
//! others as nothing, and the rows wrap by what is drawn.
//!
//! A folded address is one place to the carets, as the IDEs' folds are: a
//! caret moved into it comes out at its far side ([`settle`], in every
//! mode of vim too, whose keys move the same carets), so a caret passes
//! over the mark and is never inside hidden text. It opens on a click on
//! its mark, on `editor/expand-folding` with the caret beside it, when the
//! text is edited with a caret beside it (nothing is typed or deleted
//! unseen) and when a selection is put inside it (a find's match). An
//! opened address stays open, wherever the caret goes, until
//! `editor/collapse-folding` with the caret in it; that is the view's own
//! and is not kept between runs. An address over several rows, one of a
//! single char, and those of a table drawn lined up (`md_table`: its room
//! is counted by the whole text) are never folded.

use super::*;

/// What a folded address is drawn as.
pub(super) const MARK: char = '…';

/// A folded address on its row: the row and the address's char columns.
pub(super) type Fold = (usize, Range<usize>);

/// A view's folded addresses, sorted by row and column.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Hidden {
    list: Arc<Vec<Fold>>,
}

impl Hidden {
    pub(super) fn new(list: Vec<Fold>) -> Hidden {
        Hidden {
            list: Arc::new(list),
        }
    }

    /// A row's folded addresses.
    pub(super) fn row(&self, row: usize) -> &[Fold] {
        let start = self.list.partition_point(|h| h.0 < row);
        let rest = &self.list[start..];
        &rest[..rest.partition_point(|h| h.0 == row)]
    }
}

/// Whether two rows fold the same columns.
pub(super) fn same_columns(a: &[Fold], b: &[Fold]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.1 == b.1)
}

/// What a view keeps for its folded addresses.
#[derive(Debug, Default)]
pub(super) struct State {
    /// A place in each address the user opened, moved through the edits.
    open: Vec<usize>,
    /// The text's version and the selections as last settled.
    seen: Option<(u64, Vec<Selection>)>,
    /// The address (its start) whose mark the last hit test was on.
    pub(super) on_mark: Option<usize>,
}

impl State {
    /// Follows the text to `buffer`'s version: whether it was edited since
    /// the last look. The opened places move with it.
    fn follow(&mut self, buffer: &Buffer) -> bool {
        let Some((seen, _)) = &self.seen else {
            return false;
        };
        if *seen == buffer.version() {
            return false;
        }
        match buffer.edits_since(*seen) {
            Some(edits) => {
                for place in &mut self.open {
                    *place = edits.iter().fold(*place, |p, e| e.adjust(p));
                }
            }
            None => self.open.clear(),
        }
        true
    }

    fn is_open(&self, address: &Range<usize>) -> bool {
        self.open
            .iter()
            .any(|p| address.start <= *p && *p <= address.end)
    }
}

/// The addresses of `addresses` (char ranges, sorted) that fold: each on
/// one row that is none of `whole_rows` (sorted), longer than its mark,
/// with none of the `open` places in it.
pub(super) fn folded(
    addresses: &[Range<usize>],
    open: &[usize],
    buffer: &Buffer,
    whole_rows: &[usize],
) -> Vec<Range<usize>> {
    let len = buffer.len_chars();
    addresses
        .iter()
        .filter(|r| r.end <= len && r.end - r.start > 1)
        .filter(|r| !open.iter().any(|p| r.start <= *p && *p <= r.end))
        .filter(|r| {
            let row = buffer.offset_to_point(r.start).row;
            row == buffer.offset_to_point(r.end).row && whole_rows.binary_search(&row).is_err()
        })
        .cloned()
        .collect()
}

/// Folded addresses (each on one row) by row and columns.
pub(super) fn on_rows(folds: &[Range<usize>], buffer: &Buffer) -> Vec<Fold> {
    folds
        .iter()
        .map(|r| {
            let from = buffer.offset_to_point(r.start);
            (from.row, from.column..from.column + (r.end - r.start))
        })
        .collect()
}

/// The selections `now` with none of their ends inside a folded address
/// of `folds`, and the folds (their indexes, sorted) that open instead.
/// `before` is the selections as last settled, `edited` whether the text
/// changed since.
///
/// - After an edit, an address a selection's end is in or beside opens.
/// - A caret inside one goes to its far side, by the way it came.
/// - A selection whose head went inside while its anchor stayed (it was
///   stretched) takes the whole address.
/// - Any other selection reaching inside (one put there) opens it.
pub(super) fn settle(
    folds: &[Range<usize>],
    now: &[Selection],
    before: Option<&[Selection]>,
    edited: bool,
) -> (Vec<Selection>, Vec<usize>) {
    let before = before.filter(|b| b.len() == now.len());
    let mut out = now.to_vec();
    let mut opened = Vec::new();
    for (i, sel) in out.iter_mut().enumerate() {
        let was = before.map(|b| b[i]);
        for (f, r) in folds.iter().enumerate() {
            let inside = |p: usize| r.start < p && p < r.end;
            let beside = |p: usize| r.start <= p && p <= r.end;
            if edited {
                if beside(sel.head) || beside(sel.anchor) {
                    opened.push(f);
                }
                continue;
            }
            if !inside(sel.head) && !inside(sel.anchor) {
                continue;
            }
            let caret = sel.anchor == sel.head;
            let stretched = !inside(sel.anchor) && was.is_some_and(|w| w.anchor == sel.anchor);
            if caret || stretched {
                let forward = was.is_none_or(|w| w.head <= sel.head);
                sel.head = if forward { r.end } else { r.start };
                if caret {
                    sel.anchor = sel.head;
                }
            } else {
                opened.push(f);
            }
        }
    }
    opened.sort_unstable();
    opened.dedup();
    (out, opened)
}

impl EditorView {
    /// The view's folded addresses by row, its carets settled round them
    /// (`sync_map`); none where nothing folds.
    pub(super) fn settle_link_folds(&mut self, cx: &App) -> Vec<Fold> {
        let doc = self.document.read(cx);
        if !self.options.fold_links
            || self.bare
            || self.embed.is_some()
            || doc.language != Some(Language::Markdown)
        {
            self.link_fold.seen = None;
            return Vec::new();
        }
        let buffer = &doc.buffer;
        self.cursor.sync(buffer);
        let edited = self.link_fold.follow(buffer);
        let mut folds = folded(
            &doc.link_addresses(),
            &self.link_fold.open,
            buffer,
            &self.map.no_wrap,
        );
        let now = self.cursor.selections();
        let before = self.link_fold.seen.as_ref().map(|(_, s)| &s[..]);
        let (settled, opened) = settle(&folds, &now, before, edited);
        for f in opened.into_iter().rev() {
            self.link_fold.open.push(folds.remove(f).start);
        }
        if settled != now {
            let primary = self.cursor.primary_order();
            self.cursor.set_selections(buffer, settled, primary);
        }
        self.link_fold.seen = Some((buffer.version(), self.cursor.selections()));
        on_rows(&folds, buffer)
    }

    /// The address the primary caret is in or beside.
    fn link_at_caret(&self, cx: &App) -> Option<Range<usize>> {
        let doc = self.document.read(cx);
        if !self.options.fold_links || doc.language != Some(Language::Markdown) {
            return None;
        }
        let selections = self.cursor.selections();
        let head = selections.get(self.cursor.primary_order())?.head;
        doc.link_addresses()
            .iter()
            .find(|r| r.start <= head && head <= r.end)
            .cloned()
    }

    /// `editor/collapse-folding` on an opened address: it folds again.
    pub(super) fn fold_link_at_caret(&mut self, cx: &App) -> bool {
        let Some(address) = self.link_at_caret(cx) else {
            return false;
        };
        if !self.link_fold.is_open(&address) {
            return false;
        }
        self.link_fold
            .open
            .retain(|p| *p < address.start || *p > address.end);
        true
    }

    /// `editor/expand-folding` beside a folded address: it opens.
    pub(super) fn open_link_at_caret(&mut self, cx: &App) -> bool {
        match self.link_at_caret(cx) {
            Some(address) if !self.link_fold.is_open(&address) => {
                self.link_fold.open.push(address.start);
                true
            }
            _ => false,
        }
    }

    /// A click on a folded address's mark opens it, the caret at its start.
    pub(super) fn open_link(&mut self, start: usize, cx: &App) {
        self.link_fold.open.push(start);
        self.go(cx, |c, b| c.set_cursor(b, start));
    }
}

/// The fold of a row's `folds` that hides column `column`, its mark's
/// column included.
pub(super) fn fold_at(folds: &[Fold], column: usize) -> Option<&Range<usize>> {
    folds
        .iter()
        .map(|f| &f.1)
        .find(|r| r.start <= column && column < r.end)
}

/// How many columns from `from` to `to` are drawn as nothing.
pub(super) fn hidden_between(folds: &[Fold], from: usize, to: usize) -> usize {
    folds
        .iter()
        .map(|(_, r)| {
            let (start, end) = ((r.start + 1).max(from), r.end.min(to));
            end.saturating_sub(start)
        })
        .sum()
}

/// The column that is drawn `cells` columns after column `start`:
/// `hidden_between` the other way. Past a fold, never inside one.
pub(super) fn column_after(folds: &[Fold], start: usize, cells: usize) -> usize {
    let mut column = start + cells;
    for (_, r) in folds {
        let from = (r.start + 1).max(start);
        if from < r.end && from <= column {
            column += r.end - from;
        }
    }
    column
}

/// `runs` with each of `marks` (display byte ranges, in order) a run of
/// its own, made by `mark` from its length.
pub(super) fn style_marks(
    runs: Vec<TextRun>,
    marks: &[Range<usize>],
    mark: impl Fn(usize) -> TextRun,
) -> Vec<TextRun> {
    if marks.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + 2 * marks.len());
    let mut marks = marks.iter().peekable();
    let mut at = 0;
    for run in runs {
        let end = at + run.len;
        while at < end {
            while marks.peek().is_some_and(|m| m.end <= at) {
                marks.next();
            }
            let (stop, in_mark) = match marks.peek() {
                Some(m) if m.start <= at => (m.end.min(end), true),
                Some(m) => (m.start.min(end), false),
                None => (end, false),
            };
            out.push(if in_mark {
                mark(stop - at)
            } else {
                TextRun {
                    len: stop - at,
                    ..run.clone()
                }
            });
            at = stop;
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn an_address_folds_until_it_is_opened() {
        let text = "on [GPUI](https://gpui.rs), x\n[a](b)\n[t](one\ntwo)\n| [c](dd) |\n";
        let buffer = Buffer::new(text);
        let at = |s: &str| {
            let b = text.find(s).unwrap();
            let c = text[..b].chars().count();
            c..c + s.chars().count()
        };
        let all = vec![at("https://gpui.rs"), at("b"), at("one\ntwo"), at("dd")];
        let table = at("dd");
        // One char, two rows: never. A table's row when it is drawn whole.
        assert_eq!(folded(&all, &[], &buffer, &[]), [10..25, table.clone()]);
        assert_eq!(folded(&all, &[], &buffer, &[4]), [10..25]);
        assert!(folded(&all, &[10], &buffer, &[4]).is_empty());
        assert!(folded(&all, &[25], &buffer, &[4]).is_empty());
        assert_eq!(folded(&all, &[9, 26], &buffer, &[4]), [10..25]);
        assert_eq!(on_rows(&[10..25, table], &buffer), [(0, 10..25), (4, 6..8)]);
    }

    #[test]
    fn a_caret_passes_over_a_folded_address() {
        let folds = [10..25];
        let caret = Selection::caret;
        let sel = |anchor, head| Selection { anchor, head };
        let go = |now: Selection, was: Selection| settle(&folds, &[now], Some(&[was]), false);
        // Right from its start, left from its end; the edges are places.
        assert_eq!(go(caret(11), caret(10)), (vec![caret(25)], vec![]));
        assert_eq!(go(caret(24), caret(25)), (vec![caret(10)], vec![]));
        assert_eq!(go(caret(10), caret(9)), (vec![caret(10)], vec![]));
        assert_eq!(go(caret(25), caret(26)), (vec![caret(25)], vec![]));
        // A stretched selection takes it whole, either way.
        assert_eq!(go(sel(5, 11), sel(5, 10)), (vec![sel(5, 25)], vec![]));
        assert_eq!(go(sel(30, 24), sel(30, 25)), (vec![sel(30, 10)], vec![]));
        // A selection put inside (a find's match) opens it.
        assert_eq!(go(sel(12, 16), caret(0)), (vec![sel(12, 16)], vec![0]));
        assert_eq!(go(sel(3, 16), caret(0)), (vec![sel(3, 16)], vec![0]));
        // With nothing to go by, a caret inside goes to the end.
        assert_eq!(settle(&folds, &[caret(12)], None, false).0, [caret(25)]);
        // An edit beside it opens it; one elsewhere does not.
        assert_eq!(settle(&folds, &[caret(25)], None, true).1, [0]);
        assert_eq!(settle(&folds, &[caret(10)], None, true).1, [0]);
        assert!(settle(&folds, &[caret(26)], None, true).1.is_empty());
    }

    #[test]
    fn hidden_columns_count_as_nothing_both_ways() {
        let folds = [(0, 10..25), (0, 30..34)];
        assert_eq!(hidden_between(&folds, 0, 10), 0);
        assert_eq!(hidden_between(&folds, 0, 11), 0);
        assert_eq!(hidden_between(&folds, 0, 25), 14);
        assert_eq!(hidden_between(&folds, 0, 40), 17);
        assert_eq!(hidden_between(&folds, 20, 40), 8);
        for column in [0, 5, 10, 25, 26, 30, 34, 40] {
            let cells = column - hidden_between(&folds, 0, column);
            assert_eq!(column_after(&folds, 0, cells), column, "{column}");
        }
        // The mark's far side is the address's end.
        assert_eq!(column_after(&folds, 0, 11), 25);
        assert_eq!(fold_at(&folds, 10), Some(&(10..25)));
        assert_eq!(fold_at(&folds, 24), Some(&(10..25)));
        assert_eq!(fold_at(&folds, 25), None);
    }

    #[test]
    fn a_folded_line_draws_the_mark_and_maps_past_it() {
        let text = "on [G](https://g.rs), x";
        let folds = [(0, 7..19)];
        let line = DisplayLine::with_hidden(text, 0, 4, &[], 0, &folds);
        assert_eq!(line.text, "on [G](…), x");
        assert_eq!(line.marks, [7..10]);
        // The mark's near side is the address's start, its far side its
        // end; a click there is the caret before the closing parenthesis.
        assert_eq!(line.display_byte_for_char(7), 7);
        assert_eq!(line.display_byte_for_char(19), 10);
        assert_eq!(line.char_for_display_byte(7), 7);
        assert_eq!(line.char_for_display_byte(10), 19);
        assert_eq!(line.char_for_display_byte(11), 20);
        // A wrapped row's later segment, its columns the row's.
        let line = DisplayLine::with_hidden(&text[3..], 3, 4, &[], 3, &folds);
        assert_eq!(line.text, "[G](…), x");
        // The rows wrap by what is drawn.
        assert_eq!(wrap_points(text, 4, 8, &[], 0, &folds), [0, 3, 22]);
        assert_eq!(wrap_points(text, 4, 8, &[], 0, &[]).len(), 4);
    }
}
