use super::fold_key;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use weep_search::{result_rows, FileMatches, ResultRow};

/// Row indices change when a file is added or an ancestor is folded.
#[derive(Clone, Debug)]
pub(crate) enum Location {
    Header(PathBuf),
    Hit {
        path: PathBuf,
        row: usize,
        start: usize,
    },
}

#[derive(Default)]
pub(super) struct Tree {
    pub rows: Vec<ResultRow>,
    pub grouped: bool,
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

    pub fn select(&mut self, index: usize) {
        self.cursor = index.min(self.rows.len().saturating_sub(1));
    }

    pub fn location(&self, files: &[FileMatches]) -> Option<Location> {
        let row = self.selected()?;
        if let ResultRow::Match {
            file, line, range, ..
        } = row
        {
            let file = &files[*file];
            let line = &file.lines[*line];
            Some(Location::Hit {
                path: file.path.clone(),
                row: line.row,
                start: line.ranges[*range].start,
            })
        } else {
            fold_key(files, row).map(Location::Header)
        }
    }

    pub fn rebuild(&mut self, files: &[FileMatches], root: &Path, location: Option<Location>) {
        self.rows = result_rows(files, root, self.grouped, &|p| self.collapsed.contains(p));
        self.cursor = location.and_then(|loc| self.find(files, loc)).unwrap_or(0);
    }

    fn find(&self, files: &[FileMatches], location: Location) -> Option<usize> {
        match location {
            Location::Header(path) => self.rows.iter().position(|row| match row {
                ResultRow::Folder { dir, .. } => *dir == path,
                ResultRow::File { file, .. } => files[*file].path == path,
                _ => false,
            }),
            Location::Hit { path, row, start } => {
                let target = files.iter().position(|f| f.path == path)?;
                self.rows.iter().position(|r| {
                    let ResultRow::Match {
                        file, line, range, ..
                    } = r
                    else {
                        return false;
                    };
                    let at = &files[*file].lines[*line];
                    *file == target && at.row == row && at.ranges[*range].start == start
                })
            }
        }
    }

    /// The fields and Next/Previous Occurrence visit matches only. The list
    /// itself still walks headers and stops at the ends.
    pub fn next_hit(&self, forward: bool) -> Option<usize> {
        let n = self.rows.len();
        (1..=n)
            .map(|d| {
                if forward {
                    (self.cursor + d) % n
                } else {
                    (self.cursor + n - d) % n
                }
            })
            .find(|&ix| matches!(self.rows[ix], ResultRow::Match { .. }))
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
                self.cursor = next;
            }
        } else if let Some(parent) = self.rows[..self.cursor]
            .iter()
            .rposition(|r| r.depth() < depth)
        {
            self.cursor = parent;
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
    fn occurrences_wrap_past_headers_and_skip_folded_files() {
        let mut tree = Tree::default();
        assert_eq!(tree.next_hit(true), None);
        let files = files();
        let root = Path::new("project");
        tree.rebuild(&files, root, None);
        assert_eq!(tree.next_hit(true), Some(1));
        assert_eq!(tree.next_hit(false), Some(5));
        tree.branch(&files, root, false);
        assert_eq!(tree.next_hit(true), Some(2));
        tree.branch(&files, root, true);
        tree.branch(&files, root, true);
        assert_eq!(tree.cursor(), Some(1));
        tree.select(2);
        assert_eq!(tree.next_hit(true), Some(4));
        tree.branch(&files, root, false);
        assert_eq!(tree.cursor(), Some(0));
    }

    #[test]
    fn a_refresh_and_regroup_keep_the_second_match_on_its_line() {
        let files = files();
        let root = Path::new("project");
        let mut tree = Tree::default();
        tree.rebuild(&files, root, None);
        tree.select(5);
        let at = tree.location(&files);
        tree.grouped = true;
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
