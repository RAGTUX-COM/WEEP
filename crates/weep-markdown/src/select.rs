//! Text selection in the preview, without gpui: where a selection's ends
//! lie and what it copies.
//!
//! The preview paints a block's text as separate pieces (a heading, a
//! paragraph's text between its images, a code block, a table's cells, an
//! HTML block's source). [`pieces`] lists them in the order the preview
//! paints them, so the `n`th text the preview paints in a block is piece
//! `n`, and a place in the page is a [`Spot`]: the top-level block, the
//! piece in it and a byte offset into the piece's text. Spots order as the
//! page reads. [`copy_text`] joins the selected parts of the pieces with
//! what separates them on the page: a tab between a table's cells, a line
//! break between a table's rows, a paragraph's lines and a tight list's
//! items, a blank line between other blocks.

use crate::blocks::{Block, Inline, Kind, Text};
use std::borrow::Cow;
use std::ops::Range;

/// A place in the preview's text: top-level block `block`, its `piece`th
/// text, `offset` bytes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub block: usize,
    pub piece: usize,
    pub offset: usize,
}

impl Spot {
    pub fn new(block: usize, piece: usize, offset: usize) -> Spot {
        Spot {
            block,
            piece,
            offset,
        }
    }
}

/// What stands between a piece and the one before it when copied, weakest
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sep {
    None,
    /// The next cell of a table's row.
    Cell,
    /// The next line: a paragraph's text after an image, a table's next
    /// row, a tight list's next item.
    Line,
    /// The next block.
    Para,
}

impl Sep {
    fn text(self) -> &'static str {
        match self {
            Sep::None => "",
            Sep::Cell => "\t",
            Sep::Line => "\n",
            Sep::Para => "\n\n",
        }
    }
}

/// A text the preview paints, and what separates it from the one before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub text: Cow<'a, str>,
    pub sep: Sep,
}

/// Whether a paragraph is only images (badges): painted as a row of them,
/// with no text.
pub fn only_images(inlines: &[Inline]) -> bool {
    inlines.iter().all(|i| match i {
        Inline::Image(_) => true,
        Inline::Text(t) => t.text.trim().is_empty(),
    })
}

/// Tabs as spaces to the next multiple of four, for a code block's rows.
pub fn expand_tabs(s: &str) -> String {
    if !s.contains('\t') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut col = 0;
    for c in s.chars() {
        match c {
            '\t' => {
                let n = 4 - col % 4;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\n' => {
                out.push(c);
                col = 0;
            }
            _ => {
                out.push(c);
                col += 1;
            }
        }
    }
    out
}

/// A table's column count, as the preview lays it out.
pub fn table_columns(align_len: usize, head_len: usize) -> usize {
    align_len.max(head_len)
}

/// The texts of a top-level block in the order the preview paints them.
pub fn pieces(block: &Block) -> Vec<Piece<'_>> {
    let mut walk = Walk {
        out: Vec::new(),
        gap: Sep::Para,
    };
    walk.block(block, Sep::Para);
    walk.out
}

struct Walk<'a> {
    out: Vec<Piece<'a>>,
    /// The strongest separator passed since the last piece.
    gap: Sep,
}

impl<'a> Walk<'a> {
    fn push(&mut self, text: Cow<'a, str>) {
        let sep = std::mem::replace(&mut self.gap, Sep::None);
        self.out.push(Piece { text, sep });
    }

    fn cross(&mut self, sep: Sep) {
        self.gap = self.gap.max(sep);
    }

    fn text(&mut self, t: &'a Text) {
        self.push(Cow::Borrowed(&t.text));
    }

