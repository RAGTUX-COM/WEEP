//! What the Search tool shows of a search, as plain values (M10, the
//! search-forms lane; `docs/fleet-probe.md`, "M10 forms: search-forms"):
//!
//! - [`counter`]: the line over the results, in Fleet's words ("8 results in
//!   1 file", "1 results in 1 file", "0 results").
//! - [`result_rows`]: the result tree. Fleet lists a row per *match* (a line
//!   with two matches is two rows, each showing its own); with "Group By:
//!   Folder" a folder row for the workspace heads them, and a folder that
//!   holds more than one matching file gets a row of its own under it.
//! - [`match_window`]: which part of a long line a match row shows, so the
//!   match is in view (Fleet shifts such a line left, with no ellipsis).
//! - [`QueryHistory`]: the queries the field's placeholder offers through
//!   Alt+Up ("Search (Alt+Up for history)"), `go-to-prev-history-item` and
//!   `go-to-next-history-item` in Fleet's keymap.

use crate::grep::{FileMatches, LineMatch};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The line over the results: Fleet's words, its plural always "results"
/// (it printed "1 results in 1 file"), "file" or "files" by the count.
pub fn counter(matches: usize, files: usize) -> String {
    if matches == 0 {
        return "0 results".into();
    }
    let noun = if files == 1 { "file" } else { "files" };
    format!("{matches} results in {files} {noun}")
}

