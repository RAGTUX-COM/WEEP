//! The right gutter tracks the index against disk. The surrounding
//! HEAD-to-document change can also contain lines already staged.

use super::{DiffRow, Metrics};
use weep_git::{Change, IndexDiff, PatchHunk, Staging};

/// Distances from the centre divider. Keep the two columns independent:
/// only the right column has to make room for a staging checkbox.
#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub old_width: f32,
    pub old_gap: f32,
    pub arrow_centre: f32,
    pub new_width: f32,
    pub new_end: f32,
    pub text_start: f32,
}

pub(super) fn file_number_width(m: &Metrics, lines: usize, advance: f32) -> f32 {
    let digits = lines.max(1).ilog10() + 1;
    (m.diff_new_number_right - m.diff_card_padding)
        .max((advance * digits as f32).ceil() + m.diff_wash_inset)
}

pub(super) fn digits(rows: &[DiffRow]) -> usize {
    rows.iter()
        .filter_map(|row| match row {
            DiffRow::Pair { old, new, .. } => Some(
                old.as_ref()
                    .map_or(0, |s| s.number)
                    .max(new.as_ref().map_or(0, |s| s.number)),
            ),
            DiffRow::Fold(_) => None,
        })
        .max()
        .unwrap_or(1)
        .ilog10() as usize
        + 1
}