    fn block(&mut self, b: &'a Block, sep: Sep) {
        self.cross(sep);
        match &b.kind {
            Kind::Heading { text, .. } => self.text(text),
            Kind::Paragraph(inlines) => {
                if only_images(inlines) {
                    return;
                }
                for (i, inline) in inlines.iter().enumerate() {
                    if let Inline::Text(t) = inline {
                        if i > 0 {
                            self.cross(Sep::Line);
                        }
                        self.text(t);
                    }
                }
            }
            Kind::Code { text, .. } => self.push(Cow::Owned(expand_tabs(text))),
            Kind::Quote(inner) => {
                for b in inner {
                    self.block(b, Sep::Para);
                }
            }
            Kind::List { tight, items, .. } => {
                let sep = if *tight { Sep::Line } else { Sep::Para };
                for item in items {
                    for b in &item.blocks {
                        self.block(b, sep);
                    }
                }
            }
            Kind::Table { align, head, rows } => {
                let cols = table_columns(align.len(), head.len());
                for (r, cells) in std::iter::once(head).chain(rows).enumerate() {
                    if r > 0 {
                        self.cross(Sep::Line);
                    }
                    for c in 0..cols {
                        if c > 0 {
                            self.cross(Sep::Cell);
                        }
                        match cells.get(c) {
                            Some(t) => self.text(t),
                            None => self.push(Cow::Borrowed("")),
                        }
                    }
                }
            }
            Kind::Rule => {}
            // HTML's `align`: its blocks, painted in order.
            Kind::Div { blocks, .. } => {
                for b in blocks {
                    self.block(b, Sep::Para);
                }
            }
            // `<details>`: the summary's text, then its blocks.
            Kind::Details {
                summary, blocks, ..
            } => {
                self.text(summary);
                for b in blocks {
                    self.block(b, Sep::Para);
                }
            }
        }
    }
}

/// A selection: where it started and where it was taken to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Spot,
    pub head: Spot,
}

