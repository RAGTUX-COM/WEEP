//! The model and the plain reading of a buffer: a [`Range`] with its
//! anchor and head as gap indices (Helix's: a selection one char wide is
//! `anchor..anchor + 1`, the block cursor standing on the char before a
//! forward range's head; a char of several code points, an accent over its
//! letter or a joined emoji, is one: [`next`], [`prev`]), the selections kept sorted and apart, and the
//! rows of a [`Buffer`].

use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};
use weep_text::Buffer;

/// One selection: `anchor` where it began, `head` where it moves. Both are
/// gaps between chars; the cursor is the char the block is drawn on
/// ([`Range::cursor`]).
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub anchor: usize,
    pub head: usize,
    /// The column `j` and `k` aim for.
    pub(crate) goal: Option<usize>,
}

impl PartialEq for Range {
    fn eq(&self, other: &Range) -> bool {
        self.anchor == other.anchor && self.head == other.head
    }
}

impl Eq for Range {}

impl Range {
    pub fn new(anchor: usize, head: usize) -> Range {
        Range {
            anchor,
            head,
            goal: None,
        }
    }

    pub fn point(at: usize) -> Range {
        Range::new(at, at)
    }

    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn len(&self) -> usize {
        self.to() - self.from()
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn forward(&self) -> bool {
        self.head >= self.anchor
    }

    pub fn flip(&self) -> Range {
        Range::new(self.head, self.anchor)
    }

    /// The same text with the head at its end (`forward`) or start.
    pub fn directed(&self, forward: bool) -> Range {
        if forward {
            Range::new(self.from(), self.to())
        } else {
            Range::new(self.to(), self.from())
        }
    }

    /// The char the block cursor stands on.
    pub fn cursor(&self, b: &Buffer) -> usize {
        if self.head > self.anchor {
            prev(b, self.head)
        } else {
            self.head
        }
    }

    /// The cursor moved onto char `pos`: alone (a range one char wide), or
    /// extending this range so the char the anchor stood on stays inside.
    pub fn put_cursor(&self, b: &Buffer, pos: usize, extend: bool) -> Range {
        let len = b.len_chars();
        let pos = floor(b, pos.min(len));
        if !extend {
            return Range::new(pos, next(b, pos));
        }
        let anchor = if self.head >= self.anchor && pos < self.anchor {
            next(b, self.anchor)
        } else if self.head < self.anchor && pos >= self.anchor {
            prev(b, self.anchor)
        } else {
            self.anchor
        };
        if anchor <= pos {
            Range::new(anchor, next(b, pos))
        } else {
            Range::new(anchor, pos)
        }
    }

    /// At least one char wide, where the text has a char for it, and no
    /// char cut: an end inside one of several code points takes it whole.
    pub fn widened(&self, b: &Buffer) -> Range {
        let from = floor(b, self.from());
        let to = match self.is_empty() {
            true => next(b, from),
            false => ceil(b, self.to()),
        };
        Range {
            goal: self.goal,
            ..Range::new(from, to).directed(self.forward())
        }
    }

    pub fn clamped(&self, len: usize) -> Range {
        Range {
            anchor: self.anchor.min(len),
            head: self.head.min(len),
            goal: self.goal,
        }
    }

    /// The text it covers, of what of it the buffer has.
    pub fn text(&self, b: &Buffer) -> String {
        let r = self.clamped(b.len_chars());
        b.slice(r.from()..r.to())
    }

    fn overlaps(&self, other: &Range) -> bool {
        self.from() == other.from() || (self.to() > other.from() && other.to() > self.from())
    }
}

/// The selections in text order with those that overlap made one (two that
/// only touch stay two), and where the primary is among them.
pub fn normalize(mut ranges: Vec<Range>, primary: usize) -> (Vec<Range>, usize) {
    if ranges.is_empty() {
        return (vec![Range::point(0)], 0);
    }
    let primary = primary.min(ranges.len() - 1);
    let mut order: Vec<usize> = (0..ranges.len()).collect();
    order.sort_by_key(|&i| (ranges[i].from(), i));
    let mut out: Vec<Range> = Vec::with_capacity(ranges.len());
    let mut at = 0;
    for i in order {
        let r = ranges[i];
        if let Some(last) = out.last_mut() {
            if last.overlaps(&r) {
                let (from, to) = (last.from().min(r.from()), last.to().max(r.to()));
                // The later one's direction, as Helix keeps it.
                *last = Range::new(from, to).directed(r.forward());
                if i == primary {
                    at = out.len() - 1;
                }
                continue;
            }
        }
        if i == primary {
            at = out.len();
        }
        out.push(r);
    }
    ranges.clear();
    (out, at)
}

// ---- rows -------------------------------------------------------------------

pub fn ch(b: &Buffer, at: usize) -> Option<char> {
    b.char_at(at)
}

/// Whether a char ends at the gap `at`: false inside one of several code
/// points (Unicode's extended grapheme clusters). A line break is a char
/// of its own, after a lone `\r` too.
fn is_edge(b: &Buffer, at: usize) -> bool {
    let (Some(before), Some(after)) = (at.checked_sub(1).and_then(|p| ch(b, p)), ch(b, at)) else {
        return true;
    };
    // Nothing joins below the combining marks.
    if before < '\u{300}' && after < '\u{300}' {
        return true;
    }
    let rope = b.rope();
    let byte = rope.char_to_byte(at);
    let (chunk, start, ..) = rope.chunk_at_byte(byte);
    let mut cursor = GraphemeCursor::new(byte, rope.len_bytes(), true);
    // A row of flags is read back to where it begins, some KB at most.
    for _ in 0..8 {
        match cursor.is_boundary(chunk, start) {
            Ok(edge) => return edge,
            Err(GraphemeIncomplete::PreContext(end)) if end > 0 => {
                let (text, start, ..) = rope.chunk_at_byte(end - 1);
                cursor.provide_context(&text[..end - start], start);
            }
            Err(_) => return true,
        }
    }
    true
}

/// The start of the char `at` is in (`at` itself between two).
pub fn floor(b: &Buffer, mut at: usize) -> usize {
    while !is_edge(b, at) {
        at -= 1;
    }
    at
}

/// The end of the char `at` is in (`at` itself between two).
pub fn ceil(b: &Buffer, mut at: usize) -> usize {
    while !is_edge(b, at) {
        at += 1;
    }
    at
}

/// The gap a char on from `at`; the text's end at its end.
pub fn next(b: &Buffer, at: usize) -> usize {
    ceil(b, (at + 1).min(b.len_chars()))
}

/// The gap a char before `at`; the text's start at its start.
pub fn prev(b: &Buffer, at: usize) -> usize {
    floor(b, at.saturating_sub(1))
}

/// Whether every char of the text is one code point for certain (none from
/// the combining marks up): steps through it are plain numbers then.
pub fn is_plain(b: &Buffer) -> bool {
    // U+0300 is CC 80 in UTF-8, and no byte below CC begins a later char.
    b.rope().chunks().all(|c| c.bytes().all(|byte| byte < 0xcc))
}

pub fn row_of(b: &Buffer, at: usize) -> usize {
    b.offset_to_point(at).row
}

pub fn line_start(b: &Buffer, row: usize) -> usize {
    b.line_to_char(row.min(b.line_count().saturating_sub(1)))
}

/// Where row `row`'s line break is (the text's end on a last row without one).
pub fn line_end(b: &Buffer, row: usize) -> usize {
    let row = row.min(b.line_count().saturating_sub(1));
    b.line_to_char(row) + b.line_len(row)
}

/// The start of the row after `row` (the text's end after the last).
pub fn line_after(b: &Buffer, row: usize) -> usize {
    (line_end(b, row) + 1).min(b.len_chars())
}

/// The last row that holds text, where `ge` and `G` stop: the empty row
/// after a final line break is not one.
pub fn last_row(b: &Buffer) -> usize {
    weep_vim::motion::last_row(b)
}

/// The last row there is, where `j` stops: the empty one after a final
/// line break, if the text has one.
pub fn end_row(b: &Buffer) -> usize {
    b.line_count().saturating_sub(1)
}

/// Whether `at` is on an empty last row: the text's end after a final line
/// break (or an empty text). The cursor there is on no char.
pub fn on_end_row(b: &Buffer, at: usize) -> bool {
    let len = b.len_chars();
    at >= len && (len == 0 || ch(b, len - 1) == Some('\n'))
}

pub fn first_non_blank(b: &Buffer, row: usize) -> usize {
    let start = line_start(b, row);
    let end = line_end(b, row);
    (start..end)
        .find(|&p| !matches!(ch(b, p), Some(' ' | '\t')))
        .unwrap_or(start)
}

pub fn row_is_blank(b: &Buffer, row: usize) -> bool {
    b.line(row).trim().is_empty()
}

/// The leading spaces and tabs of row `row`.
pub fn indent_of(b: &Buffer, row: usize) -> String {
    b.line(row)
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// Where each position lands after `edits` (sorted, apart; the char range
/// replaced and the new text's length): one inside a replaced range goes to
/// its start, or with `after` past the new text; one at an insertion's
/// place stays before it unless `after`.
pub fn mapped(pos: usize, edits: &[(std::ops::Range<usize>, usize)], after: bool) -> usize {
    let mut shift = 0isize;
    for (range, new_len) in edits {
        if pos < range.start {
            break;
        }
        if range.is_empty() {
            if pos == range.start && !after {
                break;
            }
        } else if pos < range.end {
            let base = (range.start as isize + shift) as usize;
            return if after { base + new_len } else { base };
        }
        shift += *new_len as isize - range.len() as isize;
    }
    (pos as isize + shift).max(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_is_the_char_before_a_forward_head() {
        let b = Buffer::new("hello\n");
        let r = Range::new(0, 1);
        assert_eq!(r.cursor(&b), 0);
        assert_eq!(r.put_cursor(&b, 3, true), Range::new(0, 4));
        assert_eq!(r.put_cursor(&b, 3, false), Range::new(3, 4));
        // Extending back over the anchor keeps the anchor's char.
        let r = Range::new(2, 3);
        assert_eq!(r.put_cursor(&b, 0, true), Range::new(3, 0));
        assert_eq!(Range::new(3, 0).put_cursor(&b, 4, true), Range::new(2, 5));
    }

    #[test]
    fn touching_selections_stay_apart_and_overlapping_ones_join() {
        let (r, p) = normalize(
            vec![Range::new(2, 3), Range::new(0, 2), Range::new(1, 2)],
            0,
        );
        assert_eq!(r, vec![Range::new(0, 2), Range::new(2, 3)]);
        assert_eq!(p, 1);
    }

    #[test]
    fn positions_move_with_the_edits() {
        let edits = vec![(2..4, 1), (6..6, 3)];
        assert_eq!(mapped(1, &edits, false), 1);
        assert_eq!(mapped(3, &edits, false), 2);
        assert_eq!(mapped(3, &edits, true), 3);
        assert_eq!(mapped(5, &edits, false), 4);
        assert_eq!(mapped(6, &edits, false), 5);
        assert_eq!(mapped(6, &edits, true), 8);
        assert_eq!(mapped(9, &edits, false), 11);
    }
}
