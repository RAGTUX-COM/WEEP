//! Insert mode: the cursor's carets are the truth here, so typing goes
//! through weep-text's own commands (auto-pairs, the indenter, one undo
//! group) and whatever else edits at the carets (completion, the IME) is
//! followed. The selection each caret came from is kept by its other end,
//! moved through the edits, and is the selection again on Escape.

use crate::engine::{Exec, Mode, Step};
use crate::keymap::Binding;
use crate::text::Range;
use weep_text::{Buffer, Cursor};
use weep_vim::{Effect, Key, KeyCode};

impl Exec<'_> {
    /// Moves the kept ends through what was edited since the last key.
    pub(crate) fn track_insert(&mut self) {
        let Some(ins) = &mut self.view.insert else {
            return;
        };
        let now = self.buf.version();
        if ins.version == now {
            return;
        }
        match self.buf.edits_since(ins.version) {
            Some(edits) => {
                for e in edits {
                    for a in ins.anchors.iter_mut().flatten() {
                        let end = e.offset + e.old_len;
                        if *a > end || (*a == end && (e.old_len > 0 || !ins.append)) {
                            *a = *a + e.new_len - e.old_len;
                        } else if *a > e.offset {
                            *a = e.offset + if ins.append { 0 } else { e.new_len };
                        }
                    }
                }
            }
            None => ins.anchors.iter_mut().for_each(|a| *a = None),
        }
        ins.version = now;
    }

    pub(crate) fn insert_key(&mut self, key: Key) -> bool {
        let plain = !key.ctrl && !key.alt;
        let held = !self.view.path.is_empty();
        if held && plain && key.code == KeyCode::Esc {
            // Escape lets go of the keys held (`j` of `jk`): they are typed
            // and insert mode goes on, as Helix has it.
            self.type_held();
            return true;
        }
        let mut path = self.view.path.clone();
        path.push(key);
        match self.hx.keymaps.lookup(Mode::Insert, &path).cloned() {
            Some(Binding::Menu(_)) => {
                self.view.typed.push(key);
                self.view.path = path;
                true
            }
            Some(binding) => {
                self.view.typed.clear();
                self.view.path.clear();
                self.run_in_insert(&binding);
                true
            }
            None if held => {
                self.type_held();
                if plain && matches!(key.code, KeyCode::Char(_)) {
                    // Typed with them, even one that begins a binding: `jjk`
                    // is three chars, as in Helix.
                    return self.type_key(key);
                }
                self.insert_key(key)
            }
            None => self.type_key(key),
        }
    }

    /// The keys held for a longer binding typed after all.
    pub(crate) fn type_held(&mut self) {
        self.view.typed.clear();
        for k in std::mem::take(&mut self.view.path) {
            self.type_key(k);
        }
    }

    /// A key with no binding in insert mode: a char is typed, anything
    /// else is the app's.
    fn type_key(&mut self, key: Key) -> bool {
        match key.code {
            KeyCode::Char(c) if !key.ctrl && !key.alt => {
                self.step(&Step::Type(c));
                true
            }
            _ => false,
        }
    }

    /// Does one step of an insert, and keeps it for `.`.
    pub(crate) fn step(&mut self, step: &Step) {
        match step {
            Step::Type(c) => {
                self.cur
                    .type_char(self.buf, *c, self.ctx.auto_pairs, self.ctx.indenter);
                self.note(Step::Type(*c));
            }
            Step::Register(name) => {
                let values = self.read_register(*name);
                self.insert_values(&values);
                self.note(Step::Register(*name));
            }
            Step::Run(binding) => self.run_in_insert(binding),
        }
    }

    fn note(&mut self, step: Step) {
        if let Some(ins) = &mut self.view.insert {
            ins.steps.push(step);
        }
    }

    /// A binding run from insert mode: the commands that know the mode act
    /// on the carets; any other sees a cursor at each caret, and insert
    /// mode goes on after it unless it left the mode.
    fn run_in_insert(&mut self, binding: &Binding) {
        let serial = self.view.insert.as_ref().map(|i| i.serial);
        let said = self.out.len();
        self.run_at_carets(binding);
        // A step of this insert, if it still is one; not what only asked the
        // app or waits for more (completion, a prompt, a register's name).
        let asked = self.out[said..]
            .iter()
            .any(|e| !matches!(e, Effect::Message(_) | Effect::Error(_)));
        let same = self.view.insert.as_ref().map(|i| i.serial) == serial;
        if same && !asked && self.view.wait.is_none() && self.view.prompt.is_none() {
            self.note(Step::Run(binding.clone()));
        }
    }

    fn run_at_carets(&mut self, binding: &Binding) {
        let aware = match binding {
            Binding::Command(ix) => INSERT_AWARE.contains(&crate::commands::COMMANDS[*ix].name),
            _ => false,
        };
        if aware {
            return self.run(binding);
        }
        let carets: Vec<usize> = self.cur.selections().iter().map(|s| s.head).collect();
        let primary = self.cur.primary_order();
        let ranges = carets.iter().map(|&c| Range::point(c)).collect();
        self.set_sel(ranges, primary);
        self.run(binding);
        if self.view.mode == Mode::Insert && self.view.insert.is_some() {
            let carets: Vec<usize> = self.view.sel.iter().map(|r| r.cursor(self.buf)).collect();
            let sels = carets
                .iter()
                .map(|&c| weep_text::Selection::caret(c))
                .collect();
            self.cur.set_selections(self.buf, sels, self.view.primary);
            if let Some(ins) = &mut self.view.insert {
                ins.anchors = vec![None; carets.len()];
                ins.version = self.buf.version();
            }
        }
    }

    /// A caret movement in insert mode: the selections behind the carets
    /// are let go.
    pub(crate) fn insert_move(&mut self, f: impl Fn(&mut Cursor, &Buffer)) {
        f(self.cur, self.buf);
        if let Some(ins) = &mut self.view.insert {
            ins.anchors.iter_mut().for_each(|a| *a = None);
        }
    }

    /// Escape: the carets become selections again and the typing one undo
    /// step.
    pub(crate) fn leave_insert(&mut self) {
        self.track_insert();
        let ranges = self.insert_ranges();
        let Some(ins) = self.view.insert.take() else {
            self.view.mode = Mode::Normal;
            return;
        };
        let primary = self.cur.primary_order();
        if self.buf.undo_depth() > ins.depth {
            self.modified_at(self.cur.cursor());
        }
        self.buf.merge_undo_steps(ins.depth);
        self.cur.commit();
        self.view.mode = Mode::Normal;
        self.set_sel(ranges, primary);
        // A macro's insert is the last one too; `.`'s own is the same again.
        if let (false, Some(command)) = (self.repeating, ins.command) {
            self.hx.last_insert = Some((command, ins.steps));
        }
    }

    /// The selection behind each caret of insert mode, as Escape makes it.
    fn insert_ranges(&self) -> Vec<Range> {
        let carets = self.cur.selections();
        let anchors = self
            .view
            .insert
            .as_ref()
            .filter(|i| i.anchors.len() == carets.len());
        carets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let c = s.head;
                match anchors.map(|ins| (ins.anchors[i], ins.append)) {
                    Some((Some(a), true)) if a < c => Range::new(a, c),
                    Some((Some(a), false)) if a > c => Range::new(a, c),
                    _ => Range::point(c),
                }
            })
            .collect()
    }

    /// The selections as a register reads them (`.`, `#`): in insert mode
    /// those behind the carets, `a`'s with the char the cursor is on.
    pub(crate) fn live_ranges(&mut self) -> Vec<Range> {
        if self.view.mode != Mode::Insert {
            return self.view.sel.clone();
        }
        self.track_insert();
        let len = self.len();
        self.insert_ranges()
            .into_iter()
            .map(|r| {
                if r.forward() && !r.is_empty() {
                    Range::new(r.anchor, crate::text::next(self.buf, r.head)).clamped(len)
                } else {
                    r.widened(self.buf)
                }
            })
            .collect()
    }

    /// A register's values typed at the carets, each caret its own; carets
    /// past the last value take that one again, as a paste does.
    pub(crate) fn insert_values(&mut self, values: &[String]) {
        let Some(last) = values.len().checked_sub(1) else {
            return;
        };
        let carets = self.cur.selections();
        let made = (0..carets.len())
            .map(|i| values[i.min(last)].len())
            .fold(0, usize::saturating_add);
        if !self.fits(made, carets.len() > values.len()) || !self.replay_fits(made) {
            return;
        }
        let primary = self.cur.primary_order();
        let edits = carets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let text = values[i.min(last)].clone();
                let end = text.chars().count();
                (s.range(), text, end)
            })
            .collect();
        self.cur
            .replace_ranges_with_carets(self.buf, edits, primary);
    }

    pub(crate) fn insert_newline(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.newline_with(self.buf, self.ctx.indenter);
        }
    }
    pub(crate) fn insert_tab(&mut self) {
        if self.view.mode == Mode::Insert {
            let unit = self.buf.indent.unit();
            self.cur.insert(self.buf, &unit);
        }
    }
    pub(crate) fn smart_tab(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.tab(self.buf);
        }
    }
    pub(crate) fn delete_char_backward(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.backspace_with(self.buf, self.ctx.auto_pairs);
        }
    }
    pub(crate) fn delete_char_forward(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.delete(self.buf);
        }
    }
    pub(crate) fn delete_word_backward(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.delete_word_backward(self.buf);
        }
    }
    pub(crate) fn delete_word_forward(&mut self) {
        if self.view.mode != Mode::Insert {
            return;
        }
        // Up to the next word's end, as Helix's does (weep-text's own
        // takes the blanks after the word too).
        let words = self
            .cur
            .selections()
            .iter()
            .map(|s| {
                let word = crate::movement::word_move(
                    self.buf,
                    Range::point(s.head),
                    1,
                    crate::movement::Word::NextEnd,
                    false,
                );
                s.head..word.head.max(s.head)
            })
            .collect();
        // Carets close together reach into the same word: it goes once.
        let edits = weep_text::union(words)
            .into_iter()
            .map(|r| (r, String::new()))
            .collect();
        self.cur.replace_ranges_in_place(self.buf, edits);
    }
    pub(crate) fn kill_to_line_start(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.delete_to_line_start(self.buf);
        }
    }
    pub(crate) fn kill_to_line_end(&mut self) {
        if self.view.mode == Mode::Insert {
            self.cur.delete_to_line_end(self.buf);
        }
    }
    pub(crate) fn commit_undo_checkpoint(&mut self) {
        if let Some(ins) = &mut self.view.insert {
            self.buf.merge_undo_steps(ins.depth);
            self.cur.commit();
            ins.depth = self.buf.undo_depth();
        }
    }
}

/// The commands that act on insert mode's carets themselves.
const INSERT_AWARE: &[&str] = &[
    "normal_mode",
    "insert_newline",
    "insert_tab",
    "smart_tab",
    "insert_register",
    "completion",
    "commit_undo_checkpoint",
    "delete_char_backward",
    "delete_char_forward",
    "delete_word_backward",
    "delete_word_forward",
    "kill_to_line_start",
    "kill_to_line_end",
    "move_char_left",
    "move_char_right",
    "move_line_up",
    "move_line_down",
    "move_visual_line_up",
    "move_visual_line_down",
    "goto_line_start",
    "goto_line_end",
    "goto_line_end_newline",
    "page_up",
    "page_down",
    "no_op",
];