impl Selection {
    pub fn caret(at: Spot) -> Selection {
        Selection {
            anchor: at,
            head: at,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Its ends in reading order.
    pub fn ordered(&self) -> (Spot, Spot) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    /// The selected bytes of piece `piece` of block `block`, `len` bytes
    /// long; `None` when none of it is.
    pub fn in_piece(&self, block: usize, piece: usize, len: usize) -> Option<Range<usize>> {
        let (start, end) = self.ordered();
        if self.is_empty() || (block, piece) < (start.block, start.piece) {
            return None;
        }
        if (block, piece) > (end.block, end.piece) {
            return None;
        }
        let from = if (block, piece) == (start.block, start.piece) {
            start.offset.min(len)
        } else {
            0
        };
        let to = if (block, piece) == (end.block, end.piece) {
            end.offset.min(len)
        } else {
            len
        };
        (from < to).then_some(from..to)
    }
}

/// The largest char boundary of `s` at or before `i`.
fn floor(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The selected text of `blocks` as plain text, its pieces joined by what
/// separates them on the page. Spots past the document (an edit removed
/// their block) or past a piece's end are taken at the end.
pub fn copy_text(blocks: &[Block], selection: &Selection) -> String {
    let mut out = String::new();
    if selection.is_empty() {
        return out;
    }
    let (start, end) = selection.ordered();
    let mut first = true;
    for (b, block) in blocks
        .iter()
        .enumerate()
        .take(end.block + 1)
        .skip(start.block)
    {
        for (p, piece) in pieces(block).into_iter().enumerate() {
            let text = piece.text.as_ref();
            let Some(range) = selection.in_piece(b, p, text.len()) else {
                // A piece the selection starts at the very end of still
                // separates (a selection from a line's end takes its break).
                if (b, p) == (start.block, start.piece) && start.offset >= text.len() {
                    first = false;
                }
                continue;
            };
            if !first {
                out.push_str(piece.sep.text());
            }
            first = false;
            out.push_str(&text[floor(text, range.start)..floor(text, range.end)]);
        }
    }
    out
}

/// The whole document's text, first piece to last: `None` with no text.
pub fn select_all(blocks: &[Block]) -> Option<Selection> {
    let mut first = None;
    let mut last = None;
    for (b, block) in blocks.iter().enumerate() {
        let pieces = pieces(block);
        if pieces.is_empty() {
            continue;
        }
        first.get_or_insert(Spot::new(b, 0, 0));
        let p = pieces.len() - 1;
        last = Some(Spot::new(b, p, pieces[p].text.len()));
    }
    Some(Selection {
        anchor: first?,
        head: last?,
    })
}

/// The text of piece `piece` of block `block`, if there is one.
pub fn piece_text(blocks: &[Block], block: usize, piece: usize) -> Option<String> {
    pieces(blocks.get(block)?)
        .into_iter()
        .nth(piece)
        .map(|p| p.text.into_owned())
}

#[derive(PartialEq, Eq)]
enum Class {
    Word,
    Space,
    Other(char),
}

fn class(c: char) -> Class {
    if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else if c.is_whitespace() {
        Class::Space
    } else {
        Class::Other(c)
    }
}

/// The word at byte `offset` of `text` (a double-click's): a run of word
/// characters, of spaces, or of one punctuation mark. At a word's end it
/// is that word. Never crosses a line break.
pub fn word_at(text: &str, offset: usize) -> Range<usize> {
    let offset = floor(text, offset);
    let after = text[offset..].chars().next();
    let before = text[..offset].chars().next_back();
    let pick = match (before, after) {
        (Some(b), Some(a)) if class(a) != Class::Word && class(b) == Class::Word => b,
        (_, Some(a)) => a,
        (Some(b), None) => b,
        (None, None) => return offset..offset,
    };
    if pick == '\n' {
        return offset..offset;
    }
    let k = class(pick);
    let same = |c: char| c != '\n' && class(c) == k;
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| same(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !same(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn texts(md: &str) -> Vec<Vec<(String, Sep)>> {
        parse(md)
            .blocks
            .iter()
            .map(|b| {
                pieces(b)
                    .into_iter()
                    .map(|p| (p.text.into_owned(), p.sep))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn pieces_in_paint_order() {
        let t = texts(
            "# Title\n\npara **bold** [link](x)\n\n- one\n- two\n  - nested\n\n\
             | a | b |\n|---|---|\n| 1 |\n\n```\n\tcode\n```\n\n---\n\n![img](a.png)\n",
        );
        assert_eq!(t[0], [("Title".into(), Sep::Para)]);
        assert_eq!(t[1], [("para bold link".into(), Sep::Para)]);
        assert_eq!(
            t[2],
            [
                ("one".into(), Sep::Para),
                ("two".into(), Sep::Line),
                ("nested".into(), Sep::Line),
            ]
        );
        assert_eq!(
            t[3],
            [
                ("a".into(), Sep::Para),
                ("b".into(), Sep::Cell),
                ("1".into(), Sep::Line),
                // A row short of a cell still paints it, empty.
                ("".into(), Sep::Cell),
            ]
        );
        assert_eq!(t[4], [("    code".into(), Sep::Para)]);
        // A rule and a paragraph of images paint no text.
        assert!(t[5].is_empty() && t[6].is_empty());
    }

    #[test]
    fn html_blocks_in_paint_order() {
        // A centred div paints its blocks in order; a details its summary,
        // then its blocks. A badge row (images alone) paints no text.
        let md = parse(
            "<p align=\"center\"><img alt=\"badge\" src=\"https://x/b.svg\"></p>\n\n\
             <h1 align=\"center\">WEEP</h1>\n\n\
             <p align=\"center\"><strong>Tag line</strong></p>\n\n\
             <details><summary>More</summary>\n\nInside.\n\n</details>\n",
        );
        let all = select_all(&md.blocks).unwrap();
        assert_eq!(
            copy_text(&md.blocks, &all),
            "WEEP\n\nTag line\n\nMore\n\nInside."
        );
    }

    #[test]
    fn spots_order_as_the_page_reads() {
        assert!(Spot::new(0, 3, 9) < Spot::new(1, 0, 0));
        assert!(Spot::new(1, 0, 9) < Spot::new(1, 1, 0));
        assert!(Spot::new(1, 1, 2) < Spot::new(1, 1, 3));
        let s = Selection {
            anchor: Spot::new(2, 1, 4),
            head: Spot::new(0, 0, 2),
        };
        assert_eq!(s.ordered().0, Spot::new(0, 0, 2));
        assert_eq!(s.in_piece(0, 0, 10), Some(2..10));
        assert_eq!(s.in_piece(1, 5, 10), Some(0..10));
        assert_eq!(s.in_piece(2, 1, 10), Some(0..4));
        assert_eq!(s.in_piece(2, 1, 3), Some(0..3));
        assert_eq!(s.in_piece(2, 2, 10), None);
        assert_eq!(s.in_piece(0, 0, 2), None);
        assert_eq!(Selection::caret(Spot::new(1, 0, 1)).in_piece(1, 0, 5), None);
    }

    #[test]
    fn copies_plain_text_with_the_page_s_breaks() {
        let md = parse(
            "# Title\n\nFirst *para*.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n\
             ```rust\nfn x() {}\nlet y;\n```\n",
        );
        let all = select_all(&md.blocks).unwrap();
        assert_eq!(
            copy_text(&md.blocks, &all),
            "Title\n\nFirst para.\n\none\ntwo\n\na\tb\n1\t2\n\nfn x() {}\nlet y;"
        );
        // Backwards, from inside the heading into the paragraph.
        let s = Selection {
            anchor: Spot::new(1, 0, 5),
            head: Spot::new(0, 0, 2),
        };
        assert_eq!(copy_text(&md.blocks, &s), "tle\n\nFirst");
        // From a line's very end: the break comes with it.
        let s = Selection {
            anchor: Spot::new(0, 0, 5),
            head: Spot::new(1, 0, 3),
        };
        assert_eq!(copy_text(&md.blocks, &s), "\n\nFir");
        // Within one cell, and across a row's cells.
        let s = Selection {
            anchor: Spot::new(3, 1, 0),
            head: Spot::new(3, 3, 1),
        };
        assert_eq!(copy_text(&md.blocks, &s), "b\n1\t2");
        // Spots an edit left past the document are taken at its end.
        let s = Selection {
            anchor: Spot::new(4, 0, 3),
            head: Spot::new(9, 0, 0),
        };
        assert_eq!(copy_text(&md.blocks, &s), "x() {}\nlet y;");
        assert_eq!(copy_text(&md.blocks, &Selection::default()), "");
    }

    #[test]
    fn copy_never_splits_a_char() {
        let md = parse("äöü\n");
        let s = Selection {
            anchor: Spot::new(0, 0, 1),
            head: Spot::new(0, 0, 5),
        };
        // Both ends move back to a char boundary.
        assert_eq!(copy_text(&md.blocks, &s), "äö");
    }

    #[test]
    fn select_all_skips_blocks_without_text() {
        let md = parse("---\n\nab\n\n---\n");
        let all = select_all(&md.blocks).unwrap();
        assert_eq!(all.anchor, Spot::new(1, 0, 0));
        assert_eq!(all.head, Spot::new(1, 0, 2));
        assert_eq!(select_all(&parse("---\n").blocks), None);
        assert_eq!(piece_text(&md.blocks, 1, 0).as_deref(), Some("ab"));
        assert_eq!(piece_text(&md.blocks, 0, 0), None);
    }

    #[test]
    fn words() {
        let t = "foo_bar, baz  qux\nnext";
        assert_eq!(word_at(t, 0), 0..7);
        assert_eq!(word_at(t, 3), 0..7);
        // At a word's end, that word.
        assert_eq!(word_at(t, 7), 0..7);
        assert_eq!(word_at(t, 9), 9..12);
        assert_eq!(word_at(t, 13), 12..14);
        assert_eq!(word_at(t, 17), 14..17);
        assert_eq!(word_at(t, 18), 18..22);
        assert_eq!(word_at(t, 99), 18..22);
        assert_eq!(word_at("a\n\nb", 2), 2..2);
        assert_eq!(word_at("", 0), 0..0);
        assert_eq!(word_at("größe x", 2), 0..7);
    }
}
