//! The right gutter tracks the index against disk. The surrounding
//! HEAD-to-document change can also contain lines already staged.

use weep_git::{IndexDiff, PatchHunk};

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
        // An unsaved document can have different line breaks and offsets.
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

    fn index(headers: &str) -> IndexDiff {
        let patch = format!("diff --git a/x b/x\n{headers}");
        IndexDiff {
            unstaged: parse_patches(patch.as_bytes()).pop(),
            ..IndexDiff::default()
        }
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