impl crate::grep::Results {
    pub fn counter(&self) -> String {
        if self.truncated() {
            format!("{}+ results", self.count())
        } else {
            counter(self.count(), self.files().len())
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct ResultLayout {
    pub grouped: bool,
    pub context: bool,
}

/// One row of the result tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultRow {
    /// A folder (Group By: Folder): its path relative to the root (empty for
    /// the root itself), its depth and the matches under it.
    Folder {
        dir: PathBuf,
        depth: usize,
        count: usize,
    },
    /// A file: its index in the results and its depth.
    File { file: usize, depth: usize },
    /// A source line in context view, with all its matches (possibly none).
    Source {
        numbers: Range<usize>,
        file: usize,
        line: usize,
        depth: usize,
    },
    /// A match: the file's index, the line's index in it, the match's index
    /// in that line, and the depth of the row.
    Match {
        number: usize,
        file: usize,
        line: usize,
        range: usize,
        depth: usize,
    },
}

impl ResultRow {
    /// File, line and occurrence. Only a source row can hold several hits.
    pub fn position(&self, occurrence: usize) -> Option<(usize, usize, usize)> {
        match *self {
            Self::Match {
                file, line, range, ..
            } => Some((file, line, range)),
            Self::Source { file, line, .. } => Some((file, line, occurrence)),
            _ => None,
        }
    }

    /// One-based in display order. Folding a file leaves its hits in the count.
    pub fn number(&self, occurrence: usize) -> Option<usize> {
        match self {
            Self::Source { numbers, .. } => numbers.clone().nth(occurrence),
            Self::Match { number, .. } => Some(*number),
            _ => None,
        }
    }

    pub fn depth(&self) -> usize {
        match self {
            ResultRow::Folder { depth, .. }
            | ResultRow::File { depth, .. }
            | ResultRow::Source { depth, .. }
            | ResultRow::Match { depth, .. } => *depth,
        }
    }
}

/// The rows the results show: the files in their order (a folder row first
/// for the root and for each folder with more than one matching file, when
/// `layout.grouped`), each followed by its matches unless `collapsed` says
/// so. `collapsed` gets a folder's path relative to the root (empty for the
/// root) or a file's full path.
pub fn result_rows(
    files: &[FileMatches],
    root: &Path,
    layout: ResultLayout,
    collapsed: &dyn Fn(&Path) -> bool,
) -> Vec<ResultRow> {
    let mut rows = Vec::new();
    let mut next = 1;
    let push_file = |rows: &mut Vec<ResultRow>, f: usize, depth: usize, next: &mut usize| {
        rows.push(ResultRow::File { file: f, depth });
        if collapsed(&files[f].path) {
            *next += files[f].count();
            return;
        }
        let depth = depth + 1;
        for (line, matched) in files[f].lines.iter().enumerate() {
            let numbers = *next..*next + matched.ranges.len();
            *next = numbers.end;
            if layout.context {
                rows.push(ResultRow::Source {
                    numbers,
                    file: f,
                    line,
                    depth,
                });
            } else {
                rows.extend(numbers.enumerate().map(|(range, number)| ResultRow::Match {
                    number,
                    file: f,
                    line,
                    range,
                    depth,
                }));
            }
        }
    };
    if !layout.grouped {
        for f in 0..files.len() {
            push_file(&mut rows, f, 0, &mut next);
        }
        return rows;
    }
    if files.is_empty() {
        return rows;
    }
    // Folders in the order of their first file; a folder of one file leaves
    // that file directly under the root.
    let mut dirs: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    let mut order: Vec<PathBuf> = Vec::new();
    for (f, file) in files.iter().enumerate() {
        let dir = file
            .path
            .strip_prefix(root)
            .unwrap_or(&file.path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        if !dirs.contains_key(&dir) {
            order.push(dir.clone());
        }
        dirs.entry(dir).or_default().push(f);
    }
    let total = files.iter().map(FileMatches::count).sum();
    rows.push(ResultRow::Folder {
        dir: PathBuf::new(),
        depth: 0,
        count: total,
    });
    if collapsed(Path::new("")) {
        return rows;
    }
    for dir in order {
        let members = &dirs[&dir];
        if dir.as_os_str().is_empty() || members.len() == 1 {
            for &f in members {
                push_file(&mut rows, f, 1, &mut next);
            }
            continue;
        }
        let count = members.iter().map(|&f| files[f].count()).sum();
        rows.push(ResultRow::Folder {
            dir: dir.clone(),
            depth: 1,
            count,
        });
        if collapsed(&dir) {
            next += count;
            continue;
        }
        for &f in members {
            push_file(&mut rows, f, 2, &mut next);
        }
    }
    rows
}

impl LineMatch {
    pub fn window_around(&self, byte: usize) -> Range<usize> {
        const SIDE: usize = 1024;
        self.text.ceil_char_boundary(byte.saturating_sub(SIDE))
            ..self.text.floor_char_boundary(byte.saturating_add(SIDE))
    }

    /// Bound shaping work even on minified files. Keep any indentation the
    /// query itself matched. The returned range is local to this slice.
    pub fn snippet(&self, hit: &Range<usize>) -> (&str, Range<usize>) {
        let text = &self.text;
        let Range { start, end } = self.window_around(hit.start);
        let prefix = &text[start..hit.start];
        let start = hit.start - prefix.trim_start().len();
        (
            &text[start..end],
            hit.start - start..hit.end.min(end) - start,
        )
    }
}

/// The part of `text` a match row shows when it holds `width` characters:
/// the char offset to start at. A match whose end fits stays at the line's
/// start; one further right moves the line left so the match ends `margin`
/// characters before the row's end (or starts at the row's start when it is
/// longer than the row).
pub fn match_window(
    text: &str,
    range: std::ops::Range<usize>,
    width: usize,
    margin: usize,
) -> usize {
    let start = text.get(..range.start).map_or(0, |s| s.chars().count());
    let end = text.get(..range.end).map_or(start, |s| s.chars().count());
    if width == 0 || end <= width {
        return 0;
    }
    let want = (end + margin).saturating_sub(width);
    want.min(start)
}

/// The query history behind Alt+Up and Alt+Down: the newest last, no
/// repeats, at most `HISTORY_LIMIT` (an estimate: Fleet's own limit was not
/// seen). A query typed on from the last one (or cut back to a prefix of it)
/// replaces it, so typing `Rec`, `Reco`, `Record` keeps one entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryHistory {
    entries: Vec<String>,
    /// While stepping: the entry shown, and the text the field had before.
    cursor: Option<usize>,
    draft: String,
}

pub const HISTORY_LIMIT: usize = 50;

impl QueryHistory {
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// A searched query goes in (stepping ends).
    pub fn record(&mut self, query: &str) {
        self.cursor = None;
        if query.trim().is_empty() {
            return;
        }
        if let Some(last) = self.entries.last() {
            if last == query {
                return;
            }
            if query.starts_with(last.as_str()) || last.starts_with(query) {
                self.entries.pop();
            }
        }
        self.entries.retain(|e| e != query);
        self.entries.push(query.to_string());
        if self.entries.len() > HISTORY_LIMIT {
            let extra = self.entries.len() - HISTORY_LIMIT;
            self.entries.drain(..extra);
        }
    }

    /// Alt+Up: the entry before the one shown (the newest at first), with
    /// `current` (the field's text) kept to come back to. `None` when there
    /// is nothing older.
    pub fn older(&mut self, current: &str) -> Option<&str> {
        let next = match self.cursor {
            None => {
                // The newest entry is what the field already shows after a
                // search: start one further back then.
                let mut ix = self.entries.len().checked_sub(1)?;
                if self.entries[ix] == current {
                    ix = ix.checked_sub(1)?;
                }
                self.draft = current.to_string();
                ix
            }
            Some(ix) => ix.checked_sub(1)?,
        };
        self.cursor = Some(next);
        Some(&self.entries[next])
    }

    /// Alt+Down: the entry after the one shown, then the text the field had
    /// before stepping began. `None` when not stepping.
    pub fn newer(&mut self) -> Option<&str> {
        let ix = self.cursor?;
        if ix + 1 < self.entries.len() {
            self.cursor = Some(ix + 1);
            Some(&self.entries[ix + 1])
        } else {
            self.cursor = None;
            Some(&self.draft)
        }
    }

    /// The entry Alt+Up or Alt+Down put in the field, while stepping: a
    /// search of it does not go into the history again.
    pub fn shown(&self) -> Option<&str> {
        self.cursor.map(|ix| self.entries[ix].as_str())
    }

    /// The field was edited by hand: stepping ends.
    pub fn stop(&mut self) {
        self.cursor = None;
    }
}

/// The link under Goto's "Nothing found" when the search had a filter:
/// Fleet's words, and the fields a click empties (the search then runs
/// again without them). The Search tool in a panel shows no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widen {
    /// "In folder" was set: "Search in the whole project".
    WholeProject,
    /// The file mask was set: "Search without file mask".
    WithoutMask,
    /// Both: "Search without filters".
    WithoutFilters,
}

impl Widen {
    /// What `folder` and `mask` (the fields' text) call for; None with
    /// neither set (Fleet's "Nothing found" stands alone then).
    pub fn of(folder: &str, mask: &str) -> Option<Widen> {
        match (!folder.trim().is_empty(), !mask.trim().is_empty()) {
            (true, true) => Some(Widen::WithoutFilters),
            (true, false) => Some(Widen::WholeProject),
            (false, true) => Some(Widen::WithoutMask),
            (false, false) => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Widen::WholeProject => "Search in the whole project",
            Widen::WithoutMask => "Search without file mask",
            Widen::WithoutFilters => "Search without filters",
        }
    }

