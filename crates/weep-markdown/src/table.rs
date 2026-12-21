//! A GFM table in the text and the edits on it, as plain text edits in
//! char offsets (as `weep-text` counts them), in [`crate::edit`]'s form: one
//! replacement and the selection after it.
//!
//! What each edit does was read off RustRover 2026.3 (a live probe,
//! `rust-rover-probe/reports/live-mdtable.md`); Fleet 1.48 has nothing for
//! tables (no `markdown/*` action, no setting).
//!
//! - The table: a header row, a delimiter row of `---` cells (`:` at either
//!   end for the alignment) with as many cells, then body rows up to a
//!   blank line or another block. A row's pipes at its ends are optional;
//!   `\|` is a pipe in a cell, a pipe in a code span splits the cell (as
//!   GitHub's and RustRover's do). The rows may sit in a list item's
//!   indent or a quote's `>` (the header's markers, every row the same
//!   quote depth).
//! - Tab: to the start of the next cell's text, past the delimiter row to
//!   the next row's first cell; in the last cell of the last row to the
//!   line's end. Shift+Tab: to the end of the previous cell's text; in the
//!   first cell, nowhere. Neither in the delimiter row.
//! - Enter in a cell: `<br/>`. Shift+Enter: a new row after the caret's
//!   (after the delimiter row from the header), blank, its cells as wide
//!   as the header's, the caret at its end.
//! - The column's and row's actions: move a column left or right (the
//!   cells swap, the delimiter's with them), insert one before or after
//!   (`   ` cells, `---` in the delimiter row), delete it; set its
//!   alignment (the delimiter cell rewritten as wide as it was, `:--`,
//!   `:-:`, `--:`); move a body row up or down, insert a blank row above or
//!   below (each cell as wide as the row's it came from), delete it; select
//!   a column's cells (every row's, the delimiter's too) or a row.
//! - Format (RustRover's "Aligned" table style): every cell one space from
//!   its pipes, padded to its column's widest text in display columns (a
//!   wide CJK char takes two), by the column's alignment; the delimiter
//!   cells all dashes as wide; cells past the header's count kept as they
//!   are; a row without its closing pipe gets none and no missing cells.
//!   The caret stays in its cell at its place in the text, the spaces typed
//!   before it kept (typing a space between words must not be undone).

use crate::blocks::Align;
use crate::edit::Edit;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// A cell: its span between the pipes and its text without the spaces
/// round it (empty at the span's start when it has none), char offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub range: Range<usize>,
    pub content: Range<usize>,
}

/// A row: its line (without the line break), the container marks before it
/// (a list's indent, a quote's `>`), its cells, and whether it has pipes
/// at its start and its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The line's index in the text, from 0.
    pub line: usize,
    pub range: Range<usize>,
    /// The span after the container marks.
    pub body: Range<usize>,
    pub cells: Vec<Cell>,
    pub leading: bool,
    pub trailing: bool,
}

/// A table: the header row first, the delimiter row second, then the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Row>,
    /// Each column's alignment, as the delimiter row says.
    pub aligns: Vec<Align>,
}

/// The delimiter row's index in [`Table::rows`].
pub const DELIMITER: usize = 1;

/// The text's lines: each one's char offset and text, without line breaks.
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut offset = 0;
    for line in text.split('\n') {
        let n = line.chars().count();
        out.push((offset, line.strip_suffix('\r').unwrap_or(line)));
        offset += n + 1;
    }
    out
}

/// The container marks at a line's start: spaces, tabs and `>` (a `>`'s
/// one space after it included). The marks' length in chars and how many
/// `>` they hold.
fn marks(line: &str) -> (usize, usize) {
    let mut n = 0;
    let mut depth = 0;
    let chars: Vec<char> = line.chars().collect();
    while n < chars.len() {
        match chars[n] {
            ' ' | '\t' => n += 1,
            '>' => {
                depth += 1;
                n += 1;
                if chars.get(n) == Some(&' ') {
                    n += 1;
                }
            }
            _ => break,
        }
    }
    (n, depth)
}

