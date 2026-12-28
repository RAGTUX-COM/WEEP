//! `find-in-path` and `replace-in-path`: the Search tool's query over every
//! text file in the workspace. Fleet's stored query has `text`,
//! `caseSensitive`, `words`, `regex`, a `mask` (file patterns), a `path`
//! (a folder to search under) and a `limit` of 100 (its local storage,
//! `docs/fleet-probe.md`); the same fields are here.

use crate::files::sorted_files;
use crate::mask::FileMask;
use regex::{Regex, RegexBuilder};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod refresh;

/// Files past this size are skipped unless `search_big_files` is on
/// (`ff.searchInBigUnindexedFiles`); Fleet's own threshold is not
/// documented, so this is an estimate.
pub const BIG_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GrepOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Comma-separated names or paths under the scope (`*.rs, !tests/**`).
    pub mask: String,
    /// A folder under the root to search in; empty for the whole workspace.
    pub path: String,
    /// `files.exclude`.
    pub exclude: Vec<String>,
    pub search_big_files: bool,
    /// Maximum number of occurrences to list, or 0 for no limit.
    pub limit: usize,
    /// Lines to keep on either side of a match in the result list.
    pub context: usize,
}

#[derive(Clone, Debug)]
pub struct GrepQuery {
    re: Regex,
    mask: FileMask,
    pub options: GrepOptions,
}

/// One result line: its 0-based row, text without the line ending and
/// matched byte ranges. Context lines have no ranges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    pub row: usize,
    pub text: String,
    pub ranges: Vec<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatches {
    pub path: PathBuf,
    pub lines: Vec<LineMatch>,
}

impl FileMatches {
    pub fn count(&self) -> usize {
        self.lines.iter().map(|l| l.ranges.len()).sum()
    }
}

/// A search's results together with the query that found them. They only
/// change together, so acting on a listed match never uses a query built
/// from fields edited since (a newer search still waiting or running).
#[derive(Clone, Debug, Default)]
pub struct Results {
    query: Option<GrepQuery>,
    files: Arc<[FileMatches]>,
    count: usize,
    truncated: bool,
}

impl Results {
    /// Search with the supplied text for open files and disk contents for the rest.
    pub fn search(query: GrepQuery, root: &Path, overrides: &[(PathBuf, String)]) -> Results {
        let open = |path: &Path| {
            overrides
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, text)| text.clone())
        };
        Self::search_with(query, root, &open, &|| false)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// Ask for open text only when a file is reached. Cancellation discards
    /// the whole page, so a stopped search cannot be mistaken for a full one.
    pub fn search_with(
        query: GrepQuery,
        root: &Path,
        open: &dyn Fn(&Path) -> Option<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Results>, String> {
        let start = search_root(root, query.options.path.trim())?;
        let Some((files, truncated)) = query.scan(root, &start, open, cancelled) else {
            return Ok(None);
        };
        Ok(Some(Results {
            query: Some(query),
            count: files.iter().map(FileMatches::count).sum(),
            files: files.into(),
            truncated,
        }))
    }

    pub fn files(&self) -> &[FileMatches] {
        &self.files
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn can_replace_all(&self) -> bool {
        !self.is_empty() && !self.truncated
    }

    /// The query that found them.
    pub fn query(&self) -> Option<&GrepQuery> {
        self.query.as_ref()
    }

    /// The order of the single-match rows in Text Search.
    pub fn occurrences(&self) -> impl Iterator<Item = (&Path, &LineMatch, &Range<usize>)> {
        self.files.iter().flat_map(|file| {
            file.lines.iter().flat_map(move |line| {
                line.ranges
                    .iter()
                    .map(move |range| (file.path.as_path(), line, range))
            })
        })
    }

    /// Files and ranges are both in ascending order.
    pub fn index_from(&self, path: &Path, row: usize, byte: usize) -> Option<usize> {
        self.occurrences()
            .position(|(p, line, range)| (p, line.row, range.start) >= (path, row, byte))
    }

    pub fn to_replace_one(&self, index: usize, replacement: &str) -> Option<Replacement> {
        let (path, line, range) = self.occurrences().nth(index)?;
        let with = self
            .query()?
            .replacement_for(&line.text, range.clone(), replacement);
        Some(Replacement {
            path: path.to_path_buf(),
            row: line.row,
            before: line.text.clone(),
            range: range.clone(),
            with,
        })
    }

    /// A prefix may end in the middle of a file or even a line.
    /// Only a complete result set can be used for Replace All.
    pub fn to_replace(&self) -> Option<(GrepQuery, Arc<[FileMatches]>)> {
        let query = self.query.as_ref().filter(|_| self.can_replace_all())?;
        Some((query.clone(), self.files.clone()))
    }
}

/// One edit expanded against the line the user saw. The same regex can
/// match different text at exactly the same byte offsets after an edit.
#[derive(Clone, Debug)]
pub struct Replacement {
    pub path: PathBuf,
    row: usize,
    before: String,
    range: Range<usize>,
    pub with: String,
}

impl Replacement {
    pub fn changes_text(&self) -> bool {
        self.before[self.range.clone()] != self.with
    }

    pub fn range_in(&self, text: &str) -> Option<Range<usize>> {
        let raw = text.split('\n').nth(self.row)?;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        (line == self.before).then(|| match_chars(text, self.row, &self.range))
    }

    /// Resume after the inserted text, even when it contains the query.
    pub fn end(&self) -> (usize, usize) {
        match self.with.rsplit_once('\n') {
            Some((_, tail)) => (self.row + self.with.matches('\n').count(), tail.len()),
            None => (self.row, self.range.start + self.with.len()),
        }
    }
}

/// An open document takes precedence. On disk, skip binary files, invalid
/// UTF-8 and files larger than `BIG_FILE_BYTES` unless big files are enabled.
pub(crate) fn read_text(
    file: &ignore::DirEntry,
    big: bool,
    open: &dyn Fn(&Path) -> Option<String>,
) -> Option<String> {
    if let Some(text) = open(file.path()) {
        return Some(text);
    }
    if !big
        && file
            .metadata()
            .is_ok_and(|meta| meta.len() > BIG_FILE_BYTES)
    {
        return None;
    }
    let bytes = std::fs::read(file.path()).ok()?;
    if bytes.iter().take(8192).any(|b| *b == 0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Keep the workspace's spelling of a file so an alias in "In folder"
/// cannot bypass unsaved changes when searching or replacing.
fn search_root(root: &Path, scope: &str) -> Result<PathBuf, String> {
    if scope.is_empty() {
        return Ok(root.to_path_buf());
    }
    let path = root.join(scope);
    let target = path.canonicalize().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "Folder or file not found"
        } else {
            "Cannot open folder or file"
        }
    })?;
    let Ok(base) = root.canonicalize() else {
        return Ok(path);
    };
    if let Ok(relative) = target.strip_prefix(&base) {
        return Ok(root.join(relative));
    }
    let parent = base
        .strip_prefix(&target)
        .ok()
        .and_then(|tail| root.ancestors().nth(tail.components().count()))
        .filter(|p| p.canonicalize().is_ok_and(|real| real == target));
    Ok(parent.map(Path::to_path_buf).unwrap_or(path))
}

