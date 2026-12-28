//! What the editor paints besides the text: the identifier under the caret
//! and its other occurrences, the bracket matching the one at the caret, and
//! the indentation each line sits at. Plain text scans; tree-sitter refines
//! the brackets later.

use crate::buffer::Buffer;
use std::ops::Range;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The identifier the caret touches: the word around `offset`, or the word
/// ending right at it, as char offsets.
pub fn identifier_at(buffer: &Buffer, offset: usize) -> Option<Range<usize>> {
    let len = buffer.len_chars();
    let at = if offset < len && buffer.char_at(offset).is_some_and(is_word) {
        offset
    } else if offset > 0 && buffer.char_at(offset - 1).is_some_and(is_word) {
        offset - 1
    } else {
        return None;
    };
    let mut start = at;
    while start > 0 && buffer.char_at(start - 1).is_some_and(is_word) {
        start -= 1;
    }
    let mut end = at + 1;
    while end < len && buffer.char_at(end).is_some_and(is_word) {
        end += 1;
    }
    Some(start..end)
}

/// The word whose whole-word occurrences are boxed for `selection` (VS
/// Code's occurrence highlight, `wordHighlighter`): with an empty selection
/// the identifier the caret touches; with a selection, the word at its start
/// when the selection lies inside that word (all of it or a part), else none,
/// so a selection over a space or across words boxes no word.
pub fn occurrence_word(buffer: &Buffer, selection: Range<usize>) -> Option<Range<usize>> {
    let word = identifier_at(buffer, selection.start)?;
    (selection.is_empty() || (word.start <= selection.start && selection.end <= word.end))
        .then_some(word)
}

/// Every whole-word occurrence of `word` in the text, as char ranges.
/// The text is searched by bytes and the offsets counted between matches
/// (a scan of every char was 6-12 ms in a 40,000-line file). `word` is an
/// identifier, so a match beside a word char never overlaps a whole one.
pub fn whole_word_occurrences(buffer: &Buffer, word: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if word.is_empty() {
        return out;
    }
    let text = buffer.text();
    let word_chars = word.chars().count();
    // The char offset of byte `counted_to`.
    let (mut counted_to, mut chars) = (0, 0);
    for (at, _) in text.match_indices(word) {
        let end = at + word.len();
        let before_ok = !text[..at].chars().next_back().is_some_and(is_word);
        let after_ok = !text[end..].chars().next().is_some_and(is_word);
        if before_ok && after_ok {
            chars += text[counted_to..at].chars().count();
            counted_to = at;
            out.push(chars..chars + word_chars);
        }
    }
    out
}

/// The longest selection whose other matches are highlighted, in chars
/// (VS Code's `editor.selectionHighlightMaxLength` default).
pub const SELECTION_MATCH_MAX_CHARS: usize = 200;

/// A char as case-insensitive matching compares it: its lower case when
/// that is one char, else itself, so a folded text keeps its char offsets.
fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// The selection's text as its other matches are searched for, or `None`
/// when they are not highlighted (VS Code's selection highlight): an empty
/// selection, one over more than one line (a single line break at its end,
/// as a whole line selected has, is left off), only spaces and tabs, or
/// longer than [`SELECTION_MATCH_MAX_CHARS`].
pub fn selection_match_text(buffer: &Buffer, selection: Range<usize>) -> Option<String> {
    if selection.is_empty() || selection.len() > SELECTION_MATCH_MAX_CHARS + 2 {
        return None;
    }
    let text = buffer.slice(selection);
    let line = text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text);
    if line.is_empty()
        || line.contains(['\n', '\r'])
        || line.chars().all(|c| c == ' ' || c == '\t')
        || line.chars().count() > SELECTION_MATCH_MAX_CHARS
    {
        return None;
    }
    Some(line.to_string())
}

/// Every match of `needle` in the text, case-insensitive and anywhere (not
/// only whole words), as char ranges, those overlapping a selection in
/// `selections` left out: VS Code's selection highlight. Matches do not
/// overlap each other.
pub fn selection_matches(
    buffer: &Buffer,
    needle: &str,
    selections: &[Range<usize>],
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let text: String = buffer.text().chars().map(fold).collect();
    let needle: String = needle.chars().map(fold).collect();
    let needle_chars = needle.chars().count();
    let (mut counted_to, mut chars) = (0, 0);
    for (at, _) in text.match_indices(needle.as_str()) {
        chars += text[counted_to..at].chars().count();
        counted_to = at;
        let found = chars..chars + needle_chars;
        if selections
            .iter()
            .all(|s| found.end <= s.start || found.start >= s.end)
        {
            out.push(found);
        }
    }
    out
}

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

