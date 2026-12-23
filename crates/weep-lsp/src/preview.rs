//! The quick fixes' preview (Fleet's `show-quick-fixes-preview`, M10): what a
//! fix's edit changes, as the lines of the text after it with the changed
//! words marked.
//!
//! Fleet's popup shows the changed lines alone (`quickFixes.preview.contextLines`,
//! 0 here by what its preview showed), dedented, each with its line number in
//! the new text. A word the fix inserts is washed with `diff.added.word`; with
//! `quickFixes.preview.mergeDeletesInserts` (on, as Fleet showed it) a deletion
//! next to an insertion is one change shown as the inserted text in
//! `diff.modified.word`; with it off the deleted text stays in the line in
//! `diff.deleted.word` before the inserted (the M10 problems-forms pass,
//! `f-nomerge-*.png`). A whole line inserted is washed from its first char to
//! its last.
//!
//! A fix whose edit reaches other files than the editor's (the C# and F#
//! pack's rung 6, after Rider's diff preview beside Alt+Enter; WEEP's own
//! form, as Fleet's previews showed one file): [`preview_workspace_edit`]
//! gives every file's changed lines, each file under a heading line with
//! its name, the editor's file first and without one when it is the only
//! file; a file the edit creates, renames or deletes is a heading saying
//! so, and since WEEP applies text only, a last heading says the fix will
//! not be applied.

use crate::edits::{apply, changes, workspace_edit_files, TextChange};
use crate::position::Encoding;
use lsp_types::{DocumentChangeOperation, DocumentChanges, ResourceOp, WorkspaceEdit};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// How a span of a preview line differs from the text before the fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Added,
    Deleted,
    Modified,
}

/// One line of the preview: its number (1-based, in the new text; a deleted
/// line's in the old), the text, and the marked char ranges in it. A
/// heading (a file's name, a file operation) has no number and no marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewLine {
    pub number: usize,
    pub text: String,
    pub spans: Vec<(Range<usize>, Mark)>,
    pub heading: bool,
}

impl PreviewLine {
    fn heading(text: String) -> PreviewLine {
        PreviewLine {
            number: 0,
            text,
            spans: Vec::new(),
            heading: true,
        }
    }
}

/// What the preview's settings ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// `quickFixes.preview.contextLines`: unchanged lines around the changes.
    pub context_lines: usize,
    /// `quickFixes.preview.mergeDeletesInserts`.
    pub merge_deletes_inserts: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            context_lines: 0,
            merge_deletes_inserts: true,
        }
    }
}