/// How the folder field spells `path`, a folder inside `root` (the Files
/// tool's "Find in Files..." on a folder): relative to the root with `/`,
/// empty for the root itself; `None` outside it. Fleet wrote `src` for the
/// fixture's `src` ("Ported leftovers: audit-port" in `docs/fleet-probe.md`).
pub fn scope_text(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    Some(
        relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

impl GrepQuery {
    fn capacity(&self) -> usize {
        match self.options.limit {
            0 => usize::MAX,
            limit => limit,
        }
    }

    /// Compiles `pattern` with the options; an empty pattern or a bad regex
    /// is an error with the message the tool shows (empty for an empty pattern).
    pub fn new(pattern: &str, options: GrepOptions) -> Result<GrepQuery, String> {
        if pattern.is_empty() {
            return Err(String::new());
        }
        let mut source = if options.regex {
            pattern.to_string()
        } else {
            regex::escape(pattern)
        };
        let compile = |source: &str| {
            RegexBuilder::new(source)
                .case_insensitive(!options.case_sensitive)
                .build()
                .map_err(|e| {
                    e.to_string()
                        .lines()
                        .last()
                        .unwrap_or("bad pattern")
                        .trim()
                        .to_string()
                })
        };
        // On its own first, as the find bar does.
        let mut re = compile(&source)?;
        if options.whole_word {
            source = format!("(?:^|[^\\w])({source})(?:[^\\w]|$)");
            re = compile(&source)?;
        }
        let mask = FileMask::new(&options.mask)?;
        Ok(GrepQuery { re, mask, options })
    }

    /// The matched byte ranges in one line (the capture for whole words).
    pub fn find_in_line(&self, line: &str) -> Vec<Range<usize>> {
        self.find_up_to(line, usize::MAX)
    }

    fn find_up_to(&self, line: &str, limit: usize) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        if self.options.whole_word {
            let mut start = 0;
            while start <= line.len() && out.len() < limit {
                let Some(caps) = self.re.captures_at(line, start) else {
                    break;
                };
                // A match without a word in it counts as an empty word.
                let whole = caps.get(0).map_or(start, |m| m.end());
                let g = caps.get(1).map_or(whole..whole, |g| g.range());
                if g.is_empty() {
                    // Over one whole character.
                    start = g.end + line[g.end..].chars().next().map_or(1, char::len_utf8);
                    continue;
                }
                // The lookaround consumed a neighbour; resume at the match's end.
                start = g.end;
                out.push(g);
            }
        } else {
            out.extend(
                self.re
                    .find_iter(line)
                    .filter(|m| !m.is_empty())
                    .take(limit)
                    .map(|m| m.range()),
            );
        }
        out
    }

    /// The path is relative to the selected folder, with `/` separators.
    pub fn mask_allows(&self, path: &str) -> bool {
        self.mask.matches(path)
    }

    /// The replacement for one range `find_in_line` found in `line`, with
    /// `$1` groups expanded in regex mode; literal otherwise. The groups are
    /// those of the match where it stands: its neighbours count (`\b`, `^`,
    /// whole words).
    pub fn replacement_for(&self, line: &str, range: Range<usize>, replacement: &str) -> String {
        if !self.options.regex {
            return replacement.to_string();
        }
        // A whole word's match starts at the neighbour before it, and the
        // word is its first group: the pattern's own come after.
        let (from, shift) = if self.options.whole_word {
            let before = line[..range.start].char_indices().next_back();
            (before.map_or(0, |(at, _)| at), 1)
        } else {
            (range.start, 0)
        };
        let caps = self.re.captures_at(line, from);
        match caps.filter(|c| c.get(shift).is_some_and(|m| m.range() == range)) {
            Some(caps) => {
                let mut out = String::new();
                caps.expand(&number_groups(replacement, shift), &mut out);
                out
            }
            None => replacement.to_string(),
        }
    }
}

/// `$1y` → `${1}y`: the regex crate reads `$1y` as a group named `1y`, while
/// Fleet's replacement field means group 1 followed by a `y`. Each number
/// (`${1}` too) goes up by `shift`; `$$` stays (it is a `$`).
fn number_groups(replacement: &str, shift: usize) -> String {
    let mut out = String::with_capacity(replacement.len() + 4);
    let mut rest = replacement;
    while let Some(at) = rest.find('$') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        if let Some(next) = after.strip_prefix('$') {
            out.push_str("$$");
            rest = next;
            continue;
        }
        let braced = after.strip_prefix('{');
        let name = braced.unwrap_or(after);
        let digits = name.len() - name.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (number, next) = name.split_at(digits);
        let next = match braced {
            Some(_) => next.strip_prefix('}'),
            None => Some(next),
        };
        match (number.parse::<usize>(), next) {
            (Ok(number), Some(next)) => {
                out.push_str(&format!("${{{}}}", number.saturating_add(shift)));
                rest = next;
            }
            _ => {
                out.push('$');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

impl GrepQuery {
    /// Searches `text` (one file's contents); rows are 0-based.
    pub fn search_text(&self, text: &str) -> Vec<LineMatch> {
        let mut unlimited = usize::MAX;
        self.scan_text(text, &mut unlimited, &|| false).unwrap().0
    }

    fn scan_text(
        &self,
        text: &str,
        remaining: &mut usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<LineMatch>, bool)> {
        let context = self.options.context;
        let mut before = std::collections::VecDeque::<(usize, &str)>::new();
        let mut after = 0;
        let mut lines = Vec::new();
        for (row, raw) in text.split('\n').enumerate() {
            if cancelled() {
                return None;
            }
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            // Look one match ahead: exactly filling a page isn't truncation.
            let mut ranges = self.find_up_to(line, remaining.saturating_add(1));
            let more = ranges.len() > *remaining;
            ranges.truncate(*remaining);
            if !ranges.is_empty() {
                *remaining -= ranges.len();
                lines.extend(before.drain(..).map(|(row, text)| LineMatch {
                    row,
                    text: text.to_owned(),
                    ranges: Vec::new(),
                }));
                after = context;
            } else if more {
                return Some((lines, true));
            } else if after > 0 {
                after -= 1;
            } else {
                if context > 0 {
                    if before.len() == context {
                        before.pop_front();
                    }
                    before.push_back((row, line));
                }
                continue;
            }
            lines.push(LineMatch {
                row,
                text: line.to_owned(),
                ranges,
            });
            if more {
                return Some((lines, true));
            }
        }
        Some((lines, false))
    }

    fn accepts_file(&self, root: &Path, start: &Path, path: &Path) -> bool {
        if self.options.mask.is_empty() {
            return true;
        }
        let base = if path == start { root } else { start };
        let relative = path
            .strip_prefix(base)
            .unwrap_or_else(|_| Path::new(path.file_name().unwrap_or_default()));
        self.mask_allows(&relative.to_string_lossy().replace('\\', "/"))
    }

    fn scan(
        &self,
        root: &Path,
        start: &Path,
        open: &dyn Fn(&Path) -> Option<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Option<(Vec<FileMatches>, bool)> {
        if cancelled() {
            return None;
        }
        let mut out = Vec::new();
        let mut remaining = self.capacity();
        for file in sorted_files(start, &self.options.exclude) {
            if cancelled() {
                return None;
            }
            if !self.accepts_file(root, start, file.path()) {
                continue;
            }
            let Some(text) = read_text(&file, self.options.search_big_files, open) else {
                continue;
            };
            let (lines, more) = self.scan_text(&text, &mut remaining, cancelled)?;
            if !lines.is_empty() {
                out.push(FileMatches {
                    path: file.into_path(),
                    lines,
                });
            }
            if more {
                return Some((out, true));
            }
        }
        Some((out, false))
    }

    /// Recheck the listed matches in the current text. An unrelated edit
    /// between matching rows is fine, an extra or missing match is not.
    pub fn checked_edits<'a>(
        &self,
        file: &FileMatches,
        text: &'a str,
        replacement: &str,
    ) -> Option<FileEdits<'a>> {
        // The editor normalizes CRLF on load. A closed file is edited as is.
        let windows;
        let replacement = if replacement.contains('\n') && text.contains("\r\n") {
            windows = replacement.replace("\r\n", "\n").replace('\n', "\r\n");
            &windows
        } else {
            replacement
        };
        let mut listed = file
            .lines
            .iter()
            .filter(|l| !l.ranges.is_empty())
            .peekable();
        let mut changes = Vec::new();
        let mut start = 0;
        for (row, raw) in text.split('\n').enumerate() {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if let Some(hit) = listed.next_if(|l| l.row == row) {
                if line != hit.text || self.find_up_to(line, hit.ranges.len() + 1) != hit.ranges {
                    return None;
                }
                for range in &hit.ranges {
                    let with = self.replacement_for(line, range.clone(), replacement);
                    if line[range.clone()] != with {
                        changes.push((start + range.start..start + range.end, with));
                    }
                }
            } else if !self.find_up_to(line, 1).is_empty() {
                return None;
            }
            start += raw.len() + 1;
        }
        listed
            .next()
            .is_none()
            .then_some(FileEdits { text, changes })
    }
}

/// Byte ranges in one verified copy of the text.
pub struct FileEdits<'a> {
    text: &'a str,
    changes: Vec<(Range<usize>, String)>,
}

impl FileEdits<'_> {
    pub fn count(&self) -> usize {
        self.changes.len()
    }

    pub fn into_text(self) -> String {
        let mut out = String::with_capacity(self.text.len());
        let mut last = 0;
        for (range, with) in self.changes {
            out.push_str(&self.text[last..range.start]);
            out.push_str(&with);
            last = range.end;
        }
        out.push_str(&self.text[last..]);
        out
    }

    /// The editor takes character offsets, in the same order, for one undo.
    pub fn into_char_ranges(mut self) -> Vec<(Range<usize>, String)> {
        let mut byte = 0;
        let mut chars = 0;
        for (range, _) in &mut self.changes {
            let start = chars + self.text[byte..range.start].chars().count();
            chars = start + self.text[range.clone()].chars().count();
            byte = range.end;
            *range = start..chars;
        }
        self.changes
    }
}

/// Row `row` of `text` as the search counts rows: by `\n` alone, never by
/// a rope's line breaks (a lone CR, VT, FF, NEL, LS and PS also break a
/// rope's lines). The last row when `text` has fewer; the byte its line
/// starts at, and the line without its `\n` and the CR before it.
fn search_row(text: &str, row: usize) -> (usize, &str) {
    let mut start = 0;
    let mut last = (0, "");
    for (ix, raw) in text.split('\n').enumerate() {
        last = (start, raw.strip_suffix('\r').unwrap_or(raw));
        if ix == row {
            break;
        }
        start += raw.len() + 1;
    }
    last
}

/// A search's row and byte range inside that row, as char offsets into
/// `text`. A match the text no longer has is clamped: a missing row to the
/// last one, the range to the row's end, and an end inside a character back
/// to its start.
pub fn match_chars(text: &str, row: usize, range: &Range<usize>) -> Range<usize> {
    let (start, line) = search_row(text, row);
    let clamp = |byte: usize| {
        let mut byte = byte.min(line.len());
        while !line.is_char_boundary(byte) {
            byte -= 1;
        }
        start + byte
    };
    let (a, b) = (clamp(range.start), clamp(range.end));
    let from = text[..a].chars().count();
    from..from + text[a..b.max(a)].chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn q(p: &str, f: impl FnOnce(&mut GrepOptions)) -> GrepQuery {
        let mut o = GrepOptions::default();
        f(&mut o);
        GrepQuery::new(p, o).unwrap()
    }

    #[test]
    fn overlapping_context_is_merged_without_adding_matches() {
        let g = q("hit", |o| o.context = 2);
        let text = "hit\r\na\r\nb\r\nhit hit\r\nc\r\nd\r\ne\r\nf\r\ng\r\nhit";
        let lines = g.search_text(text);
        assert_eq!(
            lines.iter().map(|l| l.row).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5, 7, 8, 9]
        );
        assert_eq!(lines[2].text, "b");
        assert!(lines[2].ranges.is_empty());
        assert_eq!(lines[3].ranges, [0..3, 4..7]);
        let file = FileMatches {
            path: "text".into(),
            lines,
        };
        assert_eq!(file.count(), 4);
        let changed = text.replace('b', "another line");
        let edits = g.checked_edits(&file, &changed, "x").unwrap();
        assert_eq!(edits.count(), 4);
        assert_eq!(edits.into_text(), changed.replace("hit", "x"));
        assert!(g
            .checked_edits(&file, &text.replace('b', "new hit"), "x")
            .is_none());
        assert!(g.search_text("no matches").is_empty());
    }

    #[test]
    fn a_page_can_end_in_context_but_never_in_an_unlisted_hit() {
        let g = q("hit", |o| o.context = 2);
        let mut remaining = 1;
        let (lines, more) = g
            .scan_text("a\nhit\nb\nhit", &mut remaining, &|| false)
            .unwrap();
        assert!(more);
        assert_eq!(lines.iter().map(|l| l.row).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(remaining, 0);
        let (lines, more) = g.scan_text("a\nhit", &mut remaining, &|| false).unwrap();
        assert!(lines.is_empty());
        assert!(more);
        remaining = 2;
        let (lines, more) = g
            .scan_text("hit hit\nb\nc\nd", &mut remaining, &|| false)
            .unwrap();
        assert!(!more);
        assert_eq!(lines.last().unwrap().text, "c");
        assert_eq!(remaining, 0);
    }

    #[test]
    fn lines_and_ranges() {
        let g = q("rec", |_| {});
        let m = g.search_text("Record\nno\nrec rec\r\n");
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].row, 0);
        assert_eq!(m[0].ranges, vec![0..3]);
        assert_eq!(m[1].row, 2);
        assert_eq!(m[1].text, "rec rec");
        assert_eq!(m[1].ranges, vec![0..3, 4..7]);
    }

    #[test]
    fn toggles() {
        assert!(q("Rec", |o| o.case_sensitive = true)
            .search_text("record")
            .is_empty());
        let w = q("rec", |o| o.whole_word = true);
        assert!(w.search_text("record").is_empty());
        assert_eq!(w.search_text("a rec. rec")[0].ranges, vec![2..5, 7..10]);
        let r = q("r(e)c", |o| o.regex = true);
        assert_eq!(r.search_text("rec")[0].ranges, vec![0..3]);
        assert_eq!(r.replacement_for("rec", 0..3, "x$1y"), "xey");
        assert!(GrepQuery::new(
            "(",
            GrepOptions {
                regex: true,
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn groups_are_those_of_the_match_in_its_line() {
        for (pattern, whole_word, line, replacement, expected) in [
            // What the match's own text would not match, or otherwise.
            (r"\B(o+)\b", false, "foo o", "<$1>", "f<oo> o"),
            (r"\bo|(o)", false, "foo", "<$1>", "f<o><o>"),
            (r"^(a)|(a)", false, "aa", "<$1-$2>", "<a-><-a>"),
            (r"(a)$|(a)", false, "aa", "<$1-$2>", "<-a><a->"),
            // Whole words: `$1` is the pattern's first group, not the word,
            // and `$0` has no neighbours.
            (r"(f)(o+)", true, "a foo-foo", "$2$1", "a oof-oof"),
            (r"f(o)o", true, "(foo)", "[$0]", "([foo])"),
            (
                r"(\w)\w*",
                true,
                "\u{e9}a b\u{e9}",
                "${1}1$11",
                "\u{e9}1 b1",
            ),
            // Only the neighbours make it the second alternative.
            (r"(a)|(ab)", true, "ab a", "<$1-$2>", "<-ab> <a->"),
            (r"(?P<x>a)(b)", true, " ab", "$2${x}$x", " baa"),
            (r"(a)", false, "a", "$$1 $", "$1 $"),
            (r"(a)", true, "a", "$$1 ${1 $", "$1 ${1 $"),
        ] {
            let g = q(pattern, |o| {
                o.regex = true;
                o.whole_word = whole_word;
            });
            assert_eq!(
                edits(&g, line, replacement).into_text(),
                expected,
                "{pattern:?} in {line:?}"
            );
        }
    }

    fn listed(g: &GrepQuery, text: &str) -> Results {
        let file = FileMatches {
            path: "sample".into(),
            lines: g.search_text(text),
        };
        Results {
            query: Some(g.clone()),
            count: file.count(),
            files: [file].into(),
            truncated: false,
        }
    }

    fn edits<'a>(g: &GrepQuery, text: &'a str, with: &str) -> FileEdits<'a> {
        g.checked_edits(&listed(g, text).files()[0], text, with)
            .unwrap()
    }

    #[test]
    fn only_actual_changes_are_counted_and_sent_to_the_editor() {
        let g = q("(tea)", |o| o.regex = true);
        let text = "🍵 Tea tea\nчаёк tea TEA";
        let hits = listed(&g, text);
        assert_eq!(hits.count(), 4);
        assert!(hits.to_replace_one(0, "tea").unwrap().changes_text());
        assert!(!hits.to_replace_one(1, "tea").unwrap().changes_text());
        let changes = |with| g.checked_edits(&hits.files()[0], text, with).unwrap();
        assert_eq!(changes("$1").count(), 0);
        assert_eq!(changes("tea").count(), 2);
        let ranges = changes("tea").into_char_ranges();
        assert_eq!(ranges, [(2..5, "tea".into()), (19..22, "tea".into())]);
        assert_eq!(apply(text, &ranges), changes("tea").into_text());
    }

    #[test]
    fn one_edit_needs_the_same_line_and_skips_its_own_matches() {
        let g = q(r"p(\w+)", |o| {
            o.regex = true;
            o.context = 2;
        });
        let hits = listed(&g, "first\n🟣 pear pear\r\nlast");
        let edit = hits.to_replace_one(1, "ripe p$1").unwrap();
        assert_eq!(edit.path, Path::new("sample"));
        assert_eq!(edit.with, "ripe pear");
        assert_eq!(edit.end(), (1, 19));
        let next = listed(&g, "first\n🟣 ripe pear pear\r\nlast");
        let (row, byte) = hits.to_replace_one(0, "ripe p$1").unwrap().end();
        // Both "pe" in "ripe" and the first "pear" are in the insertion.
        assert_eq!(next.index_from(&edit.path, row, byte), Some(2));
        assert_eq!(next.index_from(&edit.path, 2, 0), None);
        assert_eq!(edit.range_in("a\n🟣 pear pear\n"), Some(9..13));
        assert_eq!(edit.range_in("a\n🟣 pear plum\n"), None);
        assert_eq!(edit.range_in("🟣 pear pear"), None);
        assert!(hits.to_replace_one(2, "more").is_none());
        assert_eq!(hits.to_replace_one(0, "").unwrap().end(), (1, 5));
        assert_eq!(hits.to_replace_one(1, "p$1\n茶").unwrap().end(), (2, 3));
    }

    #[test]
    fn replace_one_expands_as_replace_all() {
        let alphabet = ['a', 'b', ' ', '\u{e9}'];
        for pattern in [
            r"\b(a)|(a)\b|(a)",
            "(a)|(ab)|(b)",
            "^(a+)|(b+)$|(\u{e9})",
            "(a*)(b?)",
            r"(\W)(a)",
        ] {
            for whole_word in [false, true] {
                let g = q(pattern, |o| {
                    o.regex = true;
                    o.whole_word = whole_word;
                });
                for n in 0..alphabet.len().pow(5) {
                    let line: String = (0..5)
                        .map(|i| alphabet[n / alphabet.len().pow(i) % alphabet.len()])
                        .collect();
                    let text = format!("\u{c}\r\n{line}\r\n");
                    let with = "<$0|$1|$2|$3>";
                    let mut one = Vec::new();
                    let hits = listed(&g, &text);
                    for (i, range) in g.find_in_line(&line).into_iter().enumerate() {
                        let edit = hits.to_replace_one(i, with).unwrap();
                        let at = edit.range_in(&text).unwrap();
                        let with = edit.with;
                        // The match was found again: nothing is left as typed.
                        let expanded = format!("<{}|", &line[range]);
                        assert!(with.starts_with(&expanded), "{pattern:?} in {line:?}");
                        one.push((at, with));
                    }
                    assert_eq!(
                        one,
                        g.checked_edits(&hits.files()[0], &text, with)
                            .unwrap()
                            .into_char_ranges(),
                        "{pattern:?} in {line:?}"
                    );
                }
            }
        }
        // Literal without regex, and nothing once the match is gone.
        let g = q("foo", |_| {});
        let edit = listed(&g, "x\n\u{e9}foo").to_replace_one(0, "$0").unwrap();
        assert_eq!(edit.with, "$0");
        assert_eq!(edit.range_in("x\n\u{e9}foo"), Some(3..6));
        assert_eq!(edit.range_in("x\n\u{e9}fo"), None);
        assert_eq!(edit.range_in("x"), None);
    }

    /// The whole-word loop as it was, stepping one byte over an empty word.
    fn byte_steps(q: &GrepQuery, line: &str) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let mut start = 0;
        while start <= line.len() {
            let Some(g) = q.re.captures_at(line, start).and_then(|c| c.get(1)) else {
                break;
            };
            if g.is_empty() {
                start = g.end() + 1;
            } else {
                out.push(g.range());
                start = g.end();
            }
        }
        out
    }

    #[test]
    fn empty_words_step_over_whole_characters() {
        let alphabet = ['a', 'x', ' ', '\u{e9}', '\u{1F600}'];
        for pattern in ["a*", "^", r"\B", "()", "x*", "a?", "a*x*", "\u{e9}*"] {
            let g = q(pattern, |o| {
                o.whole_word = true;
                o.regex = true;
            });
            for len in 0..=4u32 {
                for n in 0..alphabet.len().pow(len) {
                    let line: String = (0..len)
                        .map(|i| alphabet[n / alphabet.len().pow(i) % alphabet.len()])
                        .collect();
                    assert_eq!(
                        g.find_in_line(&line),
                        byte_steps(&g, &line),
                        "{pattern:?} in {line:?}"
                    );
                }
            }
        }
        let g = q("a*", |o| {
            o.whole_word = true;
            o.regex = true;
        });
        assert_eq!(g.find_in_line("aaa bbb"), vec![0..3]);
    }

    #[test]
    fn a_pattern_must_compile_on_its_own() {
        for pattern in ["a)|(b", "a)(b", ")(", "a)"] {
            let new = |whole_word| {
                let options = GrepOptions {
                    whole_word,
                    regex: true,
                    ..Default::default()
                };
                GrepQuery::new(pattern, options).map(|g| g.find_in_line("b a"))
            };
            let plain = new(false).unwrap_err();
            assert!(!plain.is_empty());
            assert_eq!(new(true), Err(plain), "{pattern}");
        }
        assert_eq!(
            q("a)|(b", |o| o.whole_word = true).find_in_line("x a)|(b y"),
            vec![2..7]
        );
        let g = q("(a)|(b)", |o| {
            o.whole_word = true;
            o.regex = true;
        });
        assert_eq!(g.find_in_line("b a"), vec![0..1, 2..3]);
    }

    #[test]
    fn multiline_replacements_keep_the_files_newlines() {
        let g = q("v([0-9])", |o| o.regex = true);
        for nl in ["\r\n", "\n"] {
            let file = format!("v1{nl}v2 v3");
            let result = format!("1{nl}x{nl}2{nl}x 3{nl}x");
            assert_eq!(edits(&g, &file, "$1\nx").into_text(), result);
            let open = file.replace("\r\n", "\n");
            assert_eq!(
                apply(&open, &edits(&g, &open, "$1\nx").into_char_ranges()).replace('\n', nl),
                result
            );
        }
        assert_eq!(edits(&g, "v2\r\n", "$1\r\nx").into_text(), "2\r\nx\r\n");
    }

    #[test]
    fn file_masks_match_names_and_paths_relative_to_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/tests")).unwrap();
        fs::create_dir_all(root.join("src/libs")).unwrap();
        for path in [
            "other.js",
            "src/app.js",
            "src/libs/cost.ts",
            "src/libs/cost.test.js",
            "src/libs/ёж.ts",
            "src/tests/check.js",
            "src/docs.md",
        ] {
            fs::write(root.join(path), "price").unwrap();
        }
        let matches = |scope: &str, mask: &str| {
            let g = q("price", |o| {
                o.path = scope.into();
                o.mask = mask.into();
            });
            let listed = Results::search(g, root, &[]);
            assert_eq!(listed.count(), listed.files().len());
            listed
                .files()
                .iter()
                .map(|file| scope_text(root, &file.path).unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(matches("", "src/*.js"), ["src/app.js"]);
        assert_eq!(
            matches("", r"src\**\*.js, !*.test.js, !src/tests/**"),
            ["src/app.js"]
        );
        assert_eq!(
            matches("src", "!tests/**, !*.test.*, !*.md"),
            ["src/app.js", "src/libs/cost.ts", "src/libs/ёж.ts"]
        );
        assert_eq!(
            matches("src", "libs/*.{js, ts}, !*.test.*"),
            ["src/libs/cost.ts", "src/libs/ёж.ts"]
        );
        assert_eq!(matches("", "Ё?.TS"), ["src/libs/ёж.ts"]);
        assert_eq!(matches("src/app.js", "src/*.js"), ["src/app.js"]);
        assert_eq!(matches("", "src/**/*.js, !*.js"), Vec::<String>::new());
    }

    #[test]
    fn an_incomplete_exclusion_does_not_allow_all_files() {
        for mask in [
            ",",
            "!",
            "*, !",
            "*.js, !tests/{a,b",
            "*.js, !{}",
            "*.js, !test.{js,}",
        ] {
            let options = GrepOptions {
                mask: mask.into(),
                ..Default::default()
            };
            assert!(GrepQuery::new("x", options).is_err(), "{mask}");
        }
    }

    #[test]
    fn mask_and_replace() {
        let g = q("a", |o| o.mask = "*.rs, Cargo.*".into());
        assert!(g.mask_allows("main.rs"));
        assert!(g.mask_allows("Cargo.toml"));
        assert!(!g.mask_allows("notes.txt"));
        let g = q("foo", |_| {});
        assert_eq!(
            edits(&g, "foo bar\r\nfoo\n", "baz").into_text(),
            "baz bar\r\nbaz\n"
        );
        assert_eq!(edits(&g, "bar", "baz").count(), 0);
    }

    /// `edits` (char ranges, ascending) made in `text`.
    fn apply(text: &str, edits: &[(Range<usize>, String)]) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        for (range, with) in edits.iter().rev() {
            chars.splice(range.clone(), with.chars());
        }
        chars.into_iter().collect()
    }

    #[test]
    fn rows_count_newlines_only() {
        let g = q("foo", |_| {});
        for (text, row, at) in [
            ("a\u{c}b\nfoo\n", 1, 4),
            ("a\rb\nfoo\n", 1, 4),
            ("a\u{2028}b\nfoo\n", 1, 4),
            ("a\u{b}b\u{85}c\u{2029}d\nfoo\n", 1, 8),
            ("\u{1F600}\u{c}\n\u{1F600}foo\n", 1, 4),
            ("a\r\n\rfoo\r\n", 1, 4),
        ] {
            let found = g.search_text(text);
            assert_eq!(found.len(), 1, "{text:?}");
            assert_eq!(found[0].row, row, "{text:?}");
            let range = &found[0].ranges[0];
            assert_eq!(match_chars(text, row, range), at..at + 3, "{text:?}");
            assert_eq!(
                listed(&g, text)
                    .to_replace_one(0, "BAR")
                    .unwrap()
                    .range_in(text),
                Some(at..at + 3)
            );
            // An open document and a file on disk get the same result.
            let edited = apply(text, &edits(&g, text, "BAR").into_char_ranges());
            assert_eq!(edited, text.replace("foo", "BAR"));
            assert_eq!(edits(&g, text, "BAR").into_text(), edited);
        }
    }

    #[test]
    fn replace_all_uses_the_query_that_found_the_results() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.rs"), "foo bar food\n").unwrap();
        fs::write(root.join("b.txt"), "foo bar\n").unwrap();
        assert!(Results::default().to_replace().is_none());

        let rs = |p: &str, whole_word| {
            q(p, |o| {
                o.mask = "*.rs".into();
                o.whole_word = whole_word;
            })
        };
        let listed = Results::search(rs("foo", false), root, &[]);
        // The field now says `bar`, or whole-word is on, or the mask is
        // empty, and that search has not landed: none of them counts.
        let newer = [rs("bar", false), rs("foo", true), q("foo", |_| {})];
        let (query, files) = listed.to_replace().unwrap();
        assert_eq!(files.as_ref(), listed.files());
        assert_eq!(files[0].path, root.join("a.rs"));
        assert_eq!(query.options, listed.query().unwrap().options);
        let text = "foo bar food\n";
        let changes = || query.checked_edits(&files[0], text, "X").unwrap();
        assert_eq!(changes().into_text(), "X bar Xd\n");
        assert_eq!(apply(text, &changes().into_char_ranges()), "X bar Xd\n");
        for q in &newer[..2] {
            assert!(q.checked_edits(&files[0], text, "X").is_none());
        }
        assert!(query.checked_edits(&files[0], "fo bar\n", "X").is_none());

        // Results and query are replaced together; no match, no replacement.
        let listed = Results::search(rs("absent", false), root, &[]);
        assert!(listed.is_empty() && listed.to_replace().is_none());
    }

    #[test]
    fn a_stored_match_that_no_longer_fits() {
        // Past the last row, past the row's end, inside a character.
        assert_eq!(match_chars("ab\ncd", 9, &(1..8)), 4..5);
        assert_eq!(match_chars("ab\r\ncd", 0, &(1..8)), 1..2);
        assert_eq!(match_chars("\u{1F600}x", 0, &(2..5)), 0..2);
        assert_eq!(match_chars("", 3, &(1..2)), 0..0);
        let g = q("foo", |o| o.whole_word = true);
        let edit = listed(&g, "a foo").to_replace_one(0, "bar").unwrap();
        assert_eq!(edit.range_in("a foo"), Some(2..5));
        assert!(edit.range_in("a foobar").is_none());
        assert!(edit.range_in("foo").is_none());
        let edit = listed(&g, "\nfoo").to_replace_one(0, "bar").unwrap();
        assert!(edit.range_in("foo").is_none());
    }

    #[test]
    fn replace_all_waits_for_the_last_occurrence_even_when_a_page_ends_inside_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("a");
        fs::write(&path, "чай чай чАй\r\nчай\n").unwrap();
        fs::write(root.join("b"), "чай\n").unwrap();
        for words in [true, false] {
            for limit in 0..=6 {
                let hits = Results::search(
                    q("чай", |o| {
                        o.limit = limit;
                        o.whole_word = words;
                    }),
                    root,
                    &[],
                );
                let shown = if limit == 0 { 5 } else { limit.min(5) };
                assert_eq!(hits.count(), shown);
                assert_eq!(hits.truncated(), shown < 5);
                assert_eq!(hits.to_replace().is_some(), shown == 5);
                assert_eq!(hits.files().len(), if shown == 5 { 2 } else { 1 });
                assert_eq!(hits.files()[0].lines[0].ranges.len(), shown.min(3));
            }
        }
    }

    #[test]
    fn a_full_page_is_complete_if_only_ignored_or_unsaved_non_matches_follow() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.rs"), "apple\n".repeat(100)).unwrap();
        fs::write(root.join("b.txt"), "apple\n").unwrap();
        fs::write(root.join("c.rs"), "apple\n").unwrap();
        let query = q("apple", |o| {
            o.limit = 100;
            o.mask = "*.rs".into();
        });
        let saved = Results::search(query.clone(), root, &[]);
        assert!(saved.truncated());
        let open = Results::search(query, root, &[(root.join("c.rs"), "pear".into())]);
        assert_eq!(open.count(), 100);
        assert!(open.can_replace_all());
    }

    #[test]
    fn replace_all_checks_the_listed_matches_against_the_current_document() {
        let query = q(r"v(\d)", |o| o.regex = true);
        let file = FileMatches {
            path: "version".into(),
            lines: query.search_text("v1 v2\r\ncomment\r\nv3\r\n"),
        };
        assert!(query
            .checked_edits(&file, "v1 v2\nдругая строка\nv3\n", "$1")
            .is_some());
        let mut partial = file.clone();
        partial.lines[0].ranges.pop();
        assert!(query
            .checked_edits(&partial, "v1 v2\ncomment\nv3\n", "$1")
            .is_none());
        for changed in [
            "v1 v2\ncomment\n",
            "v1 v2\nv0\nv3\n",
            "v1 v2\ncomment\nv3\nv4",
            "v1 v2\ncomment\nv4\n",
            "v1 v2 v3\ncomment\nv3\n",
            "\nv1 v2\nv3\n",
        ] {
            assert!(
                query.checked_edits(&file, changed, "$1").is_none(),
                "{changed:?}"
            );
        }
    }

    #[test]
    fn a_stopped_search_returns_no_partial_results() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["a.rs", "b.rs", "c.rs"] {
            fs::write(root.join(name), "apple").unwrap();
        }
        let reads = std::cell::Cell::new(0);
        let open = |_: &Path| {
            reads.set(reads.get() + 1);
            Some("pear\n".repeat(4))
        };
        let query = q("pear", |o| o.limit = 3);
        let first = Results::search_with(query.clone(), root, &open, &|| false)
            .unwrap()
            .unwrap();
        assert_eq!(reads.get(), 1);
        assert!(first.truncated());
        reads.set(0);
        let stop = || reads.get() > 0;
        assert!(Results::search_with(query, root, &open, &stop)
            .unwrap()
            .is_none());
        assert_eq!(reads.get(), 1);

        reads.set(0);
        let query = q("pear", |_| {});
        let stop = || reads.get() == 2;
        assert!(Results::search_with(query, root, &open, &stop)
            .unwrap()
            .is_none());
        assert_eq!(reads.get(), 2);
    }

    #[test]
    fn each_page_is_a_prefix_of_the_same_path_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut paths = Vec::new();
        for name in [
            "z.rs", "a.txt", "a/z.rs", "a/ab.txt", "a/ab/b", "a/0.rs", "a+/z", "B", "аб/в",
        ] {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "pear").unwrap();
            paths.push(path);
        }
        paths.sort();
        for limit in 1..=paths.len() {
            let results = Results::search(q("pear", |o| o.limit = limit), root, &[]);
            assert_eq!(results.truncated(), limit < paths.len());
            assert!(results.files().iter().map(|f| &f.path).eq(&paths[..limit]));
        }
    }

    #[test]
    fn walks_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(root.join("src/a.rs"), "needle one\nhay\nneedle two\n").unwrap();
        fs::write(root.join("b.txt"), "needle three\n").unwrap();
        fs::write(root.join("bin.dat"), b"need\0le").unwrap();
        let g = q("needle", |o| o.limit = 100);
        let results = Results::search(g, root, &[]);
        let found = results.files();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].path, root.join("b.txt"));
        assert_eq!(found[1].lines.len(), 2);
        let g = q("needle", |o| o.mask = "*.rs".into());
        assert_eq!(Results::search(g, root, &[]).files().len(), 1);
        let g = q("needle", |o| o.limit = 1);
        let results = Results::search(g, root, &[]);
        let found = results.files();
        assert_eq!(found.iter().map(|f| f.lines.len()).sum::<usize>(), 1);
        // An open file's unsaved text replaces the disk's.
        let g = q("fresh", |_| {});
        let found = Results::search(g, root, &[(root.join("b.txt"), "fresh\n".into())]);
        assert_eq!(found.files().len(), 1);
        let g = q("needle", |o| o.path = "src".into());
        assert_eq!(Results::search(g, root, &[]).files().len(), 1);
    }

    /// The `path` forms Fleet's "In folder" field took: a file searched on
    /// its own, `..` and an absolute path searched even outside the
    /// workspace, a missing one finding nothing.
    #[test]
    fn the_path_takes_a_file_a_parent_or_an_absolute_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        fs::create_dir_all(root.join("src/deep")).unwrap();
        fs::write(root.join("src/a.rs"), "needle\n").unwrap();
        fs::write(root.join("src/deep/b.rs"), "needle\n").unwrap();
        fs::write(dir.path().join("outside.rs"), "needle\n").unwrap();
        let found = |path: &str| -> Vec<PathBuf> {
            Results::search(q("needle", |o| o.path = path.into()), &root, &[])
                .files()
                .iter()
                .map(|f| f.path.clone())
                .collect()
        };
        assert_eq!(
            found(""),
            [root.join("src/a.rs"), root.join("src/deep/b.rs")]
        );
        assert_eq!(found(" src/a.rs "), [root.join("src/a.rs")]);
        assert_eq!(found("src/deep"), [root.join("src/deep/b.rs")]);
        assert_eq!(found("..").len(), 3);
        assert_eq!(found(&dir.path().display().to_string()).len(), 3);
        assert!(found("missing").is_empty());
        let missing = q("needle", |o| o.path = "missing".into());
        assert!(Results::search_with(missing, &root, &|_| None, &|| false).is_err());
        // The mask still applies to a file named on its own.
        let g = q("needle", |o| {
            o.path = "src/a.rs".into();
            o.mask = "*.txt".into();
        });
        assert!(Results::search(g, &root, &[]).is_empty());
    }

    #[test]
    fn a_folder_spelled_differently_uses_the_open_buffer() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        fs::create_dir_all(root.join("src/tests")).unwrap();
        let file = root.join("src/app.js");
        fs::write(&file, "old").unwrap();
        let open = [(file.clone(), "fresh".into())];
        let check = |path: &str| {
            let query = q("fresh", |o| o.path = path.into());
            let results = Results::search(query, &root, &open);
            assert_eq!(results.count(), 1, "{path}");
            assert_eq!(results.files()[0].path, file);
        };
        check("src/tests/..");
        check("src/tests/../app.js");
        check("..");
        check(&root.join("src").canonicalize().unwrap().to_string_lossy());
        #[cfg(windows)]
        if root.join("SRC").exists() {
            check("SRC");
        }
    }

    #[test]
    fn a_folder_is_spelled_relative_to_the_root() {
        let root = Path::new("/w");
        assert_eq!(
            scope_text(root, Path::new("/w/src/deep")).as_deref(),
            Some("src/deep")
        );
        assert_eq!(scope_text(root, root).as_deref(), Some(""));
        assert_eq!(scope_text(root, Path::new("/elsewhere")), None);
    }
}
