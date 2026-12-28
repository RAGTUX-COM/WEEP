//! Insert and replace mode: typing at every caret through weep-text's own
//! commands, insert mode's Ctrl chords, and the end of an insert (its
//! count's repeats, one undo step, the record for `.`).

use crate::engine::*;
use crate::key::{Key, KeyCode};
use crate::motion::*;
use crate::normal::{shift_row, InsertHow};
use std::ops::Range;

impl Exec<'_> {
    /// `i`, `a`, `I`, `A`, `gI`, `gi`, `o`, `O` with a count.
    pub fn start_insert(
        &mut self,
        how: InsertHow,
        count: usize,
        dot: Option<(Vec<Key>, Option<usize>, Option<VisualExtent>)>,
    ) {
        let depth = self.buf.undo_depth();
        let b = &*self.buf;
        let heads = self.heads();
        let primary = self.primary();
        let mut repeat = Repeat::None;
        let moved: Option<Vec<usize>> = match how {
            InsertHow::Before => None,
            InsertHow::After => Some(
                heads
                    .iter()
                    .map(|&h| {
                        if h < line_end(b, row_of(b, h)) {
                            h + 1
                        } else {
                            h
                        }
                    })
                    .collect(),
            ),
            InsertHow::LineStart => Some(
                heads
                    .iter()
                    .map(|&h| first_non_blank(b, row_of(b, h)))
                    .collect(),
            ),
            InsertHow::Column0 => {
                Some(heads.iter().map(|&h| line_start(b, row_of(b, h))).collect())
            }
            InsertHow::LineEnd => Some(heads.iter().map(|&h| line_end(b, row_of(b, h))).collect()),
            InsertHow::Last => {
                let at = self.mark('^').map(|(_, at)| at);
                Some(vec![at.unwrap_or(heads[primary])])
            }
            InsertHow::Below | InsertHow::Above => {
                repeat = Repeat::OpenBelow;
                self.open_line(how == InsertHow::Below);
                None
            }
        };
        if let Some(heads) = moved {
            let primary = if heads.len() == 1 { 0 } else { primary };
            self.set_carets(heads, primary);
        }
        self.begin_insert_session(depth, count, repeat, dot, false);
    }

    /// A new row below (or above) each caret's, indented as its row, the
    /// caret on it.
    pub fn open_line(&mut self, below: bool) {
        let b = &*self.buf;
        let unit = b.indent.unit();
        let mut edits = Vec::new();
        let mut rows = std::collections::HashSet::new();
        for h in self.heads() {
            let row = row_of(b, h);
            if !rows.insert(row) {
                continue;
            }
            let line = b.line(row);
            let mut indent: String = line.chars().take_while(|c| is_blank_char(*c)).collect();
            if below && self.ctx.indenter && line.trim_end().ends_with(['{', '(', '[']) {
                indent.push_str(&unit);
            }
            let n = indent.chars().count();
            if below {
                let end = line_end(b, row);
                edits.push((end..end, format!("\n{indent}"), n + 1));
            } else {
                let start = line_start(b, row);
                edits.push((start..start, format!("{indent}\n"), n));
            }
        }
        let primary = self.primary().min(edits.len() - 1);
        self.cur
            .replace_ranges_with_carets(self.buf, edits, primary);
    }

    pub fn begin_insert_session(
        &mut self,
        depth: usize,
        count: usize,
        repeat: Repeat,
        dot: Option<(Vec<Key>, Option<usize>, Option<VisualExtent>)>,
        block: bool,
    ) {
        let depth = match &self.view.insert {
            Some(s) => s.depth.min(depth),
            None => depth,
        };
        self.note_line_undo();
        self.cur.commit();
        self.view.insert = Some(InsertSession {
            depth,
            count: count.max(1),
            repeat,
            keys: Vec::new(),
            dot,
            replaced: Vec::new(),
            block,
            register_pending: false,
            bare_end: self.bare_end,
        });
        self.view.mode = Mode::Insert;
        self.view.insert_normal = false;
    }

    /// A key in insert or replace mode, its change noted in the change
    /// list.
    pub fn insert_key(&mut self, key: Key) -> bool {
        let version = self.buf.version();
        let taken = self.typing_key(key);
        self.note_change(version);
        taken
    }

    fn typing_key(&mut self, key: Key) -> bool {
        if self.view.insert.is_none() {
            let depth = self.buf.undo_depth();
            self.begin_insert_session(depth, 1, Repeat::None, None, false);
        }
        if self
            .view
            .insert
            .as_ref()
            .is_some_and(|s| s.register_pending)
        {
            if let Some(s) = &mut self.view.insert {
                s.register_pending = false;
                s.keys.push(key);
            }
            if key.is_escape() {
                return true;
            }
            let name = if key.is_ctrl('w') { None } else { key.plain() };
            let text = match name {
                Some(c) => self.read_register(Some(c)).map(|r| r.text),
                None => self.word_under(self.head()).map(|(r, _)| self.buf.slice(r)),
            };
            match text {
                Some(t) if !t.is_empty() => self.cur.paste(self.buf, &t),
                _ => self.fail(),
            }
            return true;
        }
        if key.is_escape() {
            self.finish_insert();
            return true;
        }
        let handled = self.insert_edit(key);
        // Ctrl+O's command is not the insert's, nor what completion puts
        // in: `.` leaves them out.
        if handled && !key.is_ctrl('o') && !key.is_ctrl('n') && !key.is_ctrl('p') {
            if let Some(s) = &mut self.view.insert {
                s.keys.push(key);
            }
        }
        handled
    }

    fn insert_edit(&mut self, key: Key) -> bool {
        let replace = self.view.mode == Mode::Replace;
        let pairs = self.ctx.auto_pairs;
        if key.is_ctrl('o') {
            self.view.insert_normal = true;
            self.view.mode = Mode::Normal;
            return true;
        }
        if key.is_ctrl('r') {
            if let Some(s) = &mut self.view.insert {
                s.register_pending = true;
            }
            return true;
        }
        if key.is_enter() {
            self.cur.newline_with(self.buf, self.ctx.indenter);
            return true;
        }
        if key.is_backspace() {
            if replace {
                self.replace_backspace();
            } else {
                self.cur.backspace_with(self.buf, pairs);
            }
            return true;
        }
        if key.is_ctrl('w') || key.is_ctrl('u') {
            let word = key.is_ctrl('w');
            let b = &*self.buf;
            let pieces: Vec<Range<usize>> = self
                .heads()
                .into_iter()
                .map(|h| {
                    let start = line_start(b, row_of(b, h));
                    let from = if h == start {
                        h.saturating_sub(1)
                    } else if word {
                        let mut p = h;
                        while p > start && is_blank_char(ch(b, p - 1)) {
                            p -= 1;
                        }
                        if p > start {
                            let c = class(ch(b, p - 1), false);
                            while p > start && class(ch(b, p - 1), false) == c {
                                p -= 1;
                            }
                        }
                        p
                    } else {
                        let fnb = first_non_blank(b, row_of(b, h));
                        if h > fnb {
                            fnb
                        } else {
                            start
                        }
                    };
                    from..h
                })
                .collect();
            // Carets in one word take it once, and are one caret then.
            let mut p = 0;
            let mut edits: Vec<(Range<usize>, String, usize)> = Vec::new();
            for (i, piece) in pieces.into_iter().enumerate() {
                match edits.last_mut() {
                    Some((last, _, _)) if piece.start < last.end => last.end = piece.end,
                    _ => edits.push((piece, String::new(), 0)),
                }
                if i == self.primary() {
                    p = edits.len() - 1;
                }
            }
            self.cur.replace_ranges_with_carets(self.buf, edits, p);
            self.cur.commit();
            return true;
        }
        if key.is_ctrl('t') || key.is_ctrl('d') {
            let b = &*self.buf;
            let mut rows: Vec<usize> = self.heads().iter().map(|&h| row_of(b, h)).collect();
            rows.dedup();
            let edits: Vec<(Range<usize>, String)> = rows
                .into_iter()
                .filter_map(|row| shift_row(b, row, key.is_ctrl('t'), 1))
                .map(|(r, t, _)| (r, t))
                .collect();
            self.cur.replace_ranges_in_place(self.buf, edits);
            return true;
        }
        if key.is_ctrl('e') || key.is_ctrl('y') {
            let b = &*self.buf;
            let below = key.is_ctrl('e');
            let mut chars = Vec::new();
            for h in self.heads() {
                let p = point(b, h);
                let row = if below {
                    if p.row >= last_row(b) {
                        None
                    } else {
                        Some(p.row + 1)
                    }
                } else {
                    p.row.checked_sub(1)
                };
                let c = row
                    .filter(|&r| b.line_len(r) > p.column)
                    .map(|r| ch(b, line_start(b, r) + p.column));
                chars.push(c);
            }
            let Some(c) = chars.iter().flatten().next().copied() else {
                self.fail();
                return true;
            };
            self.cur.insert(self.buf, &c.to_string());
            return true;
        }
        if key.is_ctrl('a') {
            let text = self.vim.registers.inserted.clone();
            if !text.is_empty() {
                self.cur.insert(self.buf, &text);
            }
            return true;
        }
        if key.is_ctrl('n') || key.is_ctrl('p') {
            // The completion popup is the app's: open it, or move in it.
            self.out.push(Effect::Complete {
                forward: key.is_ctrl('n'),
            });
            return true;
        }
        if key.ctrl || key.alt {
            // Ctrl+V and the others are the app's.
            return false;
        }
        match key.code {
            KeyCode::Char(c) => {
                if replace {
                    self.replace_char(c);
                } else {
                    self.cur.type_char(self.buf, c, pairs, self.ctx.indenter);
                }
            }
            KeyCode::Tab => self.cur.tab(self.buf),
            KeyCode::Delete => self.cur.delete(self.buf),
            KeyCode::Insert => {
                self.view.mode = if replace { Mode::Insert } else { Mode::Replace };
            }
            KeyCode::Left | KeyCode::Right => {
                // Over a row's end only with `[` or `]` in `whichwrap`.
                let wrap = self.flags().wrap;
                let left = key.code == KeyCode::Left;
                let b = &*self.buf;
                let rows = b.line_count();
                let heads: Vec<usize> = self
                    .heads()
                    .into_iter()
                    .map(|h| {
                        let row = row_of(b, h);
                        if left && h > line_start(b, row) {
                            h - 1
                        } else if left && wrap.insert_left && row > 0 {
                            line_end(b, row - 1)
                        } else if !left && h < line_end(b, row) {
                            h + 1
                        } else if !left && wrap.insert_right && row + 1 < rows {
                            line_start(b, row + 1)
                        } else {
                            h
                        }
                    })
                    .collect();
                let p = self.primary();
                self.set_carets(heads, p);
            }
            KeyCode::Up => self.vertical(-1),
            KeyCode::Down => self.vertical(1),
            KeyCode::Home => {
                let b = &*self.buf;
                let heads: Vec<usize> = self
                    .heads()
                    .iter()
                    .map(|&h| line_start(b, row_of(b, h)))
                    .collect();
                let p = self.primary();
                self.set_carets(heads, p);
            }
            KeyCode::End => self.cur.move_line_end(self.buf, false),
            KeyCode::PageUp | KeyCode::PageDown => {
                let rows = self.ctx.viewport.rows.max(1) as isize;
                self.vertical(if key.code == KeyCode::PageUp {
                    -rows
                } else {
                    rows
                });
            }
            _ => return false,
        }
        true
    }

    /// Insert mode's Up, Down and the pages: each caret `delta` rows on,
    /// keeping its goal column, no further than the first or the last row
    /// Vim has ([`last_row`]: never onto the empty row after a final line
    /// break, unless it is a line Escape will keep: [`Exec::keep_last_line`]);
    /// a caret already at that end stays where it is.
    fn vertical(&mut self, delta: isize) {
        let bare_end = self.view.insert.as_ref().is_some_and(|s| s.bare_end);
        self.cur.move_each(self.buf, false, |b, sel, goal| {
            let p = point(b, sel.head);
            let column = goal.unwrap_or(p.column);
            let last = if bare_end {
                b.line_count() - 1
            } else {
                last_row(b)
            };
            let row = (p.row as isize + delta).clamp(0, last as isize) as usize;
            if row == p.row {
                return (sel.head, goal);
            }
            let head = b.point_to_offset(weep_text::Point::new(row, column));
            (head, Some(column))
        });
    }

    /// Replace mode's typing: over the char at each caret, or added at a
    /// row's end; what was there is kept for Backspace.
    fn replace_char(&mut self, c: char) {
        let b = &*self.buf;
        let mut originals = Vec::new();
        let edits: Vec<(Range<usize>, String, usize)> = self
            .heads()
            .into_iter()
            .map(|h| {
                if h < line_end(b, row_of(b, h)) {
                    originals.push(Some(ch(b, h)));
                    (h..h + 1, c.to_string(), 1)
                } else {
                    originals.push(None);
                    (h..h, c.to_string(), 1)
                }
            })
            .collect();
        let p = self.primary();
        self.cur.replace_ranges_with_carets(self.buf, edits, p);
        if let Some(s) = &mut self.view.insert {
            s.replaced.push(originals);
        }
    }

    fn replace_backspace(&mut self) {
        let originals = self.view.insert.as_mut().and_then(|s| s.replaced.pop());
        let heads = self.heads();
        let Some(originals) = originals.filter(|o| o.len() == heads.len()) else {
            self.cur.move_left(self.buf, false);
            return;
        };
        let edits: Vec<(Range<usize>, String, usize)> = heads
            .iter()
            .zip(originals)
            .filter(|(h, _)| **h > 0)
            .map(|(&h, o)| match o {
                Some(c) => (h - 1..h, c.to_string(), 0),
                None => (h - 1..h, String::new(), 0),
            })
            .collect();
        let p = self.primary().min(edits.len().saturating_sub(1));
        self.cur.replace_ranges_with_carets(self.buf, edits, p);
    }

    /// Escape in insert or replace mode.
    pub fn finish_insert(&mut self) {
        let Some(session) = self.view.insert.clone() else {
            self.view.mode = Mode::Normal;
            return;
        };
        if session.count > 1 {
            if let Some(s) = &mut self.view.insert {
                s.count = 1;
            }
            for _ in 1..session.count {
                if session.repeat == Repeat::OpenBelow {
                    self.open_line(true);
                }
                for &k in &session.keys {
                    self.insert_key(k);
                }
            }
        }
        self.view.insert = None;
        self.buf.merge_undo_steps(session.depth);
        self.keep_last_line(session.bare_end, session.depth);
        let mut typed = String::new();
        for k in &session.keys {
            if let Some(c) = k.plain() {
                typed.push(c);
            } else if k.is_enter() {
                typed.push('\n');
            } else if k.code == KeyCode::Tab {
                typed.push('\t');
            } else if k.is_backspace() {
                typed.pop();
            }
        }
        if !session.keys.is_empty() {
            self.vim.registers.inserted = typed;
        }
        let at = self.head();
        self.set_mark('^', at);
        let b = &*self.buf;
        let mut heads: Vec<usize> = self
            .heads()
            .into_iter()
            .map(|h| {
                if h > line_start(b, row_of(b, h)) {
                    h - 1
                } else {
                    h
                }
            })
            .collect();
        let mut primary = self.primary();
        if session.block {
            heads.truncate(1);
            primary = 0;
        }
        self.view.mode = Mode::Normal;
        self.view.insert_normal = false;
        let heads = heads
            .into_iter()
            .map(|h| clamp_normal(self.buf, h))
            .collect();
        self.set_carets(heads, primary);
        if let Some((mut keys, count, visual)) = session.dot {
            keys.extend(session.keys.iter().copied());
            keys.push(Key::esc());
            self.vim.last_change = Some(LastChange {
                keys,
                count,
                visual,
            });
        }
    }
}