    /// Whether a click empties the folder field and the mask field.
    pub fn clears(self) -> (bool, bool) {
        match self {
            Widen::WholeProject => (true, false),
            Widen::WithoutMask => (false, true),
            Widen::WithoutFilters => (true, true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grep::LineMatch;

    #[test]
    fn nothing_found_offers_to_drop_the_filters_set() {
        assert_eq!(Widen::of("", ""), None);
        assert_eq!(Widen::of("  ", ""), None);
        let folder = Widen::of("nope", "").unwrap();
        assert_eq!(folder.label(), "Search in the whole project");
        assert_eq!(folder.clears(), (true, false));
        let mask = Widen::of("", "*.zz").unwrap();
        assert_eq!(mask.label(), "Search without file mask");
        assert_eq!(mask.clears(), (false, true));
        let both = Widen::of("nope", "*.zz").unwrap();
        assert_eq!(both.label(), "Search without filters");
        assert_eq!(both.clears(), (true, true));
    }

    fn file(path: &str, lines: &[(usize, usize)]) -> FileMatches {
        FileMatches {
            path: PathBuf::from(path),
            lines: lines
                .iter()
                .map(|&(row, n)| LineMatch {
                    row,
                    text: "x".repeat(10),
                    ranges: (0..n).map(|i| i..i + 1).collect(),
                })
                .collect(),
        }
    }

    #[test]
    fn counter_in_fleets_words() {
        assert_eq!(counter(8, 1), "8 results in 1 file");
        assert_eq!(counter(1, 1), "1 results in 1 file");
        assert_eq!(counter(21, 8), "21 results in 8 files");
        assert_eq!(counter(0, 0), "0 results");
    }

    #[test]
    fn a_row_per_match() {
        let files = [file("/w/src/main.rs", &[(1, 1), (6, 2)])];
        let rows = result_rows(&files, Path::new("/w"), ResultLayout::default(), &|_| false);
        assert_eq!(rows.len(), 1 + 3);
        assert_eq!(rows[0], ResultRow::File { file: 0, depth: 0 });
        assert_eq!(
            rows[3],
            ResultRow::Match {
                number: 3,
                file: 0,
                line: 1,
                range: 1,
                depth: 1
            }
        );
        let folded = result_rows(&files, Path::new("/w"), ResultLayout::default(), &|p| {
            p == Path::new("/w/src/main.rs")
        });
        assert_eq!(folded.len(), 1);
    }

    #[test]
    fn context_shows_each_line_once_and_keeps_occurrences_addressable() {
        let files = [file("/w/note", &[(2, 0), (3, 2), (4, 1), (5, 0)])];
        let layout = ResultLayout {
            grouped: false,
            context: true,
        };
        let rows = result_rows(&files, Path::new("/w"), layout, &|_| false);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2].position(1), Some((0, 1, 1)));
        assert_eq!(rows[1].number(0), None);
        assert_eq!(rows[2].number(0), Some(1));
        assert_eq!(rows[2].number(1), Some(2));
        assert_eq!(rows[3].number(0), Some(3));
        assert_eq!(files[0].count(), 3);
        assert_eq!(
            result_rows(&files, Path::new("/w"), layout, &|_| true).len(),
            1
        );
    }

    #[test]
    fn folding_keeps_numbers_in_group_order_in_both_views() {
        let files = [
            file("/w/src/one", &[(1, 2)]),
            file("/w/notes", &[(0, 1)]),
            file("/w/src/two", &[(2, 1)]),
            file("/w/tests", &[(0, 2)]),
        ];
        for context in [false, true] {
            let rows = result_rows(
                &files,
                Path::new("/w"),
                ResultLayout {
                    grouped: true,
                    context,
                },
                &|p| p == Path::new("src") || p == Path::new("/w/notes"),
            );
            assert_eq!(rows.iter().find_map(|r| r.number(0)), Some(5));
        }
    }

    #[test]
    fn grouped_by_folder() {
        let grouped = ResultLayout {
            grouped: true,
            context: false,
        };
        // As Fleet showed it: the root's row, a folder of several files with
        // its own row, a lone file in `src` straight under the root.
        let files = [
            file("/w/.git/hooks/a.sample", &[(0, 2)]),
            file("/w/.git/hooks/b.sample", &[(0, 1)]),
            file("/w/src/main.rs", &[(3, 1)]),
            file("/w/Cargo.toml", &[(0, 1)]),
        ];
        let rows = result_rows(&files, Path::new("/w"), grouped, &|_| false);
        assert_eq!(
            rows[0],
            ResultRow::Folder {
                dir: PathBuf::new(),
                depth: 0,
                count: 5
            }
        );
        assert_eq!(
            rows[1],
            ResultRow::Folder {
                dir: PathBuf::from(".git/hooks"),
                depth: 1,
                count: 3
            }
        );
        assert_eq!(rows[2], ResultRow::File { file: 0, depth: 2 });
        assert_eq!(rows[3].depth(), 3);
        let main = rows
            .iter()
            .position(|r| *r == ResultRow::File { file: 2, depth: 1 });
        assert!(main.is_some());
        assert!(rows.contains(&ResultRow::File { file: 3, depth: 1 }));
        // Folding a folder hides its files; folding the root hides all.
        let folded = result_rows(&files, Path::new("/w"), grouped, &|p| {
            p == Path::new(".git/hooks")
        });
        assert!(!folded.contains(&ResultRow::File { file: 0, depth: 2 }));
        let root = result_rows(&files, Path::new("/w"), grouped, &|p| {
            p.as_os_str().is_empty()
        });
        assert_eq!(root.len(), 1);
        assert!(result_rows(&[], Path::new("/w"), grouped, &|_| false).is_empty());
    }

    #[test]
    fn snippets_keep_hits_in_indentation_and_beyond_long_utf8_prefixes() {
        let line = LineMatch {
            row: 0,
            text: format!("\t  {}чай чай", "🍏".repeat(12_000)),
            ranges: vec![],
        };
        let (shown, hit) = line.snippet(&(1..3));
        assert_eq!(&shown[hit], "  ");
        assert!(shown.starts_with("  🍏"));
        let start = line.text.rfind("чай").unwrap();
        let (shown, hit) = line.snippet(&(start..line.text.len()));
        assert_eq!(&shown[hit], "чай");
        assert!(shown.len() < line.text.len());
        let (shown, hit) = line.snippet(&(3..line.text.len()));
        assert_eq!(hit, 0..shown.len());
        assert!(shown.ends_with('🍏'));
    }

    #[test]
    fn long_lines_shift_to_their_match() {
        let text = "index.insert(i, Record::new(i, &format!(\"record-{i}\")));";
        let first = text.find("Record").unwrap();
        assert_eq!(match_window(text, first..first + 6, 40, 4), 0);
        let second = text.find("record").unwrap();
        let start = match_window(text, second..second + 6, 40, 4);
        let end = text[..second + 6].chars().count();
        assert_eq!(start, end + 4 - 40);
        // A match longer than the row starts at the row's start.
        assert_eq!(match_window(text, 2..text.len(), 10, 4), 2);
        // Multi-byte text counts characters.
        assert_eq!(match_window("ééééé x", 11..12, 4, 0), 3);
    }

    #[test]
    fn history_steps_back_and_forth() {
        let mut h = QueryHistory::default();
        h.record("Rec");
        h.record("Record");
        h.record("impl");
        h.record("");
        assert_eq!(h.entries(), ["Record", "impl"]);
        // After a search the field shows the newest: Alt+Up goes one back.
        assert_eq!(h.older("impl"), Some("Record"));
        assert_eq!(h.shown(), Some("Record"));
        assert_eq!(h.older("Record"), None);
        assert_eq!(h.newer(), Some("impl"));
        assert_eq!(h.newer(), Some("impl"));
        assert_eq!(h.newer(), None);
        // From a fresh text: the newest first, and back to that text.
        assert_eq!(h.older("draft"), Some("impl"));
        assert_eq!(h.newer(), Some("draft"));
        // A query searched again moves to the end.
        h.record("Record");
        assert_eq!(h.entries(), ["impl", "Record"]);
        h.stop();
        assert_eq!(h.newer(), None);
    }

    #[test]
    fn history_is_bounded() {
        let mut h = QueryHistory::default();
        for i in 0..(HISTORY_LIMIT + 5) {
            h.record(&format!("q{i}x"));
        }
        assert_eq!(h.entries().len(), HISTORY_LIMIT);
        assert_eq!(h.entries()[0], "q5x");
    }
}