/// A row's cells from the line at char `start`, its marks `marks` long.
fn split_row(line: &str, start: usize, line_no: usize, marks_len: usize) -> Row {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    // The pipes that split: not escaped.
    let mut pipes = Vec::new();
    let mut i = marks_len;
    while i < len {
        match chars[i] {
            '\\' => i += 2,
            '|' => {
                pipes.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    let first = (marks_len..len).find(|&i| !chars[i].is_whitespace());
    let last = (marks_len..len).rev().find(|&i| !chars[i].is_whitespace());
    let leading = first.is_some() && pipes.first() == first.as_ref();
    let trailing = last.is_some() && pipes.last() == last.as_ref() && (!leading || pipes.len() > 1);
    let mut bounds: Vec<usize> = pipes.clone();
    let mut cell_start = if leading {
        bounds.remove(0) + 1
    } else {
        marks_len
    };
    let end = if trailing {
        bounds.pop().unwrap_or(len)
    } else {
        len
    };
    bounds.push(end);
    let mut cells = Vec::new();
    for b in bounds {
        let s = (cell_start..b)
            .find(|&i| !matches!(chars[i], ' ' | '\t'))
            .unwrap_or(cell_start);
        let e = (cell_start..b)
            .rev()
            .find(|&i| !matches!(chars[i], ' ' | '\t'))
            .map_or(s, |i| i + 1);
        cells.push(Cell {
            range: start + cell_start..start + b,
            content: start + s..start + e.max(s),
        });
        cell_start = b + 1;
    }
    Row {
        line: line_no,
        range: start..start + len,
        body: start + marks_len..start + len,
        cells,
        leading,
        trailing,
    }
}

/// A delimiter cell's alignment, or `None` when it is not one (`:?-+:?`).
fn delimiter_cell(text: &str) -> Option<Align> {
    let t = text.trim_matches([' ', '\t']);
    let left = t.starts_with(':');
    let right = t.len() > 1 && t.ends_with(':');
    let dashes = &t[usize::from(left)..t.len() - usize::from(right)];
    if dashes.is_empty() || !dashes.chars().all(|c| c == '-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    })
}

fn slice(chars: &[char], r: &Range<usize>) -> String {
    chars[r.clone()].iter().collect()
}

/// Whether a line, past its marks, starts another block and so ends a
/// table's body: a heading, a fence, a list item, a thematic break.
fn starts_block(body: &str) -> bool {
    let t = body.trim_start();
    let hashes = t.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && t[hashes..].chars().next().is_none_or(|c| c == ' ') {
        return true;
    }
    if t.starts_with("```") || t.starts_with("~~~") {
        return true;
    }
    let mut it = t.chars();
    if let (Some('-' | '*' | '+'), Some(' ')) = (it.next(), it.next()) {
        return true;
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && matches!(t[digits..].chars().next(), Some('.' | ')'))
}

/// The table whose header starts at `lines[h]`, if `lines[h]` and the next
/// line are a header and a delimiter row.
fn table_from(lines: &[(usize, &str)], chars: &[char], h: usize) -> Option<Table> {
    let (hs, hl) = *lines.get(h)?;
    let (ds, dl) = *lines.get(h + 1)?;
    let (hm, depth) = marks(hl);
    let (dm, ddepth) = marks(dl);
    if depth != ddepth || hl.trim().is_empty() || starts_block(&hl[byte(hl, hm)..]) {
        return None;
    }
    let header = split_row(hl, hs, h, hm);
    let delimiter = split_row(dl, ds, h + 1, dm);
    let header_pipes = header.leading || header.trailing || header.cells.len() > 1;
    let delimiter_pipes = delimiter.leading || delimiter.trailing || delimiter.cells.len() > 1;
    if !header_pipes || !delimiter_pipes || header.cells.len() != delimiter.cells.len() {
        return None;
    }
    let aligns = delimiter
        .cells
        .iter()
        .map(|c| delimiter_cell(&slice(chars, &c.range)))
        .collect::<Option<Vec<_>>>()?;
    let mut rows = vec![header, delimiter];
    let mut l = h + 2;
    while let Some(&(s, line)) = lines.get(l) {
        let (m, d) = marks(line);
        let body = &line[byte(line, m)..];
        if d != depth || body.trim().is_empty() || starts_block(body) {
            break;
        }
        rows.push(split_row(line, s, l, m));
        l += 1;
    }
    Some(Table { rows, aligns })
}

/// The byte index of char `n` in `s`.
fn byte(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(b, _)| b)
}

impl Table {
    /// The table that has a row on the line holding char `offset`.
    pub fn at(text: &str, offset: usize) -> Option<Table> {
        let lines = lines(text);
        let chars: Vec<char> = text.chars().collect();
        let line = match lines.binary_search_by(|(s, _)| s.cmp(&offset)) {
            Ok(i) => i,
            Err(i) => i.checked_sub(1)?,
        };
        // Upwards from the line for the header: a table's rows run up to a
        // blank line.
        let mut h = line;
        loop {
            if lines[h].1.trim().is_empty() && h != line {
                return None;
            }
            if let Some(t) = table_from(&lines, &chars, h) {
                return (t.rows.last()?.line >= line).then_some(t);
            }
            if lines[h].1.trim().is_empty() {
                return None;
            }
            h = h.checked_sub(1)?;
        }
    }

    /// Every table in the text, in order.
    pub fn all(text: &str) -> Vec<Table> {
        let lines = lines(text);
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut h = 0;
        let mut fence: Option<&str> = None;
        while h < lines.len() {
            let body = lines[h].1.trim_start_matches([' ', '\t', '>']);
            // Not inside a fenced code block.
            if let Some(f) = fence {
                if body.starts_with(f) {
                    fence = None;
                }
                h += 1;
                continue;
            }
            if body.starts_with("```") || body.starts_with("~~~") {
                fence = Some(&body[..3]);
                h += 1;
                continue;
            }
            match table_from(&lines, &chars, h) {
                Some(t) => {
                    h = t.rows.last().map_or(h, |r| r.line) + 1;
                    out.push(t);
                }
                None => h += 1,
            }
        }
        out
    }

    /// The span from the header's line start to the last row's end.
    pub fn range(&self) -> Range<usize> {
        self.rows[0].range.start..self.rows.last().map_or(0, |r| r.range.end)
    }

    /// How many columns the header has.
    pub fn columns(&self) -> usize {
        self.rows[0].cells.len()
    }

    /// The row and the cell holding char `offset` (a cell holds its ends).
    pub fn cell_at(&self, offset: usize) -> Option<(usize, usize)> {
        let r = self
            .rows
            .iter()
            .position(|r| r.range.start <= offset && offset <= r.range.end)?;
        let c = self.rows[r]
            .cells
            .iter()
            .position(|c| c.range.start <= offset && offset <= c.range.end)?;
        Some((r, c))
    }

    /// The row on the line holding char `offset`.
    pub fn row_at(&self, offset: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|r| r.range.start <= offset && offset <= r.range.end)
    }

    /// Whether every row has pipes at both its ends (RustRover formats such
    /// a table as one types; it flags the others).
    pub fn bordered(&self) -> bool {
        self.rows.iter().all(|r| r.leading && r.trailing)
    }
}

/// Where a caret goes, as an edit that changes nothing.
fn caret_to(at: usize, to: usize) -> Edit {
    Edit {
        range: at..at,
        text: String::new(),
        selection: to..to,
    }
}

/// Where Tab takes the caret, the edit on the text, if the caret is in a
/// cell of a row other than the delimiter.
pub fn next_cell(text: &str, caret: usize) -> Option<Edit> {
    let t = Table::at(text, caret)?;
    let (r, c) = t.cell_at(caret)?;
    if r == DELIMITER {
        return None;
    }
    let row = &t.rows[r];
    if let Some(cell) = row.cells.get(c + 1) {
        return Some(caret_to(caret, cell.content.start));
    }
    let next = if r == 0 { DELIMITER + 1 } else { r + 1 };
    Some(match t.rows.get(next).and_then(|row| row.cells.first()) {
        Some(cell) => caret_to(caret, cell.content.start),
        None => caret_to(caret, row.range.end),
    })
}

/// Where Shift+Tab takes the caret, if it is in a cell of a row other than
/// the delimiter: the previous cell's text's end; the first cell keeps it.
pub fn previous_cell(text: &str, caret: usize) -> Option<Edit> {
    let t = Table::at(text, caret)?;
    let (r, c) = t.cell_at(caret)?;
    if r == DELIMITER {
        return None;
    }
    if c > 0 {
        return Some(caret_to(caret, t.rows[r].cells[c - 1].content.end));
    }
    let previous = match r {
        0 => return Some(caret_to(caret, caret)),
        r if r == DELIMITER + 1 => 0,
        r => r - 1,
    };
    let cell = t.rows[previous].cells.last()?;
    Some(caret_to(caret, cell.content.end))
}

/// Enter in a cell: `<br/>` over the selection (one inside a cell of a
/// row other than the delimiter).
pub fn line_break(text: &str, selection: Range<usize>) -> Option<Edit> {
    let (s, e) = (
        selection.start.min(selection.end),
        selection.start.max(selection.end),
    );
    let t = Table::at(text, s)?;
    let (r, c) = t.cell_at(s)?;
    if r == DELIMITER || t.cell_at(e) != Some((r, c)) {
        return None;
    }
    let br = "<br/>";
    Some(Edit {
        range: s..e,
        text: br.into(),
        selection: s + 5..s + 5,
    })
}

/// Shift+Enter in a cell: a blank row after the caret's, its cells as wide
/// as the header's, the caret at its end.
pub fn new_row(text: &str, caret: usize) -> Option<Edit> {
    let t = Table::at(text, caret)?;
    let (r, _) = t.cell_at(caret)?;
    let after = if r == 0 { DELIMITER } else { r };
    let chars: Vec<char> = text.chars().collect();
    let header = &t.rows[0];
    let line = blank_like(&chars, header, &t.rows[after]);
    let at = t.rows[after].range.end;
    let n = line.chars().count();
    Some(Edit {
        range: at..at,
        text: format!("\n{line}"),
        selection: at + 1 + n..at + 1 + n,
    })
}

/// A blank row in `like`'s form (its marks and pipes) with cells as wide
/// as `widths`' cells.
fn blank_like(chars: &[char], widths: &Row, like: &Row) -> String {
    let mut out = slice(chars, &(like.range.start..like.body.start));
    if widths.leading {
        out.push('|');
    }
    let cells: Vec<String> = widths
        .cells
        .iter()
        .map(|c| " ".repeat(c.range.len()))
        .collect();
    out.push_str(&cells.join("|"));
    if widths.trailing {
        out.push('|');
    }
    out
}

/// What the column's and row's actions do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Swap the column with the one before (-1) or after (+1).
    MoveColumn(isize),
    InsertColumn {
        after: bool,
    },
    DeleteColumn,
    Align(Align),
    /// Swap a body row with the one above (-1) or below (+1).
    MoveRow(isize),
    InsertRow {
        below: bool,
    },
    DeleteRow,
    /// RustRover's "Aligned" table style.
    Format,
}

impl Op {
    /// Whether the op is on a column (else on a row, or the table).
    pub fn on_column(self) -> bool {
        matches!(
            self,
            Op::MoveColumn(_) | Op::InsertColumn { .. } | Op::DeleteColumn | Op::Align(_)
        )
    }

    /// Whether the op can be done on column or row `index` of `t`.
    pub fn applies(self, t: &Table, index: usize) -> bool {
        let n = t.columns();
        let rows = t.rows.len();
        match self {
            Op::MoveColumn(d) => {
                let to = index as isize + d;
                index < n && to >= 0 && (to as usize) < n
            }
            Op::InsertColumn { .. } | Op::Align(_) => index < n,
            Op::DeleteColumn => index < n && n > 1,
            Op::MoveRow(d) => {
                let to = index as isize + d;
                index > DELIMITER && index < rows && to > DELIMITER as isize && (to as usize) < rows
            }
            Op::InsertRow { below } => index < rows && (below || index > DELIMITER),
            Op::DeleteRow => index > DELIMITER && index < rows,
            Op::Format => true,
        }
    }
}

/// Where a selection's end is in the table's model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spot {
    /// In row `row`'s cell `col` (their ids), `k` chars into its span.
    Cell { row: usize, col: usize, k: usize },
    /// In row `row`'s line before its first cell, `k` chars from its start.
    Before { row: usize, k: usize },
    /// After its last cell, `k` chars before its end.
    After { row: usize, k: usize },
    /// Outside the table: its offset from the table's start (negative
    /// before it) or end.
    Outside(isize, bool),
}

/// A row as text to build: marks, cells' spans (with their ids, `None`
/// for a new one) and pipes.
#[derive(Clone, Debug)]
struct MRow {
    id: Option<usize>,
    marks: String,
    leading: bool,
    trailing: bool,
    cells: Vec<(Option<usize>, String)>,
}

impl MRow {
    fn render(&self, out: &mut String, cells_at: &mut Vec<usize>) {
        out.push_str(&self.marks);
        if self.leading {
            out.push('|');
        }
        for (i, (_, cell)) in self.cells.iter().enumerate() {
            if i > 0 {
                out.push('|');
            }
            cells_at.push(out.chars().count());
            out.push_str(cell);
        }
        if self.trailing {
            out.push('|');
        }
    }
}

fn locate(t: &Table, offset: usize) -> Spot {
    let range = t.range();
    if offset < range.start {
        return Spot::Outside(offset as isize - range.start as isize, false);
    }
    if offset > range.end {
        return Spot::Outside((offset - range.end) as isize, true);
    }
    let Some(r) = t.row_at(offset) else {
        // On a row's line break.
        return Spot::Outside(offset as isize - range.start as isize, false);
    };
    let row = &t.rows[r];
    if let Some(c) = row
        .cells
        .iter()
        .position(|c| c.range.start <= offset && offset <= c.range.end)
    {
        return Spot::Cell {
            row: r,
            col: c,
            k: offset - row.cells[c].range.start,
        };
    }
    if row.cells.first().is_some_and(|c| offset < c.range.start) {
        Spot::Before {
            row: r,
            k: offset - row.range.start,
        }
    } else {
        Spot::After {
            row: r,
            k: row.range.end - offset,
        }
    }
}

/// The table rebuilt from its model, and where each spot went.
struct Built {
    text: String,
    spots: Vec<usize>,
}

fn build(model: &[MRow], spots: &[Spot], old: &Range<usize>, start: usize) -> Built {
    let mut text = String::new();
    // Per row in the model: its start, its end and its cells' starts.
    let mut rows: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    for (i, row) in model.iter().enumerate() {
        if i > 0 {
            text.push('\n');
        }
        let s = text.chars().count();
        let mut cells = Vec::new();
        row.render(&mut text, &mut cells);
        rows.push((s, text.chars().count(), cells));
    }
    let len = text.chars().count();
    let find_row = |id: usize| model.iter().position(|r| r.id == Some(id));
    let resolve = |spot: &Spot| -> usize {
        match *spot {
            Spot::Outside(d, after) => {
                if after {
                    start + len + d as usize
                } else if d < 0 {
                    (start as isize + d) as usize
                } else {
                    start + (d as usize).min(len)
                }
            }
            Spot::Before { row, k } => match find_row(row) {
                Some(i) => start + rows[i].0 + k.min(rows[i].1 - rows[i].0),
                None => start + nearest_row(&rows, model, row).0,
            },
            Spot::After { row, k } => match find_row(row) {
                Some(i) => start + rows[i].1 - k.min(rows[i].1 - rows[i].0),
                None => start + nearest_row(&rows, model, row).0,
            },
            Spot::Cell { row, col, k } => {
                let Some(i) = find_row(row) else {
                    // Its row went: the same column in the row now there.
                    let (s, _, cells) = nearest_row(&rows, model, row);
                    return start + cells.get(col).copied().unwrap_or(s);
                };
                let cells = &model[i].cells;
                let (rs, re, starts) = &rows[i];
                match cells.iter().position(|(id, _)| *id == Some(col)) {
                    Some(c) => {
                        let n = cells[c].1.chars().count();
                        start + starts[c] + k.min(n)
                    }
                    // Its column went: the cell now in its place.
                    None => {
                        let c = col.min(cells.len().saturating_sub(1));
                        start + starts.get(c).copied().unwrap_or(*rs).min(*re)
                    }
                }
            }
        }
    };
    let spots = spots.iter().map(resolve).collect();
    let _ = old;
    Built { text, spots }
}

/// The row now nearest to where row id `id` was: the next one, else the
/// last.
fn nearest_row<'a>(
    rows: &'a [(usize, usize, Vec<usize>)],
    model: &[MRow],
    id: usize,
) -> (usize, usize, &'a Vec<usize>) {
    let i = model
        .iter()
        .position(|r| r.id.is_some_and(|x| x > id))
        .unwrap_or(rows.len() - 1);
    let (s, e, cells) = &rows[i];
    (*s, *e, cells)
}

