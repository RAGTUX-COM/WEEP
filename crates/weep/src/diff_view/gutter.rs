//! The right gutter tracks the index against disk. The surrounding
//! HEAD-to-document change can also contain lines already staged.

use super::{DiffRow, Metrics, SplitRows};
use weep_git::{Change, IndexDiff, PatchHunk, Staging};

/// Distances from the centre divider. Keep the two columns independent:
/// only the right column has to make room for a staging checkbox.
#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub numbers: bool,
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
    pub fn fit(half: f32, digits: usize, advance: f32, staging: bool, m: &mut Metrics) -> Self {
        let normal = Self::new(m, digits, advance, staging);
        let edge = (m.diff_old_text_x + normal.old_width + normal.old_gap + m.diff_number_gap)
            .max(m.diff_wash_edge + normal.text_start);
        let text = 8. * advance;
        if half >= edge + text {
            return normal;
        }
        let pad = m.diff_separator;
        let inset = if staging { m.diff_wash_inset } else { pad };
        let digits = (advance * digits as f32).ceil();
        let numbers = half >= inset + digits + 2. * pad + text;
        let controls = if staging {
            m.diff_revert_arrow_width.max(m.checkbox)
        } else {
            0.
        };
        let width = if numbers {
            digits.max(controls)
        } else {
            controls
        };
        m.diff_old_text_x = pad;
        m.diff_wash_edge = pad;
        m.diff_wash_inset = inset;
        m.diff_number_gap = if width > 0. { pad } else { 0. };
        Self {
            numbers,
            old_width: width,
            old_gap: inset,
            arrow_centre: inset + width / 2.,
            new_width: width,
            new_end: inset + width,
            text_start: inset + width + m.diff_number_gap,
        }
    }

    fn new(m: &Metrics, digits: usize, advance: f32, staging: bool) -> Self {
        let number = (advance * digits as f32).ceil();
        if cfg!(target_os = "windows") {
            let extra = (number - m.diff_number_width).max(0.);
            let old_start = m.diff_old_gutter + extra;
            let old_width = number.max(m.checkbox);
            let insets = if staging { 4. } else { 3. };
            let new_end = insets * m.diff_wash_inset + m.checkbox + extra;
            Self {
                numbers: true,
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
                numbers: true,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Marker {
    pub edit: usize,
    pub style: Mark,
}

impl Marker {
    pub fn opens(self) -> bool {
        !matches!(self.style, Mark::Line { added: true, .. })
    }
}

pub(super) fn mark_rows(
    rows: &mut SplitRows,
    changes: &[Change],
    index: &IndexDiff,
    disk: Option<&str>,
    shown: Option<&str>,
) {
    let Some(mut marks) = Marks::new(index, disk, shown) else {
        return;
    };
    rows.expose_deletions(marks.hunks);
    let count = rows.paired.len();
    let mut partial = false;
    for i in 0..count {
        let (before, current) = rows.paired.split_at_mut(i);
        let DiffRow::Pair {
            new,
            hunk,
            marker,
            look,
            ..
        } = &mut current[0]
        else {
            continue;
        };
        if let Some(h) = *hunk {
            partial = changes.get(h).and_then(|c| index.staging(c)) == Some(Staging::Partly);
        }
        let mark = marks.at(new.as_ref().map(|side| side.number), i + 1 == count);
        *marker = mark.filter(|_| partial || look.is_none());
        if partial && hunk.is_none() && new.is_none() && marker.is_none() && look.is_some() {
            *marker = before.last_mut().and_then(continue_marker);
        }
        if let Some(m) = marker.filter(|m| m.opens()) {
            let pane = super::reading::Pane::Index(m.edit);
            if rows.panes.last() != Some(&pane) {
                rows.panes.push(pane);
            }
        }
    }
}

fn continue_marker(above: &mut DiffRow) -> Option<Marker> {
    let DiffRow::Pair {
        marker: Some(m),
        look: Some(look),
        new,
        ..
    } = above
    else {
        return None;
    };
    let Mark::Line {
        added: false, last, ..
    } = &mut m.style
    else {
        return None;
    };
    if !*last {
        return None;
    }
    if new.is_some() {
        look.last_new = true;
    }
    *last = false;
    Some(Marker {
        edit: m.edit,
        style: Mark::Line {
            added: false,
            first: false,
            last: true,
        },
    })
}

/// Both the patch and the visible right-hand line numbers are in order.
/// A fold may skip whole hunks. An empty cell consumes no disk line.
pub(super) struct Marks<'a> {
    hunks: &'a [PatchHunk],
    total: usize,
    next: usize,
}

impl<'a> Marks<'a> {
    pub(super) fn new(
        index: &'a IndexDiff,
        disk: Option<&str>,
        shown: Option<&str>,
    ) -> Option<Self> {
        let hunks = &index.unstaged.as_ref()?.hunks;
        (shown == disk && !hunks.is_empty()).then_some(Self {
            hunks,
            total: hunks.len(),
            next: 0,
        })
    }

    pub(super) fn at(&mut self, number: Option<usize>, final_row: bool) -> Option<Marker> {
        let row = number.map_or(self.next, |n| n - 1);
        self.next = number.unwrap_or(row);
        while let Some((hunk, rest)) = self.hunks.split_first() {
            let edit = self.total - self.hunks.len();
            let range = hunk.new_rows();
            if range.is_empty() && range.start == row {
                self.hunks = rest;
                return Some(Marker {
                    edit,
                    style: Mark::Deletion { after: false },
                });
            }
            if range.end <= row {
                self.hunks = rest;
                continue;
            }
            if number.is_some() && range.contains(&row) {
                return Some(Marker {
                    edit,
                    style: Mark::Line {
                        added: hunk.old_len == 0,
                        first: row == range.start,
                        last: row + 1 == range.end,
                    },
                });
            }
            // A deletion after the last line may have no following cell.
            return (final_row && range.is_empty() && range.start == self.next).then_some(Marker {
                edit,
                style: Mark::Deletion { after: true },
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_git::parse_patches;

    #[test]
    fn a_tight_comparison_gives_the_text_both_sides_of_the_separator() {
        for zoom in [0.8, 1., 1.15, 1.55, 2.] {
            let advance = 9. * zoom;
            let half = 6. * advance;
            let mut m = Metrics::at(zoom);
            let c = Columns::fit(half, 3, advance, false, &mut m);
            let left = half - m.diff_old_text_x - m.diff_number_gap - c.old_gap - c.old_width;
            let right = half - m.diff_wash_edge - c.text_start;
            assert!(left >= 5. * advance && right >= 5. * advance);
            assert!((left - right).abs() <= 1.);
            assert!(!c.numbers);
            let mut m = Metrics::at(zoom);
            let c = Columns::fit(half, 6, advance, true, &mut m);
            assert!(!c.numbers);
            assert!(c.old_width + c.old_gap >= m.diff_revert_arrow_width);
            assert!(c.new_width >= m.checkbox);
            assert!(c.new_end - c.new_width + 0.01 >= m.diff_wash_inset);
            assert!(half - m.diff_wash_edge - c.text_start >= 2. * advance);
        }
    }

    #[test]
    fn a_wider_view_recovers_the_original_gutters_and_line_numbers() {
        let mut m = Metrics::at(1.2);
        let full = Columns::new(&m, 4, 11., true);
        let c = Columns::fit(520., 4, 11., true, &mut m);
        assert!(c.numbers);
        assert_eq!(c.old_gap, full.old_gap);
        assert_eq!(c.new_end, full.new_end);
        assert_eq!(c.text_start, full.text_start);
        let slim = Columns::fit(115., 2, 9., false, &mut m);
        assert!(slim.numbers);
        assert!(slim.text_start < full.text_start);
    }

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
    fn one_mixed_marker_covers_the_missing_rows_of_a_replacement() {
        use super::super::{DiffView, Skin};
        let head = "pear\npair\nadd\nsky\nbright\nlast\n";
        let disk = "pear\nfine\nlast\n";
        let mut diff = index("@@ -2,3 +2 @@\n-add\n-sky\n-bright\n+fine\n");
        diff.staged = index("@@ -2 +1,0 @@\n-pair\n").unstaged;
        let hunks = diff.combined_hunks(head, disk).unwrap();
        let (mut rows, changes) = DiffView::split_rows(
            Some(head),
            Some(disk),
            Some(&hunks),
            vec![],
            vec![],
            Skin::Fleet,
        );
        mark_rows(&mut rows, &changes, &diff, Some(disk), Some(disk));
        let marked: Vec<_> = rows
            .paired
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                matches!(
                    row,
                    DiffRow::Pair {
                        marker: Some(_),
                        ..
                    }
                )
                .then_some(i)
            })
            .collect();
        assert_eq!(marked, [1, 2, 3, 4]);
    }

    #[test]
    fn separate_changes_do_not_duplicate_the_checkbox_in_the_gutter() {
        use super::super::{DiffView, Skin};
        let disk = Some("A\nB\nc\nD");
        let (mut rows, changes) =
            DiffView::split_rows(Some("a\nb\nc\nd"), disk, None, vec![], vec![], Skin::Fleet);
        let mut diff = index("@@ -2 +2 @@\n-b\n+B\n@@ -4 +4 @@\n-d\n+D\n");
        diff.staged = index("@@ -1 +1 @@\n-a\n+A\n").unstaged;
        mark_rows(&mut rows, &changes, &diff, disk, disk);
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
        mark_rows(&mut rows, &changes, &diff, disk, disk);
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
        assert_eq!(marks.at(Some(1), false).map(|m| m.style), None);
        assert_eq!(
            marks.at(Some(2), false).map(|m| m.style),
            Some(Mark::Line {
                added: false,
                first: true,
                last: true
            })
        );
        assert_eq!(marks.at(Some(3), true).map(|m| m.style), None);
        assert!(Marks::new(&diff, disk, Some("unsaved")).is_none());
        diff.unstaged = None;
        assert!(Marks::new(&diff, disk, disk).is_none());
    }

    #[test]
    fn folds_skip_hidden_hunks_and_an_insertion_marks_only_real_lines() {
        let diff = index("@@ -5 +5 @@\n@@ -12,0 +13,2 @@");
        let mut marks = Marks::new(&diff, Some(""), Some("")).unwrap();
        assert_eq!(marks.at(Some(1), false).map(|m| m.style), None);
        assert_eq!(marks.at(Some(12), false).map(|m| m.style), None);
        assert_eq!(marks.at(None, false).map(|m| m.style), None);
        assert_eq!(
            marks.at(Some(13), false).map(|m| m.style),
            Some(Mark::Line {
                added: true,
                first: true,
                last: false
            })
        );
        assert_eq!(
            marks.at(Some(14), true).map(|m| m.style),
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
        assert_eq!(
            marks.at(None, false).map(|m| m.style),
            Some(Mark::Deletion { after: false })
        );
        assert_eq!(marks.at(None, false).map(|m| m.style), None);
        assert_eq!(marks.at(Some(1), false).map(|m| m.style), None);
        assert_eq!(
            marks.at(Some(2), true).map(|m| m.style),
            Some(Mark::Deletion { after: true })
        );
    }
}