impl Columns {
    pub fn new(m: &Metrics, digits: usize, advance: f32, staging: bool) -> Self {
        let number = (advance * digits as f32).ceil();
        if cfg!(target_os = "windows") {
            let extra = (number - m.diff_number_width).max(0.);
            let old_start = m.diff_old_gutter + extra;
            let old_width = number.max(m.checkbox);
            let insets = if staging { 4. } else { 3. };
            let new_end = insets * m.diff_wash_inset + m.checkbox + extra;
            Self {
                old_width,
                old_gap: old_start - old_width,
                arrow_centre: old_start - m.checkbox / 2.,
                new_width: old_width,
                new_end,
                text_start: new_end + m.diff_number_gap,
            }
        } else {
            let width = m.diff_number_width.max(number);
            let extra = width - m.diff_number_width;
            Self {
                old_width: width,
                old_gap: m.diff_old_number_right,
                arrow_centre: m.diff_old_number_right,
                new_width: width,
                new_end: m.diff_new_number_right + extra,
                text_start: m.diff_new_text_x + extra,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Line {
        added: bool,
        first: bool,
        last: bool,
    },
    Deletion {
        after: bool,
    },
}

pub(super) fn mark_rows(
    rows: &mut [DiffRow],
    changes: &[Change],
    index: &IndexDiff,
    disk: Option<&str>,
    shown: Option<&str>,
) {
    let Some(mut marks) = Marks::new(index, disk, shown) else {
        return;
    };
    let count = rows.len();
    let mut partial = false;
    for (i, row) in rows.iter_mut().enumerate() {
        if let DiffRow::Pair {
            new,
            hunk,
            marker,
            look,
            ..
        } = row
        {
            if let Some(h) = *hunk {
                partial = changes.get(h).and_then(|c| index.staging(c)) == Some(Staging::Partly);
            }
            let mark = marks.at(new.as_ref().map(|side| side.number), i + 1 == count);
            // A staged edit undone on disk can have no HEAD-to-disk checkbox.
            *marker = mark.filter(|_| partial || look.is_none());
        }
    }
}

/// Both the patch and the visible right-hand line numbers are in order.
/// A fold may skip whole hunks. An empty cell consumes no disk line.
pub(super) struct Marks<'a> {
    hunks: &'a [PatchHunk],
    next: usize,
}

impl<'a> Marks<'a> {
    pub(super) fn new(
        index: &'a IndexDiff,
        disk: Option<&str>,
        shown: Option<&str>,
    ) -> Option<Self> {
        let hunks = &index.unstaged.as_ref()?.hunks;
        (shown == disk && !hunks.is_empty()).then_some(Self { hunks, next: 0 })
    }

    pub(super) fn at(&mut self, number: Option<usize>, final_row: bool) -> Option<Mark> {
        let row = number.map_or(self.next, |n| n - 1);
        self.next = number.unwrap_or(row);
        while let Some((hunk, rest)) = self.hunks.split_first() {
            let range = hunk.new_rows();
            if range.is_empty() && range.start == row {
                self.hunks = rest;
                return Some(Mark::Deletion { after: false });
            }
            if range.end <= row {
                self.hunks = rest;
                continue;
            }
            if number.is_some() && range.contains(&row) {
                return Some(Mark::Line {
                    added: hunk.old_len == 0,
                    first: row == range.start,
                    last: row + 1 == range.end,
                });
            }
            // A deletion after the last line may have no following cell.
            return (final_row && range.is_empty() && range.start == self.next)
                .then_some(Mark::Deletion { after: true });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_git::parse_patches;

    #[test]
    fn a_wide_file_or_large_font_never_overlaps_the_code() {
        let m = Metrics::at(1.);
        let c = Columns::new(&m, 6, 14., true);
        assert!(c.old_width >= 84. && c.new_width >= 84.);
        assert!(c.new_end > c.new_width && c.text_start > c.new_end);
        assert!(c.old_gap > 0.);
        assert!(file_number_width(&m, 100_000, 14.) > 84.);
        assert_eq!(file_number_width(&m, 1, 9.), file_number_width(&m, 99, 9.));
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn line_numbers_grow_into_the_gutter_before_moving_the_text() {
        let m = Metrics::at(1.);
        for staging in [false, true] {
            let first = Columns::new(&m, 1, 9., staging);
            assert_eq!(first.text_start, if staging { 45. } else { 39. });
            for digits in [2, 3] {
                let wider = Columns::new(&m, digits, 9., staging);
                assert_eq!(wider.text_start, first.text_start);
                assert_eq!(wider.arrow_centre, first.arrow_centre);
                assert_eq!(
                    wider.old_width + wider.old_gap,
                    first.old_width + first.old_gap
                );
                assert!(wider.new_width >= digits as f32 * 9.);
            }
            let wide = Columns::new(&m, 4, 9., staging);
            assert!(wide.text_start > first.text_start);
            assert_eq!(
                wide.text_start - first.text_start,
                wide.arrow_centre - first.arrow_centre
            );
        }
    }

    fn index(headers: &str) -> IndexDiff {
        let patch = format!("diff --git a/x b/x\n{headers}");
        IndexDiff {
            unstaged: parse_patches(patch.as_bytes()).pop(),
            ..IndexDiff::default()
        }
    }

    #[test]
    fn separate_changes_do_not_duplicate_the_checkbox_in_the_gutter() {
        use super::super::{DiffView, Skin};
        let disk = Some("A\nB\nc\nD");
        let (mut rows, changes) =
            DiffView::split_rows(Some("a\nb\nc\nd"), disk, None, vec![], vec![], Skin::Fleet);
        let mut diff = index("@@ -2 +2 @@\n-b\n+B\n@@ -4 +4 @@\n-d\n+D\n");
        diff.staged = index("@@ -1 +1 @@\n-a\n+A\n").unstaged;
        mark_rows(&mut rows.paired, &changes, &diff, disk, disk);
        let marked: Vec<_> = rows
            .paired
            .iter()
            .filter_map(|row| match row {
                DiffRow::Pair {
                    new: Some(line),
                    marker: Some(_),
                    ..
                } => Some(line.number),
                _ => None,
            })
            .collect();
        assert_eq!(marked, [2]);
    }

    #[test]
    fn unstaged_insertions_and_deletions_need_only_their_own_checkbox() {
        use super::super::{DiffView, Skin};
        let disk = Some("new\na\nb\nd");
        let (mut rows, changes) =
            DiffView::split_rows(Some("a\nb\nc\nd"), disk, None, vec![], vec![], Skin::Fleet);
        let diff = index("@@ -0,0 +1 @@\n+new\n@@ -3 +3,0 @@\n-c\n");
        mark_rows(&mut rows.paired, &changes, &diff, disk, disk);
        assert!(rows.paired.iter().all(|row| !matches!(
            row,
            DiffRow::Pair {
                marker: Some(_),
                ..
            }
        )));
    }

    #[test]
    fn only_the_unstaged_line_in_a_combined_change_is_marked() {
        let mut diff = index("@@ -2 +2 @@\n-pear = 5;\r\n+pear = 7;\r\n");
        diff.staged = index("@@ -1 +1 @@").unstaged;
        let disk = Some("apple = 9;\r\npear = 7;\r\n");
        let mut marks = Marks::new(&diff, disk, disk).unwrap();
        assert_eq!(marks.at(Some(1), false), None);
        assert_eq!(
            marks.at(Some(2), false),
            Some(Mark::Line {
                added: false,
                first: true,
                last: true
            })
        );
        assert_eq!(marks.at(Some(3), true), None);
        assert!(Marks::new(&diff, disk, Some("unsaved")).is_none());
        diff.unstaged = None;
        assert!(Marks::new(&diff, disk, disk).is_none());
    }

    #[test]
    fn folds_skip_hidden_hunks_and_an_insertion_marks_only_real_lines() {
        let diff = index("@@ -5 +5 @@\n@@ -12,0 +13,2 @@");
        let mut marks = Marks::new(&diff, Some(""), Some("")).unwrap();
        assert_eq!(marks.at(Some(1), false), None);
        assert_eq!(marks.at(Some(12), false), None);
        assert_eq!(marks.at(None, false), None);
        assert_eq!(
            marks.at(Some(13), false),
            Some(Mark::Line {
                added: true,
                first: true,
                last: false
            })
        );
        assert_eq!(
            marks.at(Some(14), true),
            Some(Mark::Line {
                added: true,
                first: false,
                last: true
            })
        );
    }

    #[test]
    fn a_deletion_is_a_single_boundary_even_with_several_empty_cells() {
        let diff = index("@@ -1,2 +0,0 @@\n@@ -5 +2,0 @@");
        let mut marks = Marks::new(&diff, Some("a\nb"), Some("a\nb")).unwrap();
        assert_eq!(marks.at(None, false), Some(Mark::Deletion { after: false }));
        assert_eq!(marks.at(None, false), None);
        assert_eq!(marks.at(Some(1), false), None);
        assert_eq!(
            marks.at(Some(2), true),
            Some(Mark::Deletion { after: true })
        );
    }
}