fn model_of(t: &Table, chars: &[char]) -> Vec<MRow> {
    t.rows
        .iter()
        .enumerate()
        .map(|(i, r)| MRow {
            id: Some(i),
            marks: slice(chars, &(r.range.start..r.body.start)),
            leading: r.leading,
            trailing: r.trailing,
            cells: r
                .cells
                .iter()
                .enumerate()
                .map(|(c, cell)| (Some(c), slice(chars, &cell.range)))
                .collect(),
        })
        .collect()
}

/// The delimiter cell for `align`, `width` chars wide (three at least).
fn delimiter_text(align: Align, width: usize) -> String {
    let w = width.max(3);
    match align {
        Align::None => "-".repeat(w),
        Align::Left => format!(":{}", "-".repeat(w - 1)),
        Align::Right => format!("{}:", "-".repeat(w - 1)),
        Align::Center => format!(":{}:", "-".repeat(w - 2)),
    }
}

/// `text` padded to `width` display columns by `align`.
fn pad(text: &str, width: usize, align: Align) -> (String, usize) {
    let room = width.saturating_sub(text.width());
    let left = match align {
        Align::Right => room,
        Align::Center => room / 2,
        _ => 0,
    };
    (
        format!("{}{text}{}", " ".repeat(left), " ".repeat(room - left)),
        left,
    )
}

