use super::fold_key;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use weep_search::{result_rows, FileMatches, ResultLayout, ResultRow};

/// Row indices change when a file is added or an ancestor is folded.
#[derive(Clone, Debug)]
pub(crate) enum Location {
    Header(PathBuf),
    Context {
        path: PathBuf,
        row: usize,
    },
    Hit {
        path: PathBuf,
        row: usize,
        start: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenMode {
    Preview,
    Open,
    Split,
}

impl OpenMode {
    pub fn confirm(split: bool) -> Self {
        if split {
            Self::Split
        } else {
            Self::Open
        }
    }

    pub fn click(event: &gpui::ClickEvent) -> Self {
        if !event.modifiers().shift && event.click_count() == 1 {
            Self::Preview
        } else {
            Self::confirm(event.modifiers().shift)
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OpenMatch {
    pub path: PathBuf,
    pub row: usize,
    pub range: Range<usize>,
    pub mode: OpenMode,
}

#[derive(Default)]
pub(crate) struct Tree {
    pub rows: Vec<ResultRow>,
    pub layout: ResultLayout,
    pub occurrence: usize,
    pub collapsed: HashSet<PathBuf>,
    cursor: usize,
}

impl Tree {
    pub fn selected(&self) -> Option<&ResultRow> {
        self.rows.get(self.cursor)
    }

    pub fn cursor(&self) -> Option<usize> {
        self.selected().map(|_| self.cursor)
    }

    /// In context view each file row is followed by one row per source line.
    pub fn context_header(&self, first: usize) -> Option<usize> {
        match self.rows.get(first)? {
            ResultRow::Source { line, .. } => Some(first - line - 1),
            ResultRow::File { .. }
                if matches!(self.rows.get(first + 1), Some(ResultRow::Source { .. })) =>
            {
                Some(first)
            }
            _ => None,
        }
    }

    pub fn hit_number(&self) -> Option<usize> {
        self.selected()?.number(self.occurrence)
    }

    pub fn select(&mut self, index: usize) {
        self.cursor = index.min(self.rows.len().saturating_sub(1));
        self.occurrence = 0;
    }

    pub fn target(&self, files: &[FileMatches], mode: OpenMode) -> Option<OpenMatch> {
        let (file, line, range) = self.selected()?.position(self.occurrence)?;
        let file = &files[file];
        let line = &file.lines[line];
        Some(OpenMatch {
            path: file.path.clone(),
            row: line.row,
            range: line.ranges.get(range).cloned().unwrap_or(0..0),
            mode,
        })
    }

    pub fn activate(
        &mut self,
        files: &[FileMatches],
        root: &Path,
        mode: OpenMode,
    ) -> Option<OpenMatch> {
        if let Some(key) = fold_key(files, self.selected()?) {
            self.toggle(files, root, key);
            return None;
        }
        self.target(files, mode)
    }

    pub fn location(&self, files: &[FileMatches]) -> Option<Location> {
        let row = self.selected()?;
        if let Some((file, line, range)) = row.position(self.occurrence) {
            let file = &files[file];
            let line = &file.lines[line];
            let path = file.path.clone();
            let row = line.row;
            Some(match line.ranges.get(range) {
                Some(hit) => Location::Hit {
                    path,
                    row,
                    start: hit.start,
                },
                None => Location::Context { path, row },
            })
        } else {
            fold_key(files, row).map(Location::Header)
        }
    }

    pub fn rebuild(&mut self, files: &[FileMatches], root: &Path, location: Option<Location>) {
        self.rows = result_rows(files, root, self.layout, &|p| self.collapsed.contains(p));
        (self.cursor, self.occurrence) = location
            .and_then(|loc| self.find(files, loc))
            .unwrap_or_default();
    }

    fn find(&self, files: &[FileMatches], location: Location) -> Option<(usize, usize)> {
        let (path, row, start) = match location {
            Location::Header(path) => {
                return self
                    .rows
                    .iter()
                    .position(|row| match row {
                        ResultRow::Folder { dir, .. } => *dir == path,
                        ResultRow::File { file, .. } => files[*file].path == path,
                        _ => false,
                    })
                    .map(|i| (i, 0))
            }
            Location::Context { path, row } => (path, row, None),
            Location::Hit { path, row, start } => (path, row, Some(start)),
        };
        let target = files.iter().position(|f| f.path == path)?;
        // An edit may remove the current hit. Prefer a neighbour
        // on the same line, then the nearest line of this file.
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, result)| {
                let (file, line, range) = result.position(0)?;
                if file != target {
                    return None;
                }
                let at = &files[file].lines[line];
                if start.is_none() && at.row == row {
                    return Some(((0, 0), (i, 0)));
                }
                let start = start.unwrap_or_default();
                let occurrence = if self.layout.context {
                    at.ranges
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, r)| r.start.abs_diff(start))
                        .map_or(0, |(k, _)| k)
                } else {
                    0
                };
                let byte = at.ranges.get(range + occurrence)?.start;
                Some((
                    (at.row.abs_diff(row), byte.abs_diff(start)),
                    (i, occurrence),
                ))
            })
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, pos)| pos)
    }

    /// The fields and Next/Previous Occurrence visit matches only. The list
    /// itself still walks headers and stops at the ends.
    pub fn next_hit(&self, files: &[FileMatches], forward: bool) -> Option<(usize, usize)> {
        let n = self.rows.len();
        if let Some(ResultRow::Source { file, line, .. }) = self.selected() {
            let count = files[*file].lines[*line].ranges.len();
            if forward && self.occurrence + 1 < count {
                return Some((self.cursor, self.occurrence + 1));
            }
            if !forward && self.occurrence > 0 {
                return Some((self.cursor, self.occurrence - 1));
            }
        }
        (1..=n).find_map(|d| {
            let i = if forward {
                (self.cursor + d) % n
            } else {
                (self.cursor + n - d) % n
            };
            match self.rows[i] {
                ResultRow::Match { .. } => Some((i, 0)),
                ResultRow::Source { file, line, .. } => {
                    let last = files[file].lines[line].ranges.len().checked_sub(1)?;
                    Some((i, if forward { 0 } else { last }))
                }
                _ => None,
            }
        })
    }

    pub fn advance(&mut self, files: &[FileMatches], forward: bool) -> bool {
        let Some((cursor, occurrence)) = self.next_hit(files, forward) else {
            return false;
        };
        self.cursor = cursor;
        self.occurrence = occurrence;
        true
    }

    /// Left folds a branch or moves up. Right unfolds or enters it.
    pub fn branch(&mut self, files: &[FileMatches], root: &Path, right: bool) {
        let Some(row) = self.selected() else { return };
        let depth = row.depth();
        if let Some(key) = fold_key(files, row) {
            if self.collapsed.contains(&key) == right {
                self.toggle(files, root, key);
                return;
            }
        }
        if right {
            let next = self.cursor + 1;
            if self.rows.get(next).is_some_and(|r| r.depth() > depth) {
                self.select(next);
            }
        } else if let Some(parent) = self.rows[..self.cursor]
            .iter()
            .rposition(|r| r.depth() < depth)
        {
            self.select(parent);
        }
    }

    pub fn toggle(&mut self, files: &[FileMatches], root: &Path, key: PathBuf) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key.clone());
        }
        self.rebuild(files, root, Some(Location::Header(key)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_search::{GrepOptions, GrepQuery};

    fn files() -> Vec<FileMatches> {
        let query = GrepQuery::new("x", GrepOptions::default()).unwrap();
        ["src/one", "src/two"]
            .map(|p| FileMatches {
                path: Path::new("project").join(p),
                lines: query.search_text("x x"),
            })
            .into()
    }

    #[test]
    fn opening_after_an_earlier_file_is_removed_follows_the_path_and_byte_range() {
        let files = files();
        let root = Path::new("project");
        let mut tree = Tree::default();
        tree.rebuild(&files, root, None);
        assert!(tree.target(&files, OpenMode::Preview).is_none());
        tree.select(5);
        let location = tree.location(&files);
        let files = &files[1..];
        tree.rebuild(files, root, location);
        for mode in [OpenMode::Preview, OpenMode::Open, OpenMode::Split] {
            let at = tree.target(files, mode).unwrap();
            assert_eq!(at.path, root.join("src/two"));
            assert_eq!(at.row, 0);
            assert_eq!(at.range, 2..3);
            assert_eq!(at.mode, mode);
        }
        tree.branch(files, root, false);
        tree.branch(files, root, false);
        assert!(tree.target(files, OpenMode::Open).is_none());
    }

    #[test]
    fn a_scrolled_excerpt_keeps_its_own_file_even_after_folding_a_sibling() {
        let root = Path::new("project");
        let mut files = files();
        files[1].lines = GrepQuery::new("x", GrepOptions::default())
            .unwrap()
            .search_text("x\nx x\nx");
        let mut tree = Tree::default();
        tree.layout.context = true;
        tree.rebuild(&files, root, None);
        assert_eq!(tree.context_header(1), Some(0));
        assert_eq!(tree.context_header(5), Some(2));
        tree.toggle(&files, root, files[0].path.clone());
        assert_eq!(tree.context_header(0), None);
        assert_eq!(tree.context_header(1), Some(1));
        assert_eq!(tree.context_header(4), Some(1));
        tree.layout.grouped = true;
        tree.rebuild(&files, root, None);
        assert_eq!(tree.context_header(0), None);
        let last = tree.rows.len() - 1;
        assert_eq!(tree.context_header(last), Some(last - 3));
    }

    #[test]
    fn occurrences_wrap_past_headers_and_skip_folded_files() {
        let mut tree = Tree::default();
        let files = files();
        assert_eq!(tree.next_hit(&files, true), None);
        let root = Path::new("project");
        tree.rebuild(&files, root, None);
        assert_eq!(tree.next_hit(&files, true), Some((1, 0)));
        assert_eq!(tree.next_hit(&files, false), Some((5, 0)));
        tree.branch(&files, root, false);
        assert_eq!(tree.next_hit(&files, true), Some((2, 0)));
        tree.branch(&files, root, true);
        tree.branch(&files, root, true);
        assert_eq!(tree.cursor(), Some(1));
        tree.select(2);
        assert_eq!(tree.next_hit(&files, true), Some((4, 0)));
        tree.branch(&files, root, false);
        assert_eq!(tree.cursor(), Some(0));
    }

    #[test]
    fn editing_the_selected_hit_keeps_the_other_one_on_that_line() {
        let root = Path::new("project");
        for context in [false, true] {
            let mut files = files();
            let mut tree = Tree::default();
            tree.layout.context = context;
            tree.rebuild(&files, root, None);
            tree.advance(&files, false);
            assert_eq!(tree.hit_number(), Some(4));
            let selected = tree.location(&files);
            files[1].lines[0].ranges.pop();
            tree.rebuild(&files, root, selected);
            assert_eq!(tree.hit_number(), Some(3));
            assert_eq!(tree.occurrence, 0);
        }
    }

    #[test]
    fn refreshing_keeps_context_rows_and_moves_lost_hits_to_hits() {
        let query = GrepQuery::new(
            "x",
            GrepOptions {
                context: 2,
                ..Default::default()
            },
        )
        .unwrap();
        let mut files = files();
        let root = Path::new("project");
        files[0].lines = query.search_text("before\nx\nand x");
        let mut tree = Tree::default();
        tree.layout.context = true;
        tree.rebuild(&files, root, None);
        tree.select(1);
        let context = tree.location(&files);
        tree.advance(&files, true);
        let hit = tree.location(&files);
        assert_eq!(tree.hit_number(), Some(1));
        files[0].lines = query.search_text("before\nremoved\nand x");
        tree.rebuild(&files, root, hit);
        assert_eq!(tree.hit_number(), Some(1));
        assert_eq!(tree.cursor(), Some(3));
        tree.rebuild(&files, root, context);
        assert_eq!(tree.hit_number(), None);
        assert_eq!(tree.cursor(), Some(1));
    }

    #[test]
    fn stepping_keeps_individual_hits_when_sharing_a_row() {
        let root = Path::new("project");
        let mut files = files();
        let options = GrepOptions {
            context: 1,
            ..Default::default()
        };
        let query = GrepQuery::new("x", options).unwrap();
        files[0].lines = query.search_text("a\nx x\nb");
        let mut tree = Tree::default();
        tree.layout.context = true;
        tree.rebuild(&files, root, None);
        assert_eq!(tree.hit_number(), None);
        tree.select(1);
        assert_eq!(tree.hit_number(), None);
        for expected in [(2, 0), (2, 1), (5, 0), (5, 1), (2, 0)] {
            assert!(tree.advance(&files, true));
            assert_eq!((tree.cursor, tree.occurrence), expected);
        }
        assert_eq!(tree.hit_number(), Some(1));
        for expected in [(5, 1), (5, 0), (2, 1)] {
            assert!(tree.advance(&files, false));
            assert_eq!((tree.cursor, tree.occurrence), expected);
        }
        let at = tree.location(&files);
        assert_eq!(tree.hit_number(), Some(2));
        tree.layout.context = false;
        tree.rebuild(&files, root, at);
        assert!(matches!(
            tree.selected(),
            Some(ResultRow::Match {
                file: 0,
                range: 1,
                ..
            })
        ));
        let at = tree.location(&files);
        tree.layout.context = true;
        tree.rebuild(&files, root, at);
        assert_eq!((tree.cursor, tree.occurrence), (2, 1));
        tree.branch(&files, root, false);
        assert_eq!((tree.cursor, tree.occurrence), (0, 0));
    }

    #[test]
    fn a_refresh_and_regroup_keep_the_second_match_on_its_line() {
        let files = files();
        let root = Path::new("project");
        let mut tree = Tree::default();
        tree.rebuild(&files, root, None);
        tree.select(5);
        let at = tree.location(&files);
        tree.layout.grouped = true;
        tree.rebuild(&files, root, at);
        assert_eq!(tree.cursor(), Some(7));
        tree.rebuild(&files[1..], root, tree.location(&files));
        assert!(matches!(
            tree.selected(),
            Some(ResultRow::Match {
                file: 0,
                range: 1,
                ..
            })
        ));
        tree.rebuild(&[], root, tree.location(&files[1..]));
        assert!(tree.selected().is_none());
    }
}