/// The bracket at the caret (the character at `offset`, else the one before
/// it) and its partner, as char offsets `(opening, closing)`.
pub fn matching_bracket(buffer: &Buffer, offset: usize) -> Option<(usize, usize)> {
    let candidate = |at: usize| {
        let c = buffer.char_at(at)?;
        PAIRS
            .iter()
            .find(|(o, c2)| *o == c || *c2 == c)
            .map(|&(o, cl)| (at, o, cl, c == o))
    };
    let (at, open, close, is_open) =
        candidate(offset).or_else(|| offset.checked_sub(1).and_then(candidate))?;
    let len = buffer.len_chars();
    let mut depth = 0usize;
    if is_open {
        let mut i = at;
        while i < len {
            let c = buffer.char_at(i)?;
            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((at, i));
                }
            }
            i += 1;
        }
    } else {
        let mut i = at + 1;
        while i > 0 {
            i -= 1;
            let c = buffer.char_at(i)?;
            if c == close {
                depth += 1;
            } else if c == open {
                depth -= 1;
                if depth == 0 {
                    return Some((i, at));
                }
            }
        }
    }
    None
}

/// The indentation of `line` in columns (a tab counts to the next stop of
/// `width`), or `None` for a blank line.
pub fn indent_of(line: &str, width: usize) -> Option<usize> {
    let width = width.max(1);
    let mut column = 0;
    for c in line.chars() {
        match c {
            ' ' => column += 1,
            '\t' => column += width - column % width,
            _ => return Some(column),
        }
    }
    None
}

/// The indentation a row shows guides for: its own, or for a blank row the
/// smaller of its nearest non-blank neighbours', so guides run through the
/// blank lines inside a block and stop between blocks.
pub fn effective_indent(buffer: &Buffer, row: usize) -> usize {
    let indent = |row: usize| indent_of(&buffer.line(row), buffer.indent.width);
    if let Some(i) = indent(row) {
        return i;
    }
    let above = (0..row).rev().take(500).find_map(indent).unwrap_or(0);
    let below = (row + 1..buffer.line_count())
        .take(500)
        .find_map(indent)
        .unwrap_or(0);
    above.min(below)
}

/// `effective_indent` for every row in `rows`.
pub fn guide_indents(buffer: &Buffer, rows: Range<usize>) -> Vec<usize> {
    rows.map(|row| effective_indent(buffer, row)).collect()
}

/// The first row of the block whose indent guide at `col` passes `row`: the
/// top of the run of rows above it (itself included) indented past `col`.
/// The row before it is the block's head. Looks at most 5000 rows up.
pub fn block_start(buffer: &Buffer, row: usize, col: usize) -> usize {
    const REACH: usize = 5000;
    let mut start = row;
    while start > 0 && row - start < REACH && effective_indent(buffer, start - 1) > col {
        start -= 1;
    }
    start
}