/// The table formatted, `spots` the selection's ends (moved as the cells
/// move): RustRover's "Aligned" style.
fn format_model(t: &Table, chars: &[char], model: &mut [MRow], spots: &mut [Spot]) {
    let n = t.columns();
    // The text of each cell as it will be laid out: for the cell holding
    // a selection's end, up to that end too.
    let before: Vec<Spot> = spots.to_vec();
    let content = |r: usize, c: usize| -> Option<(String, usize)> {
        let cell = t.rows[r].cells.get(c)?;
        let mut end = cell.content.end;
        for spot in &before {
            if let Spot::Cell { row, col, k } = *spot {
                if row == r && col == c {
                    end = end.max(cell.range.start + k);
                }
            }
        }
        let start = cell.content.start.min(end);
        Some((slice(chars, &(start..end)), start - cell.range.start))
    };
    let mut widths = vec![1usize; n];
    for r in (0..t.rows.len()).filter(|r| *r != DELIMITER) {
        for (c, w) in widths.iter_mut().enumerate() {
            if let Some((text, _)) = content(r, c) {
                *w = (*w).max(text.width());
            }
        }
    }
    for (r, row) in model.iter_mut().enumerate() {
        let has = t.rows[r].cells.len();
        let upto = if t.rows[r].trailing { n.max(has) } else { has };
        let mut cells = Vec::with_capacity(upto);
        for c in 0..upto {
            if c >= n {
                cells.push(row.cells[c].clone());
                continue;
            }
            if r == DELIMITER {
                cells.push((Some(c), delimiter_text(t.aligns[c], widths[c] + 2)));
                continue;
            }
            let (text, lead) = content(r, c).unwrap_or_default();
            let (padded, left) = pad(&text, widths[c], t.aligns[c]);
            for spot in spots.iter_mut() {
                if let Spot::Cell { row, col, k } = spot {
                    if *row == r && *col == c {
                        *k = 1 + left + k.saturating_sub(lead).min(text.chars().count());
                    }
                }
            }
            let id = if c < has { Some(c) } else { None };
            cells.push((id, format!(" {padded} ")));
        }
        if !t.rows[r].trailing {
            if let Some((_, last)) = cells.last_mut() {
                let trimmed = last.trim_end_matches([' ', '\t']).len();
                last.truncate(trimmed);
            }
        }
        row.cells = cells;
    }
}

/// The edit that turns `old` (the table's span) into `new`, as small as
/// the two allow, with the selection `spots` resolved to.
fn minimal(chars: &[char], old: Range<usize>, new: &str, selection: Range<usize>) -> Edit {
    let old_chars = &chars[old.clone()];
    let new_chars: Vec<char> = new.chars().collect();
    let p = old_chars
        .iter()
        .zip(&new_chars)
        .take_while(|(a, b)| a == b)
        .count();
    let max_s = old_chars.len().min(new_chars.len()) - p;
    let s = old_chars
        .iter()
        .rev()
        .zip(new_chars.iter().rev())
        .take(max_s)
        .take_while(|(a, b)| a == b)
        .count();
    Edit {
        range: old.start + p..old.end - s,
        text: new_chars[p..new_chars.len() - s].iter().collect(),
        selection,
    }
}

