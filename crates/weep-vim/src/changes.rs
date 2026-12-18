//! The change list, as Vim keeps it per file: where each change was made,
//! at most 100, a change on the row of the last one and within
//! `textwidth` columns of it moving that entry rather than adding one;
//! `g;` goes back through it, `g,` forward, and `'.` is its last entry.

use crate::engine::*;
use crate::motion::*;

/// How many places a file's change list keeps (Vim's `JUMPLISTSIZE`).
const CHANGES: usize = 100;

impl Exec<'_> {
    /// Notes in the change list a change made to the text since buffer
    /// `version`, at the last edit's place: a new entry for the first
    /// change of a command (an undo or a redo only moves the last one).
    pub fn note_change(&mut self, version: u64) {
        if self.buf.version() == version {
            return;
        }
        let len = self.buf.len_chars();
        let at = match self
            .buf
            .edits_since(version)
            .and_then(|e| e.last().copied())
        {
            Some(edit) => edit.offset.min(len),
            None => self.head().min(len),
        };
        let new = !self.view.change_open;
        self.view.change_open = true;
        self.sync_marks();
        let width = match self.vim.options.textwidth {
            0 => 79,
            w => w,
        };
        let (row, col) = (row_of(self.buf, at), col_of(self.buf, at));
        let buf = &*self.buf;
        let key = self.file_key();
        let list = &mut self.vim.marks.entry(key).or_default().changes;
        let add = match list.last() {
            None => true,
            Some(_) if !new => false,
            Some(&last) => {
                let last = last.min(len);
                row_of(buf, last) != row || col_of(buf, last).abs_diff(col) > width
            }
        };
        if add {
            list.push(at);
            if list.len() > CHANGES {
                list.remove(0);
            }
        } else if let Some(last) = list.last_mut() {
            *last = at;
        }
        self.view.change_at = usize::MAX;
        self.set_mark('.', at);
    }

    /// `g;` (`older`) and `g,`, `count` entries along the change list.
    pub fn change_list(&mut self, older: bool, count: usize) {
        self.sync_marks();
        let key = self.file_key();
        let list = self
            .vim
            .marks
            .get(&key)
            .map(|m| m.changes.clone())
            .unwrap_or_default();
        if list.is_empty() {
            self.error("E664: Changelist is empty");
            return;
        }
        let len = list.len() as isize;
        let at = self.view.change_at.min(list.len()) as isize;
        let step = if older {
            -(count as isize)
        } else {
            count as isize
        };
        let to = if at + step < 0 {
            if at == 0 {
                self.error("E662: At start of changelist");
                return;
            }
            0
        } else if at + step >= len {
            if at == len - 1 {
                self.error("E663: At end of changelist");
                return;
            }
            len - 1
        } else {
            at + step
        };
        self.view.change_at = to as usize;
        let at = clamp_normal(self.buf, list[to as usize]);
        self.set_carets(vec![at], 0);
    }
}