/// The preview of `changes` (sorted, non-overlapping, as `edits::changes`
/// gives them) made to `text`; empty when they change nothing.
pub fn preview(text: &str, changes: &[TextChange], options: Options) -> Vec<PreviewLine> {
    if changes.is_empty() {
        return Vec::new();
    }
    let new_text = apply(text, changes);
    if new_text == text {
        return Vec::new();
    }
    let old_lines: Vec<&str> = split_lines(text);
    let new_lines: Vec<&str> = split_lines(&new_text);
    // The rows the changes touch in the old text, widened by the context,
    // and the same rows' extent in the new one (the rows before them are
    // the same in both, as are the rows after them, counted from the end).
    let ctx = options.context_lines;
    let first = row_of(text, changes[0].range.start).saturating_sub(ctx);
    let last = (row_of(text, changes.last().map(|c| c.range.end).unwrap_or(0)) + ctx)
        .min(old_lines.len() - 1);
    let tail = old_lines.len() - 1 - last;
    let new_last = new_lines.len().saturating_sub(1 + tail);
    let old_block = &old_lines[first..=last];
    let new_block: &[&str] = if new_last + 1 > first && first < new_lines.len() {
        &new_lines[first..=new_last.min(new_lines.len() - 1)]
    } else {
        &[]
    };

    // Each entry with whether it is a change.
    let mut entries: Vec<(PreviewLine, bool)> = Vec::new();
    let ops = diff(old_block, new_block, |a, b| a == b);
    let mut i = 0;
    while i < ops.len() {
        match ops[i] {
            Op::Equal(_, n) => {
                entries.push((plain(first + n, new_block[n]), false));
                i += 1;
            }
            _ => {
                // A run of deletions and insertions: pair them line by line.
                let mut deleted = Vec::new();
                let mut inserted = Vec::new();
                while i < ops.len() {
                    match ops[i] {
                        Op::Delete(o) => deleted.push(o),
                        Op::Insert(n) => inserted.push(n),
                        Op::Equal(..) => break,
                    }
                    i += 1;
                }
                let pairs = deleted.len().min(inserted.len());
                for k in 0..pairs {
                    let (o, n) = (deleted[k], inserted[k]);
                    let line = PreviewLine {
                        number: first + n + 1,
                        text: line_text(new_block[n], old_block[o], options),
                        spans: word_spans(old_block[o], new_block[n], options),
                        heading: false,
                    };
                    entries.push((line, true));
                }
                for &o in &deleted[pairs..] {
                    let t = old_block[o].to_string();
                    let len = t.chars().count();
                    let line = PreviewLine {
                        number: first + o + 1,
                        spans: whole(&t, len, Mark::Deleted),
                        text: t,
                        heading: false,
                    };
                    entries.push((line, true));
                }
                for &n in &inserted[pairs..] {
                    let t = new_block[n].to_string();
                    let len = t.chars().count();
                    let line = PreviewLine {
                        number: first + n + 1,
                        spans: whole(&t, len, Mark::Added),
                        text: t,
                        heading: false,
                    };
                    entries.push((line, true));
                }
            }
        }
    }
    // Unchanged lines only within the context of a change.
    let changed: Vec<usize> = (0..entries.len()).filter(|&k| entries[k].1).collect();
    let mut out: Vec<PreviewLine> = entries
        .into_iter()
        .enumerate()
        .filter(|(k, (_, is_change))| *is_change || changed.iter().any(|c| c.abs_diff(*k) <= ctx))
        .map(|(_, (line, _))| line)
        .collect();
    dedent(&mut out);
    out
}

/// The words of a preview's headings (estimates, WEEP's own).
pub const NOT_APPLIED: &str = "WEEP applies text edits only: this fix is not applied";

/// A `create` that keeps a file on the disk does nothing (a TypeScript
/// server's before each refactoring's edits; `edits::has_file_operations`).
fn keeps_a_file(op: &ResourceOp) -> bool {
    match op {
        ResourceOp::Create(c) => {
            let o = c.options.as_ref();
            o.is_some_and(|o| o.ignore_if_exists == Some(true) && o.overwrite != Some(true))
                && crate::path(&c.uri).is_some_and(|p| p.exists())
        }
        _ => false,
    }
}

/// What a workspace edit does to one file, for its heading.
fn operation_words(op: &ResourceOp, name: &dyn Fn(&Path) -> String) -> String {
    let named = |uri: &lsp_types::Uri| match crate::path(uri) {
        Some(path) => name(&path),
        None => uri.as_str().to_string(),
    };
    match op {
        ResourceOp::Create(c) => format!("Creates {}", named(&c.uri)),
        ResourceOp::Rename(r) => format!("Renames {} to {}", named(&r.old_uri), named(&r.new_uri)),
        ResourceOp::Delete(d) => format!("Deletes {}", named(&d.uri)),
    }
}