/// `op` on column or row `index` (the selection's own when `None`) of the
/// table on the line of char `at`, the selection moved with its cell.
/// `None` when there is no table or the op cannot be done there.
pub fn apply(
    text: &str,
    at: usize,
    index: Option<usize>,
    op: Op,
    selection: Range<usize>,
) -> Option<Edit> {
    let t = Table::at(text, at)?;
    let chars: Vec<char> = text.chars().collect();
    let index = match index {
        Some(i) => i,
        None => {
            let caret = selection.end;
            match t.cell_at(caret) {
                Some((_, c)) if op.on_column() => c,
                Some((r, _)) => r,
                None if op.on_column() => return None,
                None => t.row_at(caret)?,
            }
        }
    };
    if !op.applies(&t, index) {
        return None;
    }
    let mut model = model_of(&t, &chars);
    let mut spots = [locate(&t, selection.start), locate(&t, selection.end)];
    match op {
        Op::MoveColumn(d) => {
            let to = (index as isize + d) as usize;
            for row in &mut model {
                if row.cells.len() > index.max(to) {
                    row.cells.swap(index, to);
                }
            }
        }
        Op::InsertColumn { after } => {
            let at = index + usize::from(after);
            for (r, row) in model.iter_mut().enumerate() {
                if at <= row.cells.len() {
                    let cell = if r == DELIMITER { "---" } else { "   " };
                    row.cells.insert(at, (None, cell.into()));
                }
            }
        }
        Op::DeleteColumn => {
            for row in &mut model {
                if index < row.cells.len() && row.cells.len() > 1 {
                    row.cells.remove(index);
                }
            }
        }
        Op::Align(align) => {
            let cell = &mut model[DELIMITER].cells[index];
            cell.1 = delimiter_text(align, cell.1.chars().count());
        }
        Op::MoveRow(d) => {
            let to = (index as isize + d) as usize;
            model.swap(index, to);
        }
        Op::InsertRow { below } => {
            let from = &t.rows[index];
            let line = blank_like(&chars, from, from);
            let row = split_row(&line, 0, 0, from.body.start - from.range.start);
            let line_chars: Vec<char> = line.chars().collect();
            let blank = MRow {
                id: None,
                marks: slice(&chars, &(from.range.start..from.body.start)),
                leading: from.leading,
                trailing: from.trailing,
                cells: row
                    .cells
                    .iter()
                    .map(|c| (None, slice(&line_chars, &c.range)))
                    .collect(),
            };
            let at = if below {
                if index == 0 {
                    DELIMITER + 1
                } else {
                    index + 1
                }
            } else {
                index
            };
            model.insert(at, blank);
        }
        Op::DeleteRow => {
            model.remove(index);
        }
        Op::Format => format_model(&t, &chars, &mut model, &mut spots),
    }
    let range = t.range();
    let built = build(&model, &spots, &range, range.start);
    // The selection in the text after the edit.
    let selection = built.spots[0]..built.spots[1];
    Some(minimal(&chars, range, &built.text, selection))
}

/// [`apply`] at the selection's own table, column or row; an edit that
/// changes nothing where it does not apply (for [`crate::edit::for_each`]).
pub fn at_selection(op: Op) -> impl Fn(&str, Range<usize>) -> Edit {
    move |text, selection| {
        apply(text, selection.end, None, op, selection.clone()).unwrap_or(Edit {
            range: selection.end..selection.end,
            text: String::new(),
            selection,
        })
    }
}

/// The table at `caret` formatted, the caret kept in its cell; `None` when
/// the table is already so (or there is none).
pub fn format(text: &str, caret: Range<usize>) -> Option<Edit> {
    let e = apply(text, caret.end, Some(0), Op::Format, caret)?;
    (!(e.range.is_empty() && e.text.is_empty())).then_some(e)
}

/// The spans of column `column`'s cells, every row's, the delimiter's too.
pub fn column_cells(text: &str, at: usize, column: usize) -> Vec<Range<usize>> {
    let Some(t) = Table::at(text, at) else {
        return Vec::new();
    };
    t.rows
        .iter()
        .filter_map(|r| r.cells.get(column).map(|c| c.range.clone()))
        .collect()
}

/// The span of row `row`'s cells, from its first's start to its last's end.
pub fn row_cells(text: &str, at: usize, row: usize) -> Option<Range<usize>> {
    let t = Table::at(text, at)?;
    let r = t.rows.get(row)?;
    Some(r.cells.first()?.range.start..r.cells.last()?.range.end)
}

/// A new table `rows` high (the header counted) and `columns` wide at the
/// caret, on a line of its own after a blank one, the caret in its first
/// cell.
pub fn insert_table(text: &str, caret: usize, rows: usize, columns: usize) -> Edit {
    let (rows, columns) = (rows.max(1), columns.max(1));
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let line_start = chars[..caret]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let line_end = chars[caret..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| caret + i);
    let blank_line = chars[line_start..line_end]
        .iter()
        .all(|c| c.is_whitespace());
    let row = format!("|{}", "   |".repeat(columns));
    let delimiter = format!("|{}", "---|".repeat(columns));
    let mut table = vec![row.clone(), delimiter];
    table.extend(std::iter::repeat_n(row, rows - 1));
    let table = table.join("\n");
    if blank_line {
        return Edit {
            range: line_start..line_end,
            text: table,
            selection: line_start + 1..line_start + 1,
        };
    }
    let before = "\n\n";
    Edit {
        range: line_end..line_end,
        text: format!("{before}{table}"),
        selection: line_end + 3..line_end + 3,
    }
}

/// Room drawn into a cell so the pipes line up without a change to the
/// text (RustRover's "Align table cells visually"): `cols` display columns
/// at char `offset`, after the text there (`after`, at a cell's end) or
/// before the text there (at a cell's start, for a right or centred
/// column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pad {
    pub offset: usize,
    pub cols: usize,
    pub after: bool,
}