/// The block whose indent guide is the caret's: the innermost run of rows
/// indented past a tab stop that holds `caret_row` or starts right under it
/// (the row that opens a block owns it, as Fleet shows). The guide's column
/// and the rows of the run.
pub fn current_block(buffer: &Buffer, caret_row: usize) -> Option<(usize, Range<usize>)> {
    const REACH: usize = 5000;
    let line_count = buffer.line_count();
    if caret_row >= line_count {
        return None;
    }
    let own = effective_indent(buffer, caret_row);
    let below = if caret_row + 1 < line_count {
        effective_indent(buffer, caret_row + 1)
    } else {
        0
    };
    let (depth, anchor) = if below > own {
        (below, caret_row + 1)
    } else {
        (own, caret_row)
    };
    if depth == 0 {
        return None;
    }
    let width = buffer.indent.width.max(1);
    let col = (depth - 1) / width * width;
    let mut start = anchor;
    while start > 0 && anchor - start < REACH && effective_indent(buffer, start - 1) > col {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < line_count && end - anchor < REACH && effective_indent(buffer, end) > col {
        end += 1;
    }
    Some((col, start..end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scan `whole_word_occurrences` replaced, char by char.
    fn scanned_occurrences(buffer: &Buffer, word: &str) -> Vec<Range<usize>> {
        let text = buffer.text();
        let word_chars = word.chars().count();
        let mut out = Vec::new();
        if word.is_empty() {
            return out;
        }
        let chars: Vec<char> = text.chars().collect();
        let needle: Vec<char> = word.chars().collect();
        let mut i = 0;
        while i + word_chars <= chars.len() {
            if chars[i..i + word_chars] == needle[..] {
                let before_ok = i == 0 || !is_word(chars[i - 1]);
                let after_ok = i + word_chars == chars.len() || !is_word(chars[i + word_chars]);
                if before_ok && after_ok {
                    out.push(i..i + word_chars);
                    i += word_chars;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    #[test]
    fn occurrences_by_bytes_equal_the_char_scan() {
        let texts = [
            "a ab a_a a\na",
            "été été_ été\n日本 été",
            "x",
            "",
            "xx x xxx x",
            "ab\u{2028}ab ab",
        ];
        for text in texts {
            let b = Buffer::new(text);
            for word in ["a", "été", "x", "xx", "ab", "日本"] {
                assert_eq!(
                    whole_word_occurrences(&b, word),
                    scanned_occurrences(&b, word),
                    "{word:?} in {text:?}"
                );
            }
        }
    }

    #[test]
    fn identifier_and_occurrences() {
        let b = Buffer::new("let record = Record::new(record_id); record");
        assert_eq!(identifier_at(&b, 4), Some(4..10));
        assert_eq!(
            identifier_at(&b, 10),
            Some(4..10),
            "the caret right after a word"
        );
        assert_eq!(identifier_at(&b, 11), None);
        let occ = whole_word_occurrences(&b, "record");
        assert_eq!(
            occ,
            vec![4..10, 37..43],
            "whole words only: not Record, not record_id"
        );
    }

    #[test]
    fn occurrence_word_is_the_word_holding_the_selection() {
        // The owner's VS Code recording (2026-12-20): "waters" is 19..25.
        let b = Buffer::new("waters\nAnts in the waters\n");
        let w = Some(19..25);
        assert_eq!(occurrence_word(&b, 21..21), w, "a caret");
        assert_eq!(occurrence_word(&b, 25..25), w, "a caret after it");
        assert_eq!(occurrence_word(&b, 19..22), w, "its start");
        assert_eq!(occurrence_word(&b, 20..23), w, "inside");
        assert_eq!(occurrence_word(&b, 22..25), w, "its end");
        assert_eq!(occurrence_word(&b, 19..25), w, "the whole word");
        assert_eq!(occurrence_word(&b, 18..22), None, "a space before it");
        assert_eq!(occurrence_word(&b, 19..26), None, "past its end");
        assert_eq!(occurrence_word(&b, 15..25), None, "two words");
        assert_eq!(
            occurrence_word(&b, 11..13),
            None,
            "a word ending at the start"
        );
        assert_eq!(
            occurrence_word(&b, 11..11),
            Some(7..11),
            "a caret after a word"
        );
        assert_eq!(occurrence_word(&b, 6..6), Some(0..6), "the end of a line");
        // Its boxes: whole words, case kept ("Waters" and "WATer" have none).
        let b = Buffer::new("waters\ntesting the Waters\nWATer\nAnts in the waters");
        let w = occurrence_word(&b, 44..47).unwrap();
        assert_eq!(whole_word_occurrences(&b, &b.slice(w)), vec![0..6, 44..50]);
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // one selection, as a slice of ranges
    fn selection_matches_ignore_case_and_word_ends() {
        let b = Buffer::new("other others\nOther brother\nothe");
        let text = selection_match_text(&b, 0..5).unwrap();
        assert_eq!(text, "other");
        assert_eq!(
            selection_matches(&b, &text, &[0..5]),
            vec![6..11, 13..18, 21..26],
            "inside a word and in another case, the selection itself left out"
        );
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // one selection, as a slice of ranges
    fn selection_matches_keep_char_offsets() {
        // Multi-byte chars before a match, and one whose lower case is longer.
        let b = Buffer::new("éé İx ab AB");
        assert_eq!(selection_matches(&b, "ab", &[6..8]), vec![9..11]);
        assert_eq!(selection_matches(&b, "x", &[]), vec![4..5]);
    }

    #[test]
    fn selection_match_text_skips_what_vs_code_does() {
        let b = Buffer::new("  \tword\nnext line\n");
        assert_eq!(selection_match_text(&b, 0..0), None, "empty");
        assert_eq!(selection_match_text(&b, 0..3), None, "spaces and tabs");
        assert_eq!(selection_match_text(&b, 3..12), None, "two lines");
        assert_eq!(
            selection_match_text(&b, 8..18).as_deref(),
            Some("next line"),
            "a whole line with its line break"
        );
        let long = Buffer::new(&"a".repeat(SELECTION_MATCH_MAX_CHARS + 1));
        assert_eq!(
            selection_match_text(&long, 0..SELECTION_MATCH_MAX_CHARS + 1),
            None
        );
        assert!(selection_match_text(&long, 0..SELECTION_MATCH_MAX_CHARS).is_some());
    }

    #[test]
    fn brackets_match_by_depth() {
        let b = Buffer::new("f(a, (b), c) {}");
        assert_eq!(matching_bracket(&b, 1), Some((1, 11)));
        assert_eq!(
            matching_bracket(&b, 12),
            Some((1, 11)),
            "the caret after the closer"
        );
        assert_eq!(matching_bracket(&b, 5), Some((5, 7)));
        assert_eq!(matching_bracket(&b, 14), Some((13, 14)));
        assert_eq!(matching_bracket(&b, 3), None);
    }

    #[test]
    fn guides_cross_blank_lines_inside_a_block() {
        let b = Buffer::new("fn a() {\n    x;\n\n    y;\n}\n\nfn b() {}");
        assert_eq!(guide_indents(&b, 0..7), vec![0, 4, 4, 4, 0, 0, 0]);
        assert_eq!(indent_of("\tx", 4), Some(4));
        assert_eq!(indent_of("\tx", 2), Some(2));
        assert_eq!(indent_of(" \t x", 4), Some(5));
        assert_eq!(indent_of("   ", 4), None);
    }

    #[test]
    fn guides_and_blocks_follow_the_buffer_indent_width() {
        let mut b = Buffer::new("fn a() {\n  if x {\n    y;\n  }\n}\n");
        b.set_indent(crate::Indent::spaces(2));
        assert_eq!(guide_indents(&b, 0..5), vec![0, 2, 4, 2, 0]);
        assert_eq!(current_block(&b, 2), Some((2, 2..3)));
        assert_eq!(current_block(&b, 1), Some((2, 2..3)));
        assert_eq!(current_block(&b, 3), Some((0, 1..4)));
        let mut t = Buffer::new("a {\n\tb;\n}\n");
        t.set_indent(crate::Indent::tabs(8));
        assert_eq!(guide_indents(&t, 0..3), vec![0, 8, 0]);
        assert_eq!(current_block(&t, 1), Some((0, 1..2)));
    }

    #[test]
    fn a_guide_block_starts_under_its_head() {
        let mut b = Buffer::new("fn a() {\n  x;\n  if x {\n\n    y;\n  }\n}\n");
        b.set_indent(crate::Indent::spaces(2));
        assert_eq!(block_start(&b, 4, 0), 1);
        // A blank row right under the head takes the head's indent: the
        // guide starts below it, as it is drawn.
        assert_eq!(block_start(&b, 4, 2), 4);
        assert_eq!(block_start(&b, 2, 0), 1);
    }

    #[test]
    fn the_caret_block_is_the_one_its_row_is_in_or_opens() {
        let b = Buffer::new("fn a() {\n    if x {\n        y;\n    }\n    z;\n}\n\nfn b() {}");
        assert_eq!(
            current_block(&b, 0),
            Some((0, 1..5)),
            "the head row owns its block"
        );
        assert_eq!(current_block(&b, 4), Some((0, 1..5)));
        assert_eq!(
            current_block(&b, 1),
            Some((4, 2..3)),
            "an inner head owns the inner block"
        );
        assert_eq!(current_block(&b, 2), Some((4, 2..3)));
        assert_eq!(
            current_block(&b, 3),
            Some((0, 1..5)),
            "the closing row is back in the outer"
        );
        assert_eq!(current_block(&b, 6), None);
        assert_eq!(current_block(&b, 7), None);
    }
}