/// The preview of a whole workspace edit made with a server's `encoding`:
/// each file's changed lines ([`preview`]), `current` (the editor's file)
/// first and without a heading when it is the only file shown, every
/// other file under a heading of its `name`; the edit's file operations
/// as headings, then [`NOT_APPLIED`]. `read` gives a file's text (an open
/// document's, else the disk's); a file it cannot read (one the edit
/// creates) is empty.
pub fn preview_workspace_edit(
    edit: &WorkspaceEdit,
    encoding: Encoding,
    options: Options,
    current: Option<&Path>,
    read: &dyn Fn(&Path) -> Option<String>,
    name: &dyn Fn(&Path) -> String,
) -> Vec<PreviewLine> {
    let mut files: Vec<(Option<PathBuf>, String, Vec<PreviewLine>)> = workspace_edit_files(edit)
        .into_iter()
        .map(|file| {
            let path = crate::path(&file.uri);
            let text = path.as_deref().and_then(read).unwrap_or_default();
            let lines = preview(&text, &changes(&text, &file.edits, encoding), options);
            let label = match &path {
                Some(p) => name(p),
                None => file.uri.as_str().to_string(),
            };
            (path, label, lines)
        })
        .filter(|(_, _, lines)| !lines.is_empty())
        .collect();
    // The editor's own file first (a stable sort keeps the server's order
    // of the others).
    files.sort_by_key(|(path, _, _)| path.as_deref() != current || current.is_none());
    let operations: Vec<String> = match &edit.document_changes {
        Some(DocumentChanges::Operations(ops)) => ops
            .iter()
            .filter_map(|op| match op {
                DocumentChangeOperation::Op(op) if !keeps_a_file(op) => {
                    Some(operation_words(op, name))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let alone = operations.is_empty()
        && files.len() == 1
        && current.is_some()
        && files[0].0.as_deref() == current;
    let mut out = Vec::new();
    for (_, label, lines) in files {
        if !alone {
            out.push(PreviewLine::heading(label));
        }
        out.extend(lines);
    }
    out.extend(operations.into_iter().map(PreviewLine::heading));
    if crate::edits::has_file_operations(edit) {
        out.push(PreviewLine::heading(NOT_APPLIED.to_string()));
    }
    out
}

fn plain(row: usize, line: &str) -> PreviewLine {
    PreviewLine {
        number: row + 1,
        text: line.to_string(),
        spans: Vec::new(),
        heading: false,
    }
}

/// A span over the line's text past its indentation.
fn whole(text: &str, len: usize, mark: Mark) -> Vec<(Range<usize>, Mark)> {
    let start = text.chars().take_while(|c| c.is_whitespace()).count();
    if start >= len {
        return Vec::new();
    }
    vec![(start..len, mark)]
}

/// The rows of a text without their line ends (a last empty row after a
/// final newline included, as the editor counts it).
fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

fn row_of(text: &str, offset: usize) -> usize {
    text.chars().take(offset).filter(|c| *c == '\n').count()
}

/// The text a changed line shows: the new line, with the deleted words
/// kept in it when deletions are not merged.
fn line_text(new: &str, old: &str, options: Options) -> String {
    if options.merge_deletes_inserts {
        return new.to_string();
    }
    segments(old, new, options)
        .into_iter()
        .map(|(t, _)| t)
        .collect()
}

/// The marked spans of a changed line (in `line_text`'s chars).
fn word_spans(old: &str, new: &str, options: Options) -> Vec<(Range<usize>, Mark)> {
    let mut spans: Vec<(Range<usize>, Mark)> = Vec::new();
    let mut at = 0;
    for (text, mark) in segments(old, new, options) {
        let len = text.chars().count();
        if let Some(mark) = mark {
            match spans.last_mut() {
                Some((r, m)) if *m == mark && r.end == at => r.end = at + len,
                _ => spans.push((at..at + len, mark)),
            }
        }
        at += len;
    }
    spans
}

/// The line as segments of text and how each differs: equal (`None`),
/// inserted, deleted (only when not merged) or modified (merged).
fn segments(old: &str, new: &str, options: Options) -> Vec<(String, Option<Mark>)> {
    let a = tokens(old);
    let b = tokens(new);
    let ops = diff(&a, &b, |x, y| x == y);
    // Runs: Equal(text) or Change(deleted, inserted).
    enum Run {
        Equal(String),
        Change(String, String),
    }
    let mut runs: Vec<Run> = Vec::new();
    for op in ops {
        match op {
            Op::Equal(o, _) => match runs.last_mut() {
                Some(Run::Equal(t)) => t.push_str(a[o]),
                _ => runs.push(Run::Equal(a[o].to_string())),
            },
            Op::Delete(o) => match runs.last_mut() {
                Some(Run::Change(d, _)) => d.push_str(a[o]),
                _ => runs.push(Run::Change(a[o].to_string(), String::new())),
            },
            Op::Insert(n) => match runs.last_mut() {
                Some(Run::Change(_, i)) => i.push_str(b[n]),
                _ => runs.push(Run::Change(String::new(), b[n].to_string())),
            },
        }
    }
    // An equal run between two changes that is only blanks (or, merged,
    // has no word char) joins them: "let value" -> "const VAR_NAME" is one
    // change, not two around a matched space.
    let mut joined: Vec<Run> = Vec::new();
    let mut k = 0;
    while k < runs.len() {
        let absorb = |t: &str| {
            if options.merge_deletes_inserts {
                !t.chars().any(|c| c.is_alphanumeric() || c == '_')
            } else {
                t.chars().all(char::is_whitespace)
            }
        };
        let take = match (&runs[k], joined.last(), runs.get(k + 1)) {
            (Run::Equal(t), Some(Run::Change(..)), Some(Run::Change(..))) => absorb(t),
            _ => false,
        };
        if take {
            let Run::Equal(t) = &runs[k] else {
                unreachable!()
            };
            let t = t.clone();
            let Some(Run::Change(d2, i2)) = runs.get(k + 1).map(|r| match r {
                Run::Change(d, i) => Run::Change(d.clone(), i.clone()),
                Run::Equal(_) => unreachable!(),
            }) else {
                unreachable!()
            };
            if let Some(Run::Change(d, i)) = joined.last_mut() {
                d.push_str(&t);
                d.push_str(&d2);
                i.push_str(&t);
                i.push_str(&i2);
            }
            k += 2;
            continue;
        }
        joined.push(match &runs[k] {
            Run::Equal(t) => Run::Equal(t.clone()),
            Run::Change(d, i) => Run::Change(d.clone(), i.clone()),
        });
        k += 1;
    }
    let mut out = Vec::new();
    for run in joined {
        match run {
            Run::Equal(t) => out.push((t, None)),
            Run::Change(d, i) => {
                if options.merge_deletes_inserts {
                    if i.is_empty() {
                        // A pure deletion leaves nothing to show in the new
                        // line (an estimate: Fleet's merged form not seen).
                        continue;
                    }
                    let mark = if d.is_empty() {
                        Mark::Added
                    } else {
                        Mark::Modified
                    };
                    out.push((i, Some(mark)));
                } else {
                    if !d.is_empty() {
                        out.push((d, Some(Mark::Deleted)));
                    }
                    if !i.is_empty() {
                        out.push((i, Some(Mark::Added)));
                    }
                }
            }
        }
    }
    out
}

/// Words, runs of blanks and single other chars.
fn tokens(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = None::<(usize, u8)>;
    let class = |c: char| -> u8 {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    for (i, c) in line.char_indices() {
        let k = class(c);
        match start {
            Some((s, prev)) if prev == k && k != 2 => {
                let _ = s;
            }
            Some((s, _)) => {
                out.push(&line[s..i]);
                start = Some((i, k));
            }
            None => start = Some((i, k)),
        }
    }
    if let Some((s, _)) = start {
        out.push(&line[s..]);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Equal(usize, usize),
    Delete(usize),
    Insert(usize),
}

/// A longest-common-subsequence diff (the blocks are a few lines or one
/// line's words, so the table is small).
fn diff<T>(a: &[T], b: &[T], eq: impl Fn(&T, &T) -> bool) -> Vec<Op> {
    let (n, m) = (a.len(), b.len());
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if eq(&a[i], &b[j]) {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if eq(&a[i], &b[j]) {
            ops.push(Op::Equal(i, j));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            ops.push(Op::Delete(i));
            i += 1;
        } else {
            ops.push(Op::Insert(j));
            j += 1;
        }
    }
    ops.extend((i..n).map(Op::Delete));
    ops.extend((j..m).map(Op::Insert));
    ops
}

/// The lines' common indentation taken off (blank lines aside), the spans
/// moved with it.
fn dedent(lines: &mut [PreviewLine]) {
    let indent = lines
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| {
            l.text
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count()
        })
        .min()
        .unwrap_or(0);
    if indent == 0 {
        return;
    }
    for line in lines.iter_mut() {
        let cut = indent.min(line.text.chars().take_while(|c| c.is_whitespace()).count());
        line.text = line.text.chars().skip(cut).collect();
        line.spans = line
            .spans
            .drain(..)
            .filter_map(|(r, m)| {
                let start = r.start.saturating_sub(cut);
                let end = r.end.saturating_sub(cut);
                (end > start).then_some((start..end, m))
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(text: &str, from: &str, to: &str) -> TextChange {
        let start = text.find(from).expect("in text");
        let s = text[..start].chars().count();
        TextChange {
            range: s..s + from.chars().count(),
            text: to.to_string(),
        }
    }

    fn marked(line: &PreviewLine) -> Vec<(String, Mark)> {
        line.spans
            .iter()
            .map(|(r, m)| (line.text.chars().skip(r.start).take(r.len()).collect(), *m))
            .collect()
    }

    const MATCH: &str =
        "fn main() {\n    match x {\n        None => eprintln!(\"missing\"),\n    }\n}\n";

    #[test]
    fn a_renamed_word_is_one_modified_span_on_the_dedented_line() {
        // Fleet: "34 none => eprintln!(…)" with "none" washed.
        let c = change(MATCH, "None", "none");
        let lines = preview(MATCH, &[c], Options::default());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].number, 3);
        assert_eq!(lines[0].text, "none => eprintln!(\"missing\"),");
        assert_eq!(marked(&lines[0]), vec![("none".into(), Mark::Modified)]);
    }

    const LET: &str = "fn f() -> u32 {\n    let value: u32 = \"a b\";\n    value\n}\n";

    #[test]
    fn inserted_chars_are_added_not_modified() {
        // Fleet's "Rewrite as raw string": `r#` and `#` washed green.
        let s = LET.find("\"a b\"").unwrap();
        let changes = vec![
            TextChange {
                range: s..s,
                text: "r#".into(),
            },
            TextChange {
                range: s + 5..s + 5,
                text: "#".into(),
            },
        ];
        let lines = preview(LET, &changes, Options::default());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "let value: u32 = r#\"a b\"#;");
        assert_eq!(
            marked(&lines[0]),
            vec![("r#".into(), Mark::Added), ("#".into(), Mark::Added)]
        );
    }

    #[test]
    fn an_extracted_constant_merges_its_words_and_adds_a_line() {
        // Fleet's "Extract into constant": line 39 "const VAR_NAME: &str"
        // in one modified span, line 40 inserted whole.
        let from = "let value: u32 = \"a b\";";
        let c = change(
            LET,
            from,
            "const VAR_NAME: &str = \"a b\";\n    let value: u32 = VAR_NAME;",
        );
        let lines = preview(LET, &[c], Options::default());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].number, 2);
        assert_eq!(lines[0].text, "const VAR_NAME: &str = \"a b\";");
        assert_eq!(
            marked(&lines[0]),
            vec![("const VAR_NAME: &str".into(), Mark::Modified)]
        );
        assert_eq!(lines[1].number, 3);
        assert_eq!(
            marked(&lines[1]),
            vec![("let value: u32 = VAR_NAME;".into(), Mark::Added)]
        );
    }

    #[test]
    fn unmerged_deletions_stay_in_the_line_before_the_insertions() {
        // Fleet with `mergeDeletesInserts` off: "let value" red, "const
        // VAR_NAME" green, ": " plain, "u32" red, "&str" green.
        let from = "let value: u32 = \"a b\";";
        let c = change(
            LET,
            from,
            "const VAR_NAME: &str = \"a b\";\n    let value: u32 = VAR_NAME;",
        );
        let options = Options {
            context_lines: 0,
            merge_deletes_inserts: false,
        };
        let lines = preview(LET, &[c], options);
        assert_eq!(lines[0].text, "let valueconst VAR_NAME: u32&str = \"a b\";");
        assert_eq!(
            marked(&lines[0]),
            vec![
                ("let value".into(), Mark::Deleted),
                ("const VAR_NAME".into(), Mark::Added),
                ("u32".into(), Mark::Deleted),
                ("&str".into(), Mark::Added),
            ]
        );
    }

    #[test]
    fn context_lines_come_plain_around_the_change() {
        let c = change(MATCH, "None", "none");
        let options = Options {
            context_lines: 1,
            merge_deletes_inserts: true,
        };
        let lines = preview(MATCH, &[c], options);
        let numbers: Vec<usize> = lines.iter().map(|l| l.number).collect();
        assert_eq!(numbers, vec![2, 3, 4]);
        assert!(lines[0].spans.is_empty() && lines[2].spans.is_empty());
        // Dedented by the least indentation of the three.
        assert_eq!(lines[0].text, "match x {");
        assert_eq!(lines[1].text, "    none => eprintln!(\"missing\"),");
    }

    #[test]
    fn a_deleted_line_is_marked_whole() {
        let text = "a\n    b\nc\n";
        let s = text.find("    b").unwrap();
        let c = TextChange {
            range: s..s + 6,
            text: String::new(),
        };
        let lines = preview(text, &[c], Options::default());
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].number, 2);
        assert_eq!(marked(&lines[0]), vec![("b".into(), Mark::Deleted)]);
    }

    mod workspace_edits {
        use super::super::*;
        use lsp_types::{
            CreateFile, OptionalVersionedTextDocumentIdentifier, Position, Range as LspRange,
            TextDocumentEdit, TextEdit, Uri,
        };
        use std::collections::HashMap;

        fn uri(path: &str) -> Uri {
            crate::uri(Path::new(path)).unwrap()
        }

        fn insert(line: u32, col: u32, text: &str) -> TextEdit {
            TextEdit {
                range: LspRange::new(Position::new(line, col), Position::new(line, col)),
                new_text: text.into(),
            }
        }

        /// The path below `/w` (on Windows a `/w/…` URI comes back as
        /// `C:\w\…`: the folder is found by its name there).
        fn below(path: &Path) -> Option<&Path> {
            path.strip_prefix("/w").ok().or_else(|| {
                let parent = path.parent()?;
                (cfg!(windows) && parent.file_name()? == "w")
                    .then(|| Path::new(path.file_name().unwrap()))
            })
        }

        fn texts(path: &Path) -> Option<String> {
            match below(path)?.to_str()? {
                "Program.cs" => Some("class P {\n    void M() { Lib.Go(); }\n}\n".into()),
                "Lib.cs" => Some("static class Lib {\n}\n".into()),
                _ => None,
            }
        }

        fn name(path: &Path) -> String {
            below(path).unwrap_or(path).display().to_string()
        }

        fn shown(lines: &[PreviewLine]) -> Vec<String> {
            lines
                .iter()
                .map(|l| {
                    if l.heading {
                        format!("# {}", l.text)
                    } else {
                        format!("{} {}", l.number, l.text)
                    }
                })
                .collect()
        }

        fn changes_edit(files: &[(&str, Vec<TextEdit>)]) -> WorkspaceEdit {
            WorkspaceEdit {
                changes: Some(
                    files
                        .iter()
                        .map(|(p, e)| (uri(p), e.clone()))
                        .collect::<HashMap<_, _>>(),
                ),
                ..Default::default()
            }
        }

        /// Roslyn's "Generate method 'Go'" from Program.cs writes into
        /// Lib.cs alone: the preview shows that file, named.
        #[test]
        fn a_fix_in_another_file_shows_that_file_under_its_name() {
            let edit = changes_edit(&[(
                "/w/Lib.cs",
                vec![insert(1, 0, "    internal static void Go() { }\n")],
            )]);
            let lines = preview_workspace_edit(
                &edit,
                Encoding::Utf16,
                Options::default(),
                crate::path(&uri("/w/Program.cs")).as_deref(),
                &texts,
                &name,
            );
            assert_eq!(
                shown(&lines),
                ["# Lib.cs", "2 internal static void Go() { }"]
            );
        }

        #[test]
        fn several_files_each_under_its_name_the_editors_first() {
            let edit = changes_edit(&[
                (
                    "/w/Lib.cs",
                    vec![insert(1, 0, "    static void Go() { }\n")],
                ),
                ("/w/Program.cs", vec![insert(1, 15, "Lib.Go(); ")]),
            ]);
            let lines = preview_workspace_edit(
                &edit,
                Encoding::Utf16,
                Options::default(),
                crate::path(&uri("/w/Program.cs")).as_deref(),
                &texts,
                &name,
            );
            assert_eq!(
                shown(&lines),
                [
                    "# Program.cs",
                    "2 void M() { Lib.Go(); Lib.Go(); }",
                    "# Lib.cs",
                    "2 static void Go() { }",
                ]
            );
            // The editor's file alone: no heading, as before.
            let edit = changes_edit(&[("/w/Program.cs", vec![insert(1, 15, "Lib.Go(); ")])]);
            let lines = preview_workspace_edit(
                &edit,
                Encoding::Utf16,
                Options::default(),
                crate::path(&uri("/w/Program.cs")).as_deref(),
                &texts,
                &name,
            );
            assert_eq!(shown(&lines), ["2 void M() { Lib.Go(); Lib.Go(); }"]);
        }

        /// Roslyn's "Move type to Lib2.cs": a new file and its text, then
        /// the type taken out of the old one. WEEP applies no file
        /// operation, which the preview says.
        #[test]
        fn a_file_operation_is_said_and_the_fix_marked_not_applied() {
            let new = uri("/w/Lib2.cs");
            let edit = WorkspaceEdit {
                document_changes: Some(DocumentChanges::Operations(vec![
                    DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
                        uri: new.clone(),
                        options: None,
                        annotation_id: None,
                    })),
                    DocumentChangeOperation::Edit(TextDocumentEdit {
                        text_document: OptionalVersionedTextDocumentIdentifier {
                            uri: new,
                            version: None,
                        },
                        edits: vec![lsp_types::OneOf::Left(insert(0, 0, "class Lib2 {\n}\n"))],
                    }),
                ])),
                ..Default::default()
            };
            let lines = preview_workspace_edit(
                &edit,
                Encoding::Utf16,
                Options::default(),
                crate::path(&uri("/w/Program.cs")).as_deref(),
                &texts,
                &name,
            );
            assert_eq!(
                shown(&lines),
                [
                    "# Lib2.cs",
                    "1 class Lib2 {",
                    "2 }",
                    "# Creates Lib2.cs",
                    &format!("# {NOT_APPLIED}"),
                ]
            );
            assert!(lines[1].spans.iter().all(|(_, m)| *m == Mark::Added));
        }
    }

    #[test]
    fn nothing_changed_is_no_preview() {
        assert!(preview(MATCH, &[], Options::default()).is_empty());
        let c = change(MATCH, "None", "None");
        assert!(preview(MATCH, &[c], Options::default()).is_empty());
    }
}
