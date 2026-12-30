use super::{CardRows, DiffRow, DiffView, Skin, SplitRows};
use gpui::Context;
use std::{ops::Range, path::PathBuf};
use weep_git::Change;

#[derive(Default)]
pub(super) struct Pending {
    pub path: Option<PathBuf>,
    pub hunk: Option<Range<usize>>,
}

impl Pending {
    pub fn cancel_hunk(&mut self) {
        if self.hunk.take().is_some() {
            self.path = None;
        }
    }
}

impl DiffView {
    pub(crate) fn reveal_hunk(&mut self, lines: Range<usize>, cx: &mut Context<Self>) {
        if Skin::current(cx) == Skin::Fleet {
            self.pending.hunk = Some(lines);
            cx.notify();
        }
    }

    pub(super) fn prepare_hunk(&mut self) {
        if self.pending.hunk.is_none() || self.pending.path.is_some() {
            return;
        }
        let Some(source) = self.cursor.and_then(|ix| self.sources.get(ix)) else {
            self.pending.hunk = None;
            return;
        };
        let key = &source.key;
        if self.reads.loading(key) {
            return;
        }
        if let (Some(lines), Some(CardRows::Split(rows)), Some(diff)) = (
            self.pending.hunk.take(),
            self.rows.get(key),
            self.docs.shown.get(key),
        ) {
            rows.viewport.hunk.set(rows.hunk_rows(&diff.changes, lines));
        }
    }
}

impl SplitRows {
    fn hunk_rows(&self, changes: &[Change], lines: Range<usize>) -> Option<Range<usize>> {
        // Git includes an unterminated line when it gains or loses its LF.
        // The side-by-side view can pair that line and mark only what follows.
        let hunk = changes.iter().position(|c| {
            c.new.end.min(self.new_lines) == lines.end
                && (c.new.start == lines.start
                    || (lines.end == self.new_lines && c.new.start.abs_diff(lines.start) == 1))
        })?;
        let mut y = 0;
        let mut previews = self.previews.iter().peekable();
        let mut start = None;
        for (i, row) in self.paired.iter().enumerate() {
            if start.is_some() && !matches!(row, DiffRow::Pair { changed: true, .. }) {
                break;
            }
            while let Some(p) = previews.next_if(|p| p.before == i) {
                y += p.lines.len();
            }
            if matches!(row, DiffRow::Pair { hunk: Some(ix), .. } if *ix == hunk) {
                start = Some(y);
            }
            y += row.height();
        }
        Some(start?..y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::{staged, Side};
    use weep_git::line_hunks;

    #[test]
    fn canceling_before_git_replies_prevents_both_the_card_and_the_jump() {
        let mut pending = Pending {
            path: Some("example.rs".into()),
            hunk: Some(23..25),
        };
        pending.cancel_hunk();
        assert!(pending.path.is_none() && pending.hunk.is_none());
        pending.path = Some("other.rs".into());
        pending.cancel_hunk();
        assert_eq!(pending.path, Some("other.rs".into()));
    }

    #[test]
    fn a_git_hunk_including_a_line_ending_points_at_the_visual_change() {
        let hunks = weep_git::parse_hunks("@@ -1 +1,2 @@\n-a\n+a\n+b\n");
        let (rows, changes) = DiffView::split_rows(
            Some("a"),
            Some("a\nb\n"),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        assert_eq!(rows.hunk_rows(&changes, 0..2), Some(1..2));
    }

    fn split(old: &str, new: &str, git: bool) -> (SplitRows, Vec<Change>) {
        let hunks = line_hunks(old, new);
        DiffView::split_rows(
            Some(old),
            Some(new),
            git.then_some(hunks.as_slice()),
            vec![],
            vec![],
            Skin::Fleet,
        )
    }

    #[test]
    fn a_deletion_uses_its_old_rows_at_the_start_middle_and_end() {
        for git in [false, true] {
            let (rows, changes) = split("x\ny\na\nz\nb\nc\nend", "a\nb\nc", git);
            assert_eq!(rows.hunk_rows(&changes, 0..0), Some(0..2));
            assert_eq!(rows.hunk_rows(&changes, 1..1), Some(3..4));
            assert_eq!(rows.hunk_rows(&changes, 3..3), Some(6..7));
            assert_eq!(rows.hunk_rows(&changes, 2..3), Some(6..7));
            assert_eq!(rows.hunk_rows(&changes, 2..2), None);
            assert_eq!(rows.hunk_rows(&changes, 1..2), None);
        }
    }

    #[test]
    fn a_replacement_includes_the_old_lines_before_its_first_matched_line() {
        let (rows, changes) = split("a\nb\nc\nreturn old\nz", "a\nreturn new\nz", false);
        assert_eq!(rows.hunk_rows(&changes, 1..2), Some(1..4));
        assert_eq!(rows.hunk_rows(&changes, 1..1), None);
    }

    #[test]
    fn the_final_newline_does_not_hide_the_last_change() {
        for git in [false, true] {
            for (old, new, lines, want) in [
                ("a\nb", "", 0..0, 0..2),
                ("a\nb\n", "", 0..0, 0..2),
                ("a\nb", "a\n", 1..1, 1..2),
                ("a", "a\nb\n", 1..2, 1..2),
                ("a", "a\nb\n", 0..2, 1..2),
                ("a", "a\n", 0..1, 1..2),
                ("a\n", "a", 0..1, 1..2),
            ] {
                let (rows, changes) = split(old, new, git);
                assert_eq!(
                    rows.hunk_rows(&changes, lines),
                    Some(want),
                    "{old:?} -> {new:?}"
                );
            }
        }
    }

    #[test]
    fn a_jump_counts_folded_context_and_open_index_lines() {
        let text: String = (0..60).map(|i| format!("row {i}\n")).collect();
        let other = text.replace("row 47\n", "changed\n");
        let (mut rows, changes) = split(&text, &other, false);
        let target = rows.hunk_rows(&changes, 47..48).unwrap();
        assert!(target.start < 47);
        rows.previews.push(staged::Preview {
            before: 1,
            edit: 0,
            lines: vec![Side {
                number: 2,
                text: "index".into(),
                spans: vec![],
            }],
        });
        let shifted = rows.hunk_rows(&changes, 47..48).unwrap();
        assert_eq!(shifted.start, target.start + 1);
        for row in &mut rows.paired {
            if let DiffRow::Fold(fold) = row {
                fold.open = true;
            }
        }
        assert_eq!(rows.hunk_rows(&changes, 47..48), Some(48..49));
    }
}