/// The room each cell of `t` is drawn with: every cell's span as wide as
/// its column's widest, by the column's alignment. Only a table whose rows
/// all have both pipes is aligned so, and only when its rows so drawn fit
/// in `max_cols` columns (where lines wrap: a wrapped row would scatter
/// the room over its pieces).
pub fn pads(text: &str, t: &Table, max_cols: Option<usize>) -> Vec<Pad> {
    if !t.bordered() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let n = t.columns();
    let width = |cell: &Cell| slice(&chars, &cell.range).width();
    let mut widths = vec![0usize; n];
    for row in &t.rows {
        for (c, cell) in row.cells.iter().take(n).enumerate() {
            widths[c] = widths[c].max(width(cell));
        }
    }
    if let Some(max) = max_cols {
        let marks = t.rows[0].body.start - t.rows[0].range.start;
        if marks + widths.iter().sum::<usize>() + n + 1 > max {
            return Vec::new();
        }
    }
    let mut out = Vec::new();
    for row in &t.rows {
        for (c, cell) in row.cells.iter().take(n).enumerate() {
            let room = widths[c] - width(cell);
            if room == 0 {
                continue;
            }
            let before = match t.aligns[c] {
                Align::Right => room,
                Align::Center => room / 2,
                _ => 0,
            };
            if before > 0 {
                out.push(Pad {
                    offset: cell.range.start,
                    cols: before,
                    after: false,
                });
            }
            if room > before {
                out.push(Pad {
                    offset: cell.range.end,
                    cols: room - before,
                    after: true,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `marked` with `^` for the caret (or `{` `}` round a selection).
    fn unmark(marked: &str) -> (String, Range<usize>) {
        if let Some(at) = marked.find('^') {
            let c = marked[..at].chars().count();
            return (marked.replacen('^', "", 1), c..c);
        }
        let s = marked[..marked.find('{').unwrap()].chars().count();
        let e = marked[..marked.find('}').unwrap()].chars().count() - 1;
        (marked.replacen('{', "", 1).replacen('}', "", 1), s..e)
    }

    /// The edit applied, the selection marked again.
    fn apply_edit(text: &str, e: &Edit) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..e.range.start].iter().collect();
        out.push_str(&e.text);
        out.extend(&chars[e.range.end..]);
        let mut chars: Vec<char> = out.chars().collect();
        if e.selection.is_empty() {
            chars.insert(e.selection.start, '^');
        } else {
            chars.insert(e.selection.end, '}');
            chars.insert(e.selection.start, '{');
        }
        chars.into_iter().collect()
    }

    fn run(marked: &str, f: impl Fn(&str, Range<usize>) -> Option<Edit>) -> Option<String> {
        let (text, sel) = unmark(marked);
        f(&text, sel).map(|e| apply_edit(&text, &e))
    }

    fn op(marked: &str, index: Option<usize>, op: Op) -> Option<String> {
        run(marked, |t, s| apply(t, s.end, index, op, s))
    }

    const PACKAGING: &str = "\
| Platform | Command | Archive |
| --- | --- | --- |
| Linux | `tools/linux/package.sh` (`jig package`) | `weep-linux.tar.gz` |
| macOS | `tools/macos/package.sh` (`jig package`) | `weep-macos.zip` |";

    #[test]
    fn finds_the_table_and_its_cells() {
        let text = format!("Intro\n\n{PACKAGING}\n\nAfter");
        let t = Table::at(&text, text.find("Linux").unwrap()).unwrap();
        assert_eq!(t.rows.len(), 4);
        assert_eq!(t.columns(), 3);
        assert_eq!(t.aligns, vec![Align::None; 3]);
        assert!(t.bordered());
        let row = &t.rows[2];
        let chars: Vec<char> = text.chars().collect();
        assert_eq!(slice(&chars, &row.cells[0].content), "Linux");
        assert_eq!(slice(&chars, &row.cells[0].range), " Linux ");
        assert_eq!(
            slice(&chars, &row.cells[1].content),
            "`tools/linux/package.sh` (`jig package`)"
        );
        // Not on a table's line, or a blank one inside.
        assert!(Table::at(&text, 0).is_none());
        assert!(Table::at(&text, text.find("After").unwrap()).is_none());
        // The header's own line finds it too.
        assert!(Table::at(&text, text.find("Platform").unwrap()).is_some());
        assert_eq!(Table::all(&text).len(), 1);
    }

    #[test]
    fn alignments_escapes_and_code_spans() {
        let text = "|a|bb|c|\n|:-|:-:|-:|\n| `a \\| b` | x\\|y | `p|q` |";
        let t = Table::at(text, 0).unwrap();
        assert_eq!(t.aligns, vec![Align::Left, Align::Center, Align::Right]);
        let chars: Vec<char> = text.chars().collect();
        let cells: Vec<String> = t.rows[2]
            .cells
            .iter()
            .map(|c| slice(&chars, &c.content))
            .collect();
        // An escaped pipe stays in its cell; a code span's pipe splits it.
        assert_eq!(cells, ["`a \\| b`", "x\\|y", "`p", "q`"]);
        assert!(
            !Table::at("| a |\n| -- | -- |\n", 0).is_some(),
            "counts differ"
        );
        assert!(Table::at("a\n---\n", 0).is_none(), "a setext heading");
        assert!(Table::at("| a |\n| --- |\n", 0).is_some(), "one column");
    }

    #[test]
    fn without_outer_pipes_in_a_list_and_in_a_quote() {
        let text = "Name | Value\n--- | ---\none | 1\ntwo | 22\n\nnext";
        let t = Table::at(text, text.find("two").unwrap()).unwrap();
        assert_eq!(t.rows.len(), 4);
        assert!(!t.bordered());
        let list = "- item\n  | k | v |\n  |---|---|\n  | 1 | 2 |\n";
        let t = Table::at(list, list.find("1 |").unwrap()).unwrap();
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.rows[0].body.start - t.rows[0].range.start, 2);
        let quote = "> | q | r |\n> |---|---|\n> | 3 | 4 |\nafter\n";
        let t = Table::at(quote, quote.find('3').unwrap()).unwrap();
        assert_eq!(t.rows.len(), 3, "a line out of the quote ends it");
        // A heading, a fence or a blank line ends the body.
        let text = "| a |\n|---|\n| 1 |\n# H\n";
        assert_eq!(Table::at(text, 0).unwrap().rows.len(), 3);
        // A paragraph line right after is a row, as GFM reads it.
        let text = "| a |\n|---|\nplain\n";
        assert_eq!(Table::at(text, 0).unwrap().rows.len(), 3);
        // Inside a fence it is no table for `all`.
        assert!(Table::all("```\n| a |\n|---|\n```\n").is_empty());
    }

    #[test]
    fn tab_and_shift_tab_as_rustrover() {
        let tab = |m: &str| run(m, |t, s| next_cell(t, s.end));
        let back = |m: &str| run(m, |t, s| previous_cell(t, s.end));
        // To the next cell's text's start.
        assert_eq!(
            tab("| a^b | cd |\n|---|---|\n| x | y |").unwrap(),
            "| ab | ^cd |\n|---|---|\n| x | y |"
        );
        // From the header's last cell past the delimiter row.
        assert_eq!(
            tab("| ab | c^d |\n|---|---|\n| x | y |").unwrap(),
            "| ab | cd |\n|---|---|\n| ^x | y |"
        );
        // The last cell of the last row: to the line's end.
        assert_eq!(
            tab("| ab | cd |\n|---|---|\n| x | ^y |").unwrap(),
            "| ab | cd |\n|---|---|\n| x | y |^"
        );
        // An empty cell: right after its pipe.
        assert_eq!(
            tab("|^   |   |\n|---|---|").unwrap(),
            "|   |^   |\n|---|---|"
        );
        // The delimiter row: not handled.
        assert_eq!(tab("| a |\n| -^-- |\n"), None);
        // Shift+Tab: the previous cell's text's end.
        assert_eq!(
            back("| ab | ^cd |\n|---|---|").unwrap(),
            "| ab^ | cd |\n|---|---|"
        );
        assert_eq!(
            back("| ab | cd |\n|---|---|\n| ^x | y |").unwrap(),
            "| ab | cd^ |\n|---|---|\n| x | y |"
        );
        // The first cell: handled, the caret stays.
        assert_eq!(
            back("| a^b | cd |\n|---|---|").unwrap(),
            "| a^b | cd |\n|---|---|"
        );
        // Not in a table.
        assert_eq!(tab("plain ^text"), None);
    }

    #[test]
    fn enter_and_shift_enter_as_rustrover() {
        let enter = |m: &str| run(m, line_break);
        let shift = |m: &str| run(m, |t, s| new_row(t, s.end));
        assert_eq!(
            enter("| Linux^ | x |\n|---|---|").unwrap(),
            "| Linux<br/>^ | x |\n|---|---|"
        );
        assert_eq!(enter("| a |\n| --^- |"), None);
        assert_eq!(
            shift("| Platform | Cmd |\n| --- | --- |\n| Lin^ux | x |\n| mac | y |").unwrap(),
            "| Platform | Cmd |\n| --- | --- |\n| Linux | x |\n|          |     |^\n| mac | y |"
        );
        // From the header: after the delimiter row.
        assert_eq!(
            shift("| a^ |\n|---|\n| 1 |").unwrap(),
            "| a |\n|---|\n|   |^\n| 1 |"
        );
    }

    #[test]
    fn columns_move_insert_delete_and_align_as_rustrover() {
        let t = "| Platform | Command | Archive |\n| --- | --- | --- |\n| Linux | sh | tar |";
        let at = |s: &str| format!("^{s}");
        assert_eq!(
            op(&at(t), Some(1), Op::MoveColumn(-1)).unwrap(),
            "^| Command | Platform | Archive |\n| --- | --- | --- |\n| sh | Linux | tar |"
        );
        assert_eq!(
            op(&at(t), Some(1), Op::InsertColumn { after: false }).unwrap(),
            "^| Platform |   | Command | Archive |\n| --- |---| --- | --- |\n| Linux |   | sh | tar |"
        );
        assert_eq!(
            op(&at(t), Some(1), Op::InsertColumn { after: true }).unwrap(),
            "^| Platform | Command |   | Archive |\n| --- | --- |---| --- |\n| Linux | sh |   | tar |"
        );
        assert_eq!(
            op(&at(t), Some(1), Op::DeleteColumn).unwrap(),
            "^| Platform | Archive |\n| --- | --- |\n| Linux | tar |"
        );
        // The delimiter cell as wide as it was: ` --- ` is five.
        assert_eq!(
            op(&at(t), Some(1), Op::Align(Align::Left)).unwrap(),
            "^| Platform | Command | Archive |\n| --- |:----| --- |\n| Linux | sh | tar |"
        );
        assert_eq!(
            op(&at(t), Some(0), Op::Align(Align::Center)).unwrap(),
            "^| Platform | Command | Archive |\n|:---:| --- | --- |\n| Linux | sh | tar |"
        );
        assert_eq!(
            op(&at(t), Some(2), Op::Align(Align::Right)).unwrap(),
            "^| Platform | Command | Archive |\n| --- | --- |----:|\n| Linux | sh | tar |"
        );
        // The first column moves no further left; the last one stays.
        assert_eq!(op(&at(t), Some(0), Op::MoveColumn(-1)), None);
        assert_eq!(op("| a |\n|---|\n^", Some(0), Op::DeleteColumn), None);
    }

    #[test]
    fn the_caret_moves_with_its_cell() {
        let t = "| ab | c^d |\n|---|---|\n| x | y |";
        assert_eq!(
            op(t, None, Op::MoveColumn(-1)).unwrap(),
            "| c^d | ab |\n|---|---|\n| y | x |"
        );
        // Its column deleted: the cell now in its place. (Its row deleted:
        // the same column in the next row, `rows_move_insert_and_delete`.)
        assert_eq!(
            op("| a^b | cd |\n|---|---|", None, Op::DeleteColumn).unwrap(),
            "|^ cd |\n|---|"
        );
    }

    #[test]
    fn rows_move_insert_and_delete_as_rustrover() {
        let t = "| P | C |\n|---|---|\n| Linux | sh |\n| mac^OS | zsh |\n| Win | ps |";
        assert_eq!(
            op(t, None, Op::MoveRow(-1)).unwrap(),
            "| P | C |\n|---|---|\n| mac^OS | zsh |\n| Linux | sh |\n| Win | ps |"
        );
        assert_eq!(
            op(t, None, Op::MoveRow(1)).unwrap(),
            "| P | C |\n|---|---|\n| Linux | sh |\n| Win | ps |\n| mac^OS | zsh |"
        );
        // A blank row with the cells as wide as the row's.
        assert_eq!(
            op(t, None, Op::InsertRow { below: false }).unwrap(),
            "| P | C |\n|---|---|\n| Linux | sh |\n|       |     |\n| mac^OS | zsh |\n| Win | ps |"
        );
        assert_eq!(
            op(t, None, Op::InsertRow { below: true }).unwrap(),
            "| P | C |\n|---|---|\n| Linux | sh |\n| mac^OS | zsh |\n|       |     |\n| Win | ps |"
        );
        assert_eq!(
            op(t, None, Op::DeleteRow).unwrap(),
            "| P | C |\n|---|---|\n| Linux | sh |\n|^ Win | ps |"
        );
        // The first body row goes no higher; the header and the delimiter
        // neither move nor go.
        assert_eq!(op(t, Some(2), Op::MoveRow(-1)), None);
        assert_eq!(op(t, Some(0), Op::DeleteRow), None);
        assert_eq!(op(t, Some(1), Op::MoveRow(1)), None);
    }

    #[test]
    fn format_as_rustrover_aligned() {
        let f = |m: &str| run(m, format);
        // The probe's ragged table (Ctrl+Alt+L).
        assert_eq!(
            f("^|a|bb|c|\n|:-|:-:|-:|\n|1|22222|3|\n|x|y").unwrap(),
            "^| a |  bb   | c |\n|:--|:-----:|--:|\n| 1 | 22222 | 3 |\n| x |   y"
        );
        // No outer pipes.
        assert_eq!(
            f("^Name | Value\n--- | ---\none | 1\ntwo | 22").unwrap(),
            " ^Name | Value\n------|-------\n one  | 1\n two  | 22"
        );
        // Display widths: a CJK char takes two columns.
        assert_eq!(
            f("^| 名前 | 値 |\n| --- | --- |\n| 東京 | 1 |\n| é | 2 |").unwrap(),
            "^| 名前 | 値 |\n|------|----|\n| 東京 | 1  |\n| é    | 2  |"
        );
        // Escaped pipes count as written; a code span's pipe split it.
        assert_eq!(
            f("^| Op | M |\n| --- | --- |\n| `a \\| b` | or |\n| `x|y` | raw |").unwrap(),
            "^| Op       | M  |\n|----------|----|\n| `a \\| b` | or |\n| `x       | y` | raw |"
        );
        // Empty columns stay a column wide.
        assert_eq!(
            f("^|Name   |Value   |   |\n|---|---|---|\n|   |   |   |").unwrap(),
            "^| Name | Value |   |\n|------|-------|---|\n|      |       |   |"
        );
        // Formatted already: nothing to do.
        assert_eq!(f("^| a |\n|---|\n| 1 |"), None);
    }

    #[test]
    fn format_keeps_the_caret_and_what_was_typed_before_it() {
        let f = |m: &str| run(m, format);
        assert_eq!(
            f("| Name | Value |\n|------|-------|\n| abcdefgh^ |       |").unwrap(),
            "| Name     | Value |\n|----------|-------|\n| abcdefgh^ |       |"
        );
        // A space typed after a word stays, the caret after it.
        assert_eq!(
            f("| Name | V |\n|---|---|\n| ab ^ | x |").unwrap(),
            "| Name | V |\n|------|---|\n| ab ^  | x |"
        );
        // Right aligned: the caret stays after the same char.
        assert_eq!(
            f("| N | V |\n|--:|---|\n| 12^ | x |\n| 1 | y |").unwrap(),
            "|  N | V |\n|---:|---|\n| 12^ | x |\n|  1 | y |"
        );
    }

    #[test]
    fn edits_are_minimal() {
        let text = "| ab | cd |\n|---|---|\n| x | y |";
        let e = apply(text, 0, Some(1), Op::Align(Align::Right), 0..0).unwrap();
        assert_eq!(e.text, ":");
        assert_eq!(e.range.len(), 1);
    }

    #[test]
    fn selections_and_a_new_table() {
        let text = "| ab | cd |\n|---|---|\n| x | y |";
        let cols = column_cells(text, 0, 1);
        let chars: Vec<char> = text.chars().collect();
        let got: Vec<String> = cols.iter().map(|r| slice(&chars, r)).collect();
        assert_eq!(got, [" cd ", "---", " y "]);
        let row = row_cells(text, 0, 2).unwrap();
        assert_eq!(slice(&chars, &row), " x | y ");
        let e = insert_table("Text\n\n", 6, 3, 2);
        assert_eq!(
            apply_edit("Text\n\n", &e),
            "Text\n\n|^   |   |\n|---|---|\n|   |   |\n|   |   |"
        );
        let e = insert_table("Text", 2, 2, 1);
        assert_eq!(apply_edit("Text", &e), "Text\n\n|^   |\n|---|\n|   |");
    }

    #[test]
    fn at_selection_does_nothing_outside_a_table() {
        let e = at_selection(Op::DeleteRow)("plain", 2..2);
        assert_eq!(e.range, 2..2);
        assert!(e.text.is_empty());
    }

    #[test]
    fn pads_line_the_pipes_up_without_an_edit() {
        let text = "| Platform | C |\n| --- |:-:|\n| Linux | 東京 |";
        let t = Table::at(text, 0).unwrap();
        let p = pads(text, &t, None);
        assert!(pads(text, &t, Some(18)).is_empty(), "wider than the wrap");
        assert_eq!(pads(text, &t, Some(19)), p, "as wide as the wrap");
        let at = |s: &str| text.chars().count() - text[text.find(s).unwrap()..].chars().count();
        assert_eq!(
            p,
            [
                // ` C ` is 3 wide against ` 東京 `'s 6: centred.
                Pad {
                    offset: at(" C |"),
                    cols: 1,
                    after: false
                },
                Pad {
                    offset: at(" C |") + 3,
                    cols: 2,
                    after: true
                },
                // ` --- ` and ` Linux ` against ` Platform `.
                Pad {
                    offset: at(" --- |") + 5,
                    cols: 5,
                    after: true
                },
                Pad {
                    offset: at(":-:"),
                    cols: 1,
                    after: false
                },
                Pad {
                    offset: at(":-:") + 3,
                    cols: 2,
                    after: true
                },
                Pad {
                    offset: at(" Linux |") + 7,
                    cols: 3,
                    after: true
                },
            ]
        );
        assert!(pads(
            "a | b\n--|--\n",
            &Table::at("a | b\n--|--\n", 0).unwrap(),
            None
        )
        .is_empty());
    }
}
