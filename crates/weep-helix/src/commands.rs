//! The static commands, by Helix's names: movement, changes, selection
//! manipulation, the tree's selections, the minor modes' leaves. Each
//! acts on every selection; what only the app can do goes out as an
//! [`Effect`], an IDE action by its Fleet or WEEP id.

use crate::engine::{
    Exec, Info, InsertState, Mode, Motion, ObjectKind, Step, Wait, KEY_TIME, MAX_COUNTED,
};
use crate::movement::{self, Word};
use crate::prompt::PromptKind;
use crate::text::{
    self, ch, first_non_blank, indent_of, line_after, line_end, line_start, mapped, row_of, Range,
};
use std::ops::Range as Span;
use unicode_segmentation::UnicodeSegmentation;
use weep_vim::{Effect, Focus, Key, KeyCode, ScrollTo};

pub struct Command {
    pub name: &'static str,
    pub doc: &'static str,
    pub(crate) run: fn(&mut Exec),
}

macro_rules! commands {
    ($($name:ident, $doc:expr;)*) => {
        /// Every static command: its name as a config binds it and what
        /// the key hints say of it.
        pub static COMMANDS: &[Command] = &[
            $(Command { name: stringify!($name), doc: $doc, run: |ex| ex.$name() },)*
        ];
    };
}

commands! {
    no_op, "Do nothing";
    move_char_left, "Move left";
    move_char_right, "Move right";
    move_line_up, "Move up";
    move_line_down, "Move down";
    move_visual_line_up, "Move up";
    move_visual_line_down, "Move down";
    extend_char_left, "Extend left";
    extend_char_right, "Extend right";
    extend_line_up, "Extend up";
    extend_line_down, "Extend down";
    extend_visual_line_up, "Extend up";
    extend_visual_line_down, "Extend down";
    move_next_word_start, "Move to start of next word";
    move_prev_word_start, "Move to start of previous word";
    move_next_word_end, "Move to end of next word";
    move_prev_word_end, "Move to end of previous word";
    move_next_long_word_start, "Move to start of next long word";
    move_prev_long_word_start, "Move to start of previous long word";
    move_next_long_word_end, "Move to end of next long word";
    extend_next_word_start, "Extend to start of next word";
    extend_prev_word_start, "Extend to start of previous word";
    extend_next_word_end, "Extend to end of next word";
    extend_next_long_word_start, "Extend to start of next long word";
    extend_prev_long_word_start, "Extend to start of previous long word";
    extend_next_long_word_end, "Extend to end of next long word";
    find_till_char, "Move till next occurrence of char";
    find_next_char, "Move to next occurrence of char";
    till_prev_char, "Move till previous occurrence of char";
    find_prev_char, "Move to previous occurrence of char";
    extend_till_char, "Extend till next occurrence of char";
    extend_next_char, "Extend to next occurrence of char";
    extend_till_prev_char, "Extend till previous occurrence of char";
    extend_prev_char, "Extend to previous occurrence of char";
    repeat_last_motion, "Repeat last motion";
    replace, "Replace with new char";
    replace_with_yanked, "Replace with yanked text";
    switch_case, "Switch (toggle) case";
    switch_to_uppercase, "Switch to uppercase";
    switch_to_lowercase, "Switch to lowercase";
    page_up, "Move page up";
    page_down, "Move page down";
    half_page_up, "Move half page up";
    half_page_down, "Move half page down";
    page_cursor_half_up, "Move page and cursor half up";
    page_cursor_half_down, "Move page and cursor half down";
    select_all, "Select whole document";
    select_regex, "Select all regex matches inside selections";
    split_selection, "Split selections on regex matches";
    split_selection_on_newline, "Split selection on newlines";
    merge_selections, "Merge selections";
    merge_consecutive_selections, "Merge consecutive selections";
    search, "Search for regex pattern";
    rsearch, "Reverse search for regex pattern";
    search_next, "Select next search match";
    search_prev, "Select previous search match";
    extend_search_next, "Add next search match to selection";
    extend_search_prev, "Add previous search match to selection";
    search_selection, "Use current selection as search pattern";
    search_selection_detect_word_boundaries, "Use current selection as the search pattern, automatically wrapping with `\\b` on word boundaries";
    global_search, "Global search in workspace folder";
    extend_line, "Select current line, if already selected, extend to another line based on the anchor";
    extend_line_below, "Select current line, if already selected, extend to next line";
    extend_line_above, "Select current line, if already selected, extend to previous line";
    extend_to_line_bounds, "Extend selection to line bounds";
    shrink_to_line_bounds, "Shrink selection to line bounds";
    delete_selection, "Delete selection";
    delete_selection_noyank, "Delete selection without yanking";
    change_selection, "Change selection";
    change_selection_noyank, "Change selection without yanking";
    collapse_selection, "Collapse selection into single cursor";
    flip_selections, "Flip selection cursor and anchor";
    ensure_selections_forward, "Ensure all selections face forward";
    insert_mode, "Insert before selection";
    append_mode, "Append after selection";
    command_mode, "Enter command mode";
    file_picker, "Open file picker";
    file_picker_in_current_directory, "Open file picker at current working directory";
    file_explorer, "Open file explorer at workspace root";
    code_action, "Perform code action";
    buffer_picker, "Open buffer picker";
    jumplist_picker, "Open jumplist picker";
    symbol_picker, "Open symbol picker";
    changed_file_picker, "Open changed file picker";
    select_references_to_symbol_under_cursor, "Select symbol references";
    workspace_symbol_picker, "Open workspace symbol picker";
    diagnostics_picker, "Open diagnostic picker";
    workspace_diagnostics_picker, "Open workspace diagnostic picker";
    insert_at_line_start, "Insert at start of line";
    insert_at_line_end, "Insert at end of line";
    open_below, "Open new line below selection";
    open_above, "Open new line above selection";
    normal_mode, "Enter normal mode";
    select_mode, "Enter selection extend mode";
    exit_select_mode, "Exit selection mode";
    goto_definition, "Goto definition";
    goto_declaration, "Goto declaration";
    add_newline_above, "Add newline above";
    add_newline_below, "Add newline below";
    goto_type_definition, "Goto type definition";
    goto_implementation, "Goto implementation";
    goto_file_start, "Goto line number <n> else file start";
    goto_file_end, "Goto file end";
    extend_to_file_start, "Extend to line number<n> else file start";
    extend_to_file_end, "Extend to file end";
    goto_file, "Goto files/URLs in selections";
    goto_reference, "Goto references";
    goto_window_top, "Goto window top";
    goto_window_center, "Goto window center";
    goto_window_bottom, "Goto window bottom";
    goto_last_accessed_file, "Goto last accessed file";
    goto_last_modification, "Goto last modification";
    goto_line, "Goto line";
    goto_last_line, "Goto last line";
    extend_to_last_line, "Extend to last line";
    goto_first_diag, "Goto first diagnostic";
    goto_last_diag, "Goto last diagnostic";
    goto_next_diag, "Goto next diagnostic";
    goto_prev_diag, "Goto previous diagnostic";
    goto_line_start, "Goto line start";
    goto_line_end, "Goto line end";
    goto_column, "Goto column";
    extend_to_column, "Extend to column";
    goto_next_buffer, "Goto next buffer";
    goto_previous_buffer, "Goto previous buffer";
    goto_line_end_newline, "Goto newline at line end";
    goto_first_nonwhitespace, "Goto first non-blank in line";
    trim_selections, "Trim whitespace from selections";
    extend_to_line_start, "Extend to line start";
    extend_to_first_nonwhitespace, "Extend to first non-blank in line";
    extend_to_line_end, "Extend to line end";
    extend_to_line_end_newline, "Extend to line end";
    delete_char_backward, "Delete previous char";
    delete_char_forward, "Delete next char";
    delete_word_backward, "Delete previous word";
    delete_word_forward, "Delete next word";
    kill_to_line_start, "Delete till start of line";
    kill_to_line_end, "Delete till end of line";
    undo, "Undo change";
    redo, "Redo change";
    earlier, "Move backward in history";
    later, "Move forward in history";
    commit_undo_checkpoint, "Commit changes to new checkpoint";
    yank, "Yank selection";
    yank_to_clipboard, "Yank selections to clipboard";
    yank_main_selection_to_clipboard, "Yank main selection to clipboard";
    yank_joined, "Join and yank selections";
    replace_selections_with_clipboard, "Replace selections by clipboard content";
    paste_after, "Paste after selection";
    paste_before, "Paste before selection";
    paste_clipboard_after, "Paste clipboard after selections";
    paste_clipboard_before, "Paste clipboard before selections";
    indent, "Indent selection";
    unindent, "Unindent selection";
    format_selections, "Format selection";
    join_selections, "Join lines inside selection";
    join_selections_space, "Join lines inside selection and select spaces";
    keep_selections, "Keep selections matching regex";
    remove_selections, "Remove selections matching regex";
    align_selections, "Align selections in column";
    keep_primary_selection, "Keep primary selection";
    remove_primary_selection, "Remove primary selection";
    completion, "Invoke completion popup";
    hover, "Show docs for item under cursor";
    toggle_comments, "Comment/uncomment selections";
    toggle_line_comments, "Line comment/uncomment selections";
    toggle_block_comments, "Block comment/uncomment selections";
    rotate_selections_forward, "Rotate selections forward";
    rotate_selections_backward, "Rotate selections backward";
    rotate_selection_contents_forward, "Rotate selection contents forward";
    rotate_selection_contents_backward, "Rotate selections contents backward";
    expand_selection, "Expand selection to parent syntax node";
    shrink_selection, "Shrink selection to previously expanded syntax node";
    select_next_sibling, "Select next sibling in the syntax tree";
    select_prev_sibling, "Select previous sibling the in syntax tree";
    move_parent_node_end, "Move to end of the parent node";
    move_parent_node_start, "Move to beginning of the parent node";
    extend_parent_node_end, "Extend to end of the parent node";
    extend_parent_node_start, "Extend to beginning of the parent node";
    jump_forward, "Jump forward on jumplist";
    jump_backward, "Jump backward on jumplist";
    save_selection, "Save current selection to jumplist";
    jump_view_right, "Jump to right split";
    jump_view_left, "Jump to left split";
    jump_view_up, "Jump to split above";
    jump_view_down, "Jump to split below";
    rotate_view, "Goto next window";
    hsplit, "Horizontal bottom split";
    vsplit, "Vertical right split";
    wclose, "Close window";
    wonly, "Close windows except current";
    select_register, "Select register";
    insert_register, "Insert register";
    align_view_middle, "Align view middle";
    align_view_top, "Align view top";
    align_view_center, "Align view center";
    align_view_bottom, "Align view bottom";
    scroll_up, "Scroll view up";
    scroll_down, "Scroll view down";
    match_brackets, "Goto matching bracket";
    surround_add, "Surround add";
    surround_replace, "Surround replace";
    surround_delete, "Surround delete";
    select_textobject_around, "Select around object";
    select_textobject_inner, "Select inside object";
    goto_next_function, "Goto next function";
    goto_prev_function, "Goto previous function";
    goto_next_class, "Goto next type definition";
    goto_prev_class, "Goto previous type definition";
    goto_next_parameter, "Goto next parameter";
    goto_prev_parameter, "Goto previous parameter";
    goto_next_comment, "Goto next comment";
    goto_prev_comment, "Goto previous comment";
    goto_next_paragraph, "Goto next paragraph";
    goto_prev_paragraph, "Goto previous paragraph";
    dap_launch, "Launch debug target";
    dap_restart, "Restart debugging session";
    dap_toggle_breakpoint, "Toggle breakpoint";
    dap_continue, "Continue program execution";
    dap_pause, "Pause program execution";
    dap_step_in, "Step in";
    dap_step_out, "Step out";
    dap_next, "Step to next";
    dap_variables, "List variables";
    dap_terminate, "End debug session";
    shell_pipe, "Pipe selections through shell command";
    shell_pipe_to, "Pipe selections into shell command ignoring output";
    shell_insert_output, "Insert shell command output before selections";
    shell_append_output, "Append shell command output after selections";
    shell_keep_pipe, "Filter selections with shell predicate";
    rename_symbol, "Rename symbol";
    increment, "Increment item under cursor";
    decrement, "Decrement item under cursor";
    record_macro, "Record macro";
    replay_macro, "Replay macro";
    command_palette, "Open command palette";
    insert_newline, "Insert newline char";
    insert_tab, "Insert tab char";
    smart_tab, "Insert tab if all cursors have all whitespace to their left; otherwise, run a separate command.";
    repeat_last_insert, "Repeat last insert";
    copy_selection_on_next_line, "Copy selection on next line";
    copy_selection_on_prev_line, "Copy selection on previous line";
    goto_word, "Jump to a two-character label";
    extend_to_word, "Extend to a two-character label";
    goto_last_modified_file, "Goto last modified file";
    select_all_siblings, "Select all siblings of the current node";
    select_all_children, "Select all children of the current node";
    goto_next_change, "Goto next change";
    goto_prev_change, "Goto previous change";
    goto_first_change, "Goto first change";
    goto_last_change, "Goto last change";
    goto_next_test, "Goto next test";
    goto_prev_test, "Goto previous test";
    goto_next_entry, "Goto next pairing";
    goto_prev_entry, "Goto previous pairing";
    goto_next_xml_element, "Goto next (X)HTML element";
    goto_prev_xml_element, "Goto previous (X)HTML element";
    swap_view_left, "Swap with left split";
    swap_view_right, "Swap with right split";
    swap_view_up, "Swap with split above";
    swap_view_down, "Swap with split below";
    goto_file_hsplit, "Goto files in selections (hsplit)";
    goto_file_vsplit, "Goto files in selections (vsplit)";
    hsplit_new, "Horizontal bottom split scratch buffer";
    vsplit_new, "Vertical right split scratch buffer";
    file_explorer_in_current_buffer_directory, "Open file explorer at current buffer's directory";
    dap_switch_thread, "Switch current thread";
    dap_switch_stack_frame, "Switch stack frame";
    dap_enable_exceptions, "Enable exception breakpoints";
    dap_disable_exceptions, "Disable exception breakpoints";
    dap_edit_condition, "Edit breakpoint condition on current line";
    dap_edit_log, "Edit breakpoint log message on current line";
}

/// What `mi` and `ma` take: the popup's rows.
pub(crate) fn object_info(around: bool) -> Info {
    let rows = [
        ("w", "Word"),
        ("W", "WORD"),
        ("p", "Paragraph"),
        ("t", "Type definition (tree-sitter)"),
        ("f", "Function (tree-sitter)"),
        ("a", "Argument/parameter"),
        ("c", "Comment (tree-sitter)"),
        ("T", "Test (tree-sitter)"),
        ("e", "Data structure entry (tree-sitter)"),
        ("x", "(X)HTML element (tree-sitter)"),
        ("g", "Change"),
        ("m", "Closest surrounding pair"),
        (" ", "... or any character acting as a pair"),
    ];
    Info {
        title: if around {
            "Match around".to_string()
        } else {
            "Match inside".to_string()
        },
        rows: rows
            .iter()
            .map(|(k, d)| (k.to_string(), d.to_string()))
            .collect(),
    }
}

/// A selection through edits: its start moves past text put in at it,
/// its end stays before text put in after it.
fn map_range(r: Range, lens: &[(Span<usize>, usize)]) -> Range {
    if r.is_empty() {
        return Range::point(mapped(r.head, lens, true));
    }
    let from = mapped(r.from(), lens, true);
    let to = mapped(r.to(), lens, false).max(from);
    Range::new(from, to).directed(r.forward())
}

/// The rows a range covers: its last row is the one of its last char.
fn rows_of(b: &weep_text::Buffer, r: Range) -> (usize, usize) {
    let first = row_of(b, r.from());
    let last = row_of(
        b,
        if r.to() > r.from() {
            r.to() - 1
        } else {
            r.to()
        },
    );
    (first, last.max(first))
}

const PAIRS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')];

/// `at`, or from the row after the final line break the last row with text
/// (the paragraph `mip` takes there).
fn on_text(b: &weep_text::Buffer, at: usize) -> usize {
    if !text::on_end_row(b, at) {
        return at;
    }
    let rows = (0..b.line_count()).rev();
    let row = rows.into_iter().find(|&row| b.line_len(row) > 0);
    row.map_or(at, |row| line_start(b, row))
}

/// The pair a surround char names: a bracket's two, else the char twice.
pub(crate) fn pair_of(c: char) -> (char, char) {
    PAIRS
        .iter()
        .find(|(o, e)| *o == c || *e == c)
        .copied()
        .unwrap_or((c, c))
}

/// The `count`th pair of `open` and `close` around `at` (a bracket under
/// the cursor is its own pair's): where the two chars are.
pub(crate) fn surround_pair(
    b: &weep_text::Buffer,
    at: usize,
    open: char,
    close: char,
    count: usize,
) -> Option<(usize, usize)> {
    use weep_vim::motion::scan_unmatched;
    if open == close {
        // A quote under the cursor is no pair's inside, as Helix has it.
        if ch(b, at) == Some(open) {
            return None;
        }
        let left = (0..at).rev().find(|&p| ch(b, p) == Some(open))?;
        let right = (at + 1..b.len_chars()).find(|&p| ch(b, p) == Some(open))?;
        return Some((left, right));
    }
    let mut left = if ch(b, at) == Some(open) {
        at
    } else {
        scan_unmatched(b, at, open, close, false)?
    };
    for _ in 1..count.max(1) {
        left = scan_unmatched(b, left, open, close, false)?;
    }
    let right = scan_unmatched(b, left + 1, open, close, true)?;
    Some((left, right))
}

/// The closest pair of any bracket around `at`; an opening bracket under
/// the cursor is not its own pair's inside here, as Helix has it.
pub(crate) fn closest_pair(
    b: &weep_text::Buffer,
    at: usize,
    count: usize,
) -> Option<(usize, usize)> {
    use weep_vim::motion::scan_unmatched;
    PAIRS
        .iter()
        .filter_map(|(o, c)| {
            let mut left = scan_unmatched(b, at, *o, *c, false)?;
            for _ in 1..count.max(1) {
                left = scan_unmatched(b, left, *o, *c, false)?;
            }
            let right = scan_unmatched(b, left + 1, *o, *c, true)?;
            (right >= at).then_some((left, right))
        })
        .min_by_key(|(l, r)| r - l)
}

/// `miw` and `maw`: the run of one kind of char under the cursor (a WORD
/// with `long`); around it, the blanks after it or else before it, a run of
/// blanks being itself either way.
pub(crate) fn word_object(
    b: &weep_text::Buffer,
    at: usize,
    long: bool,
    around: bool,
) -> Option<Span<usize>> {
    let kind = |c: char| {
        if c == '\n' {
            0
        } else if c.is_whitespace() {
            1
        } else if long || c.is_alphanumeric() || c == '_' {
            2
        } else {
            3
        }
    };
    let k = kind(ch(b, at)?);
    if k == 0 {
        return None;
    }
    let blank = |p: usize| matches!(ch(b, p), Some(' ' | '\t'));
    let mut from = at;
    while from > 0 && ch(b, from - 1).map(kind) == Some(k) {
        from -= 1;
    }
    let mut to = at + 1;
    while ch(b, to).map(kind) == Some(k) {
        to += 1;
    }
    if around && k != 1 {
        let mut t = to;
        while blank(t) {
            t += 1;
        }
        if t > to {
            to = t;
        } else {
            while from > 0 && blank(from - 1) {
                from -= 1;
            }
        }
    }
    Some(from..to)
}

impl Exec<'_> {
    fn no_op(&mut self) {}

    fn action(&mut self, id: &str) {
        self.out.push(Effect::Action(id.to_string()));
    }

    // ---- movement -------------------------------------------------------------

    fn horizontal(&mut self, forward: bool, extend: bool) {
        let n = self.count();
        let max = self.len();
        // One step looks at the text, a count of them only where a char may
        // be several code points; past the time a key has, by those.
        let plain = n.saturating_mul(self.view.sel.len()) > 1024 && text::is_plain(self.buf);
        let began = self.began;
        self.map_sel(|b, r| {
            let mut pos = r.cursor(b);
            let mut left = n;
            while !plain && left > 0 && pos != if forward { max } else { 0 } {
                pos = match forward {
                    true => text::next(b, pos),
                    false => text::prev(b, pos),
                };
                left -= 1;
                if left % 1024 == 1023 && began.elapsed() > KEY_TIME {
                    break;
                }
            }
            let pos = match forward {
                true => (pos + left).min(max),
                false => pos.saturating_sub(left),
            };
            r.put_cursor(b, pos, extend)
        });
    }

    /// By text lines. Select mode's `j` does not take the row after the
    /// final line break in, as Helix's.
    pub(crate) fn vertical(&mut self, rows: isize, extend: bool) {
        self.vertical_to(rows, extend, false);
    }
    fn vertical_to(&mut self, rows: isize, extend: bool, end_row: bool) {
        self.map_sel(|b, r| {
            let c = r.cursor(b);
            let row = row_of(b, c);
            let col = r.goal.unwrap_or(c - line_start(b, row));
            let last = text::end_row(b) as isize;
            let to = (row as isize + rows).clamp(0, last) as usize;
            if extend && !end_row && rows > 0 && text::on_end_row(b, line_start(b, to)) {
                return r;
            }
            let pos = line_start(b, to) + col.min(b.line_len(to));
            let mut out = r.put_cursor(b, pos, extend);
            out.goal = Some(col);
            out
        });
    }

    fn move_char_left(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_left(b, false));
        }
        self.horizontal(false, false);
    }
    fn move_char_right(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_right(b, false));
        }
        self.horizontal(true, false);
    }
    fn move_line_up(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_up(b, false));
        }
        let n = self.count() as isize;
        self.vertical(-n, false);
    }
    fn move_line_down(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_down(b, false));
        }
        let n = self.count() as isize;
        self.vertical(n, false);
    }
    /// `j` and `k`: by the rows a wrapped line is drawn in where the app
    /// says how they lie ([`crate::Context::visual`]), else by text lines.
    fn visual(&mut self, rows: isize, extend: bool) {
        let Some(visual) = self.ctx.visual else {
            return self.vertical(rows, extend);
        };
        if visual(self.buf, 0, 0, None).is_none() {
            return self.vertical(rows, extend);
        }
        self.map_sel(|b, r| {
            let Some((pos, column)) = visual(b, r.cursor(b), rows, r.goal) else {
                return r;
            };
            if extend && rows > 0 && text::on_end_row(b, pos) {
                return r;
            }
            let mut out = r.put_cursor(b, pos.min(b.len_chars()), extend);
            out.goal = Some(column);
            out
        });
    }
    /// Insert mode's Up and Down by the same rows.
    fn insert_visual(&mut self, rows: isize) {
        let laid_out = self
            .ctx
            .visual
            .filter(|v| v(self.buf, 0, 0, None).is_some());
        self.insert_move(|c, b| match laid_out {
            Some(visual) => {
                c.move_each(b, false, |b, s, goal| match visual(b, s.head, rows, goal) {
                    Some((to, goal)) => (to, Some(goal)),
                    None => (s.head, goal),
                })
            }
            None if rows < 0 => c.move_up(b, false),
            None => c.move_down(b, false),
        });
    }
    fn move_visual_line_up(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_visual(-1);
        }
        let n = self.count() as isize;
        self.visual(-n, false);
    }
    fn move_visual_line_down(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_visual(1);
        }
        let n = self.count() as isize;
        self.visual(n, false);
    }
    fn extend_char_left(&mut self) {
        self.horizontal(false, true);
    }
    fn extend_char_right(&mut self) {
        self.horizontal(true, true);
    }
    fn extend_line_up(&mut self) {
        let n = self.count() as isize;
        self.vertical(-n, true);
    }
    fn extend_line_down(&mut self) {
        let n = self.count() as isize;
        self.vertical(n, true);
    }
    fn extend_visual_line_up(&mut self) {
        let n = self.count() as isize;
        self.visual(-n, true);
    }
    fn extend_visual_line_down(&mut self) {
        let n = self.count() as isize;
        self.visual(n, true);
    }

    fn word(&mut self, target: Word, long: bool, extend: bool) {
        let n = self.count();
        self.map_sel(|b, r| {
            let word = movement::word_move(b, r, n, target, long);
            if extend {
                r.put_cursor(b, word.cursor(b), true)
            } else {
                word
            }
        });
    }

    fn move_next_word_start(&mut self) {
        self.word(Word::NextStart, false, false);
    }
    fn move_prev_word_start(&mut self) {
        self.word(Word::PrevStart, false, false);
    }
    fn move_next_word_end(&mut self) {
        self.word(Word::NextEnd, false, false);
    }
    fn move_prev_word_end(&mut self) {
        self.word(Word::PrevEnd, false, false);
    }
    fn move_next_long_word_start(&mut self) {
        self.word(Word::NextStart, true, false);
    }
    fn move_prev_long_word_start(&mut self) {
        self.word(Word::PrevStart, true, false);
    }
    fn move_next_long_word_end(&mut self) {
        self.word(Word::NextEnd, true, false);
    }
    fn extend_next_word_start(&mut self) {
        self.word(Word::NextStart, false, true);
    }
    fn extend_prev_word_start(&mut self) {
        self.word(Word::PrevStart, false, true);
    }
    fn extend_next_word_end(&mut self) {
        self.word(Word::NextEnd, false, true);
    }
    fn extend_next_long_word_start(&mut self) {
        self.word(Word::NextStart, true, true);
    }
    fn extend_prev_long_word_start(&mut self) {
        self.word(Word::PrevStart, true, true);
    }
    fn extend_next_long_word_end(&mut self) {
        self.word(Word::NextEnd, true, true);
    }

    fn wait_find(&mut self, forward: bool, till: bool, extend: bool) {
        self.view.wait = Some(Wait::Find {
            forward,
            till,
            extend,
        });
    }
    fn find_till_char(&mut self) {
        let e = self.extend();
        self.wait_find(true, true, e);
    }
    fn find_next_char(&mut self) {
        let e = self.extend();
        self.wait_find(true, false, e);
    }
    fn till_prev_char(&mut self) {
        let e = self.extend();
        self.wait_find(false, true, e);
    }
    fn find_prev_char(&mut self) {
        let e = self.extend();
        self.wait_find(false, false, e);
    }
    fn extend_till_char(&mut self) {
        self.wait_find(true, true, true);
    }
    fn extend_next_char(&mut self) {
        self.wait_find(true, false, true);
    }
    fn extend_till_prev_char(&mut self) {
        self.wait_find(false, true, true);
    }
    fn extend_prev_char(&mut self) {
        self.wait_find(false, false, true);
    }

    pub(crate) fn find(&mut self, c: char, forward: bool, till: bool, extend: bool) {
        let n = self.count();
        self.map_sel(
            |b, r| match movement::find_char(b, r.cursor(b), c, forward, till, n) {
                Some(pos) if extend => r.put_cursor(b, pos, true),
                Some(pos) => Range::point(r.cursor(b)).put_cursor(b, pos, true),
                None => r,
            },
        );
    }

    fn repeat_last_motion(&mut self) {
        match self.view.last_motion {
            Some(Motion::Find { ch, forward, till }) => {
                let e = self.extend();
                self.find(ch, forward, till, e);
            }
            Some(Motion::Object { around, name }) => self.textobject(around, name),
            Some(Motion::Command(ix)) => (COMMANDS[ix].run)(self),
            None => {}
        }
    }

    /// The key a command waited for.
    pub(crate) fn awaited(&mut self, wait: Wait, key: Key) {
        let c = match key.code {
            KeyCode::Char(c) if !key.ctrl && !key.alt => Some(c),
            KeyCode::Enter => Some('\n'),
            KeyCode::Tab => Some('\t'),
            _ => None,
        };
        let Some(c) = c else {
            return;
        };
        match wait {
            Wait::Find {
                forward,
                till,
                extend,
            } => {
                self.find(c, forward, till, extend);
                self.view.last_motion = Some(Motion::Find {
                    ch: c,
                    forward,
                    till,
                });
            }
            Wait::Replace => self.replace_with(c),
            Wait::Register => {
                self.view.register = Some(c);
                self.view.typed.clear();
                self.keep_pending = true;
            }
            Wait::InsertRegister => self.step(&Step::Register(c)),
            Wait::SurroundAdd => self.surround_add_with(c),
            Wait::SurroundReplaceFrom => {
                self.view.wait = Some(Wait::SurroundReplaceTo(c));
            }
            Wait::SurroundReplaceTo(from) => self.surround_change(from, Some(c)),
            Wait::SurroundDelete => self.surround_change(c, None),
            Wait::TextObject { around } => {
                self.textobject(around, c);
                self.view.last_motion = Some(Motion::Object { around, name: c });
            }
            Wait::Jump { first, extend } => self.jump_key(first, extend, c),
        }
    }

    fn goto_line_start(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_line_start(b, false));
        }
        let e = self.extend();
        self.go_line_start(e);
    }
    fn extend_to_line_start(&mut self) {
        self.go_line_start(true);
    }
    fn go_line_start(&mut self, extend: bool) {
        self.map_sel(|b, r| r.put_cursor(b, line_start(b, row_of(b, r.cursor(b))), extend));
    }

    fn goto_line_end(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_line_end(b, false));
        }
        let e = self.extend();
        self.go_line_end(e, false);
    }
    fn extend_to_line_end(&mut self) {
        self.go_line_end(true, false);
    }
    fn goto_line_end_newline(&mut self) {
        if self.view.mode == Mode::Insert {
            return self.insert_move(|c, b| c.move_line_end(b, false));
        }
        let e = self.extend();
        self.go_line_end(e, true);
    }
    fn extend_to_line_end_newline(&mut self) {
        self.go_line_end(true, true);
    }
    fn go_line_end(&mut self, extend: bool, newline: bool) {
        self.map_sel(|b, r| {
            let row = row_of(b, r.cursor(b));
            let (start, end) = (line_start(b, row), line_end(b, row));
            let pos = if newline || end == start {
                end
            } else {
                end - 1
            };
            r.put_cursor(b, pos, extend)
        });
    }

    fn goto_first_nonwhitespace(&mut self) {
        let e = self.extend();
        self.go_first_nonwhitespace(e);
    }
    fn extend_to_first_nonwhitespace(&mut self) {
        self.go_first_nonwhitespace(true);
    }
    fn go_first_nonwhitespace(&mut self, extend: bool) {
        self.map_sel(|b, r| r.put_cursor(b, first_non_blank(b, row_of(b, r.cursor(b))), extend));
    }

    fn go_row(&mut self, row: usize, extend: bool) {
        self.push_jump();
        let row = row.min(text::last_row(self.buf));
        self.map_sel(|b, r| r.put_cursor(b, line_start(b, row), extend));
    }

    fn goto_file_start(&mut self) {
        let e = self.extend();
        self.go_file_start(e);
    }
    fn extend_to_file_start(&mut self) {
        self.go_file_start(true);
    }
    fn go_file_start(&mut self, extend: bool) {
        let row = self.view.count.map_or(0, |n| n.max(1) - 1);
        self.go_row(row, extend);
    }

    fn goto_file_end(&mut self) {
        let e = self.extend();
        self.push_jump();
        let max = self.len();
        self.map_sel(|b, r| r.put_cursor(b, max, e));
    }
    fn extend_to_file_end(&mut self) {
        self.push_jump();
        let max = self.len();
        self.map_sel(|b, r| r.put_cursor(b, max, true));
    }

    fn goto_line(&mut self) {
        if let Some(n) = self.view.count {
            let e = self.extend();
            self.go_row(n.max(1) - 1, e);
        }
    }

    fn goto_last_line(&mut self) {
        let e = self.extend();
        let row = text::last_row(self.buf);
        self.go_row(row, e);
    }
    fn extend_to_last_line(&mut self) {
        let row = text::last_row(self.buf);
        self.go_row(row, true);
    }

    fn goto_column(&mut self) {
        let e = self.extend();
        self.go_column(e);
    }
    fn extend_to_column(&mut self) {
        self.go_column(true);
    }
    fn go_column(&mut self, extend: bool) {
        let n = self.count() - 1;
        self.map_sel(|b, r| {
            let row = row_of(b, r.cursor(b));
            let pos = line_start(b, row) + n.min(b.line_len(row).saturating_sub(1));
            r.put_cursor(b, pos, extend)
        });
    }

    fn window_row(&mut self, row: usize) {
        let e = self.extend();
        self.map_sel(|b, r| r.put_cursor(b, line_start(b, row), e));
    }
    /// The row `gt`, `gc` and `gb` go to, kept `scrolloff` clear of the
    /// view's first row and its last (the first wins on a short text).
    fn window_line(&mut self, row: impl Fn(usize, usize, usize) -> usize) {
        let (top, bottom) = self.view_rows();
        let so = self.hx.options.scrolloff;
        let so = so.min(self.ctx.viewport.rows.saturating_sub(1) / 2);
        let lowest = bottom.saturating_sub(so).max(top);
        let row = row(top, bottom, so).max(top + so).min(lowest);
        self.window_row(row);
    }
    fn goto_window_top(&mut self) {
        let n = self.count() - 1;
        self.window_line(|top, _, so| top + so + n);
    }
    fn goto_window_center(&mut self) {
        self.window_line(|top, bottom, _| top + (bottom - top) / 2);
    }
    fn goto_window_bottom(&mut self) {
        let n = self.count() - 1;
        self.window_line(|_, bottom, so| bottom.saturating_sub(so + n));
    }

    fn goto_last_modification(&mut self) {
        // `push_jump` below brings it up to date first.
        self.follow_places();
        if let Some(at) = self.view.last_modification {
            let e = self.extend();
            self.push_jump();
            self.map_sel(|b, r| r.put_cursor(b, at, e));
        }
    }

    fn goto_file(&mut self) {
        let r = self.primary();
        let mut path = r.text(self.buf);
        if r.len() <= 1 {
            // The path under the cursor: up to blanks and quotes.
            let stop = |c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | ')' | '<' | '>')
            };
            let at = r.cursor(self.buf);
            let mut from = at;
            while from > 0 && ch(self.buf, from - 1).is_some_and(|c| !stop(c)) {
                from -= 1;
            }
            let mut to = at;
            while ch(self.buf, to).is_some_and(|c| !stop(c)) {
                to += 1;
            }
            path = self.buf.slice(from..to);
        }
        let path = path.trim().to_string();
        if path.is_empty() {
            return;
        }
        if path.starts_with("http://") || path.starts_with("https://") {
            self.out.push(Effect::OpenUrl(path));
        } else {
            self.out.push(Effect::OpenFile {
                path,
                line: None,
                column: None,
            });
        }
    }

    fn goto_definition(&mut self) {
        self.push_jump();
        self.out.push(Effect::GotoDeclaration);
    }
    fn goto_declaration(&mut self) {
        self.goto_definition();
    }
    fn goto_type_definition(&mut self) {
        self.push_jump();
        self.action("go-to-type-declaration");
    }
    fn goto_implementation(&mut self) {
        self.push_jump();
        self.action("go-to-sub");
    }
    fn goto_reference(&mut self) {
        self.action("find-usages");
    }
    fn goto_last_accessed_file(&mut self) {
        self.action("goto/recent-file");
    }
    fn goto_next_buffer(&mut self) {
        let n = self.count() as isize;
        self.out.push(Effect::NextTab(n));
    }
    fn goto_previous_buffer(&mut self) {
        let n = self.count() as isize;
        self.out.push(Effect::NextTab(-n));
    }
    fn goto_next_diag(&mut self) {
        self.action("editor/go-to-next-problem");
    }
    fn goto_prev_diag(&mut self) {
        self.action("editor/go-to-previous-problem");
    }
    fn goto_first_diag(&mut self) {
        self.go_row(0, false);
        self.action("editor/go-to-next-problem");
    }
    fn goto_last_diag(&mut self) {
        let row = text::last_row(self.buf);
        self.go_row(row, false);
        let end = self.len();
        self.map_sel(|b, r| r.put_cursor(b, end, false));
        self.action("editor/go-to-previous-problem");
    }

    fn goto_next_paragraph(&mut self) {
        let (n, e) = (self.count(), self.extend());
        self.map_sel(|b, r| movement::next_paragraph(b, r, n, e));
    }
    fn goto_prev_paragraph(&mut self) {
        let (n, e) = (self.count(), self.extend());
        self.map_sel(|b, r| movement::prev_paragraph(b, r, n, e));
    }

    /// `]f` and its kin: the `count`th object starting after the cursor
    /// (ending before it, backward), selected whole.
    fn goto_object(&mut self, mut objects: Vec<Span<usize>>, forward: bool) {
        if objects.is_empty() {
            return;
        }
        if !forward {
            // The nearest end first.
            objects.sort_by_key(|o| (std::cmp::Reverse(o.end), o.start));
        }
        let n = self.count();
        let e = self.extend();
        self.map_sel(|b, r| {
            let c = r.cursor(b);
            let found = if forward {
                objects.iter().filter(|o| o.start > c).nth(n - 1)
            } else {
                // Those that end before the cursor.
                objects.iter().filter(|o| o.end < c).nth(n - 1)
            };
            match found {
                Some(o) if e => {
                    let pos = if forward {
                        o.end.saturating_sub(1)
                    } else {
                        o.start
                    };
                    r.put_cursor(b, pos, true)
                }
                Some(o) => Range::new(o.start, o.end).directed(forward),
                None => r,
            }
        });
    }

    fn tree_objects(&mut self, kind: ObjectKind) -> Vec<Span<usize>> {
        match self.ctx.syntax {
            Some(s) => s.objects(kind),
            None => {
                self.err("Syntax-tree is not available in current buffer");
                Vec::new()
            }
        }
    }

    /// Every argument and parameter in the text, in text order, each with
    /// its comma, as Helix selects them; read once from the text.
    fn arguments(&self) -> Vec<Span<usize>> {
        let text: Vec<char> = self.buf.rope().chars().collect();
        weep_vim::object::all_arguments(&text)
    }

    fn goto_next_function(&mut self) {
        let o = self.tree_objects(ObjectKind::Function);
        self.goto_object(o, true);
    }
    fn goto_prev_function(&mut self) {
        let o = self.tree_objects(ObjectKind::Function);
        self.goto_object(o, false);
    }
    fn goto_next_class(&mut self) {
        let o = self.tree_objects(ObjectKind::Class);
        self.goto_object(o, true);
    }
    fn goto_prev_class(&mut self) {
        let o = self.tree_objects(ObjectKind::Class);
        self.goto_object(o, false);
    }
    fn goto_next_comment(&mut self) {
        let o = self.tree_objects(ObjectKind::Comment);
        self.goto_object(o, true);
    }
    fn goto_prev_comment(&mut self) {
        let o = self.tree_objects(ObjectKind::Comment);
        self.goto_object(o, false);
    }
    fn goto_next_test(&mut self) {
        let o = self.tree_objects(ObjectKind::Test);
        self.goto_object(o, true);
    }
    fn goto_prev_test(&mut self) {
        let o = self.tree_objects(ObjectKind::Test);
        self.goto_object(o, false);
    }
    fn goto_next_entry(&mut self) {
        let o = self.tree_objects(ObjectKind::Entry);
        self.goto_object(o, true);
    }
    fn goto_prev_entry(&mut self) {
        let o = self.tree_objects(ObjectKind::Entry);
        self.goto_object(o, false);
    }
    fn goto_next_xml_element(&mut self) {
        let o = self.tree_objects(ObjectKind::Element);
        self.goto_object(o, true);
    }
    fn goto_prev_xml_element(&mut self) {
        let o = self.tree_objects(ObjectKind::Element);
        self.goto_object(o, false);
    }

    // ---- changes (the rows that differ from the file's version control) -----------

    fn changes(&mut self) -> Vec<Span<usize>> {
        match self.ctx.changes {
            Some(list) => list.to_vec(),
            None => {
                self.err("Diff is not available in current buffer");
                Vec::new()
            }
        }
    }

    /// A run of changed rows as a selection: its lines whole, or, where
    /// rows were deleted, the first char of the line after them.
    fn change_range(&self, rows: &Span<usize>) -> Range {
        let last = text::last_row(self.buf);
        let from = line_start(self.buf, rows.start.min(last));
        if rows.is_empty() {
            return Range::point(from);
        }
        Range::new(from, line_after(self.buf, (rows.end - 1).min(last)))
    }

    /// `]g` and `[g`: the `count`th run of changed rows that starts below
    /// the cursor's row (above it, backward), selected whole.
    fn goto_change(&mut self, forward: bool) {
        let changes = self.changes();
        if changes.is_empty() {
            return;
        }
        let (n, e) = (self.count(), self.extend());
        let found: Vec<Range> = self
            .view
            .sel
            .iter()
            .map(|r| {
                let row = row_of(self.buf, r.cursor(self.buf));
                let hunk = if forward {
                    changes.iter().filter(|h| h.start > row).nth(n - 1)
                } else {
                    changes
                        .iter()
                        .rev()
                        .filter(|h| h.start < row && h.end <= row)
                        .nth(n - 1)
                };
                match hunk {
                    Some(h) if e => {
                        let to = self.change_range(h);
                        let pos = if forward {
                            to.to().saturating_sub(1)
                        } else {
                            to.from()
                        };
                        r.put_cursor(self.buf, pos, true)
                    }
                    Some(h) => self.change_range(h),
                    None => *r,
                }
            })
            .collect();
        let p = self.view.primary;
        self.set_sel(found, p);
    }
    fn goto_next_change(&mut self) {
        self.goto_change(true);
    }
    fn goto_prev_change(&mut self) {
        self.goto_change(false);
    }
    fn goto_first_change(&mut self) {
        let changes = self.changes();
        if let Some(h) = changes.first() {
            let r = self.change_range(h);
            self.set_sel(vec![r], 0);
        }
    }
    fn goto_last_change(&mut self) {
        let changes = self.changes();
        if let Some(h) = changes.last() {
            let r = self.change_range(h);
            self.set_sel(vec![r], 0);
        }
    }

    // ---- `gw`: the jump labels ----------------------------------------------------

    /// The words in view a label goes on, nearest the cursor first: those
    /// after it and those before it in turn, the cursor's own left out.
    /// A word is two or more letters, digits or underscores.
    fn jump_targets(&self) -> Vec<Span<usize>> {
        let (top, bottom) = self.view_rows();
        let from = line_start(self.buf, top);
        let to = line_end(self.buf, bottom);
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let mut words: Vec<Span<usize>> = Vec::new();
        let mut start = None;
        for at in from..=to {
            let inside = at < to && ch(self.buf, at).is_some_and(word);
            match (start, inside) {
                (None, true) => start = Some(at),
                (Some(s), false) => {
                    if at - s >= 2 {
                        words.push(s..at);
                    }
                    start = None;
                }
                _ => {}
            }
        }
        let c = self.primary().cursor(self.buf);
        let mut after = words.iter().filter(|w| w.start > c);
        let mut before = words.iter().rev().filter(|w| w.end <= c);
        let mut out = Vec::new();
        loop {
            let (a, b) = (after.next(), before.next());
            if a.is_none() && b.is_none() {
                return out;
            }
            out.extend(a.cloned());
            out.extend(b.cloned());
        }
    }

    fn label_words(&mut self, extend: bool) {
        let alphabet: Vec<char> = self.hx.options.jump_alphabet.chars().collect();
        let n = alphabet.len();
        if n == 0 {
            return;
        }
        let targets = self.jump_targets();
        self.view.labels = targets
            .into_iter()
            .take(n * n)
            .enumerate()
            .map(|(i, word)| (word, [alphabet[i / n], alphabet[i % n]]))
            .collect();
        if !self.view.labels.is_empty() {
            self.view.wait = Some(Wait::Jump {
                first: None,
                extend,
            });
        }
    }
    fn goto_word(&mut self) {
        self.label_words(false);
    }
    fn extend_to_word(&mut self) {
        self.label_words(true);
    }

    /// A label's char: the first narrows the labels, the second jumps; a
    /// char no label has ends it.
    fn jump_key(&mut self, first: Option<char>, extend: bool, c: char) {
        let Some(first) = first else {
            if self.view.labels.iter().any(|(_, l)| l[0] == c) {
                self.view.wait = Some(Wait::Jump {
                    first: Some(c),
                    extend,
                });
            }
            return;
        };
        let Some((word, _)) = self
            .view
            .labels
            .iter()
            .find(|(_, l)| *l == [first, c])
            .cloned()
        else {
            return;
        };
        let r = self.primary();
        let to = if !extend {
            Range::new(word.start, word.end)
        } else if word.start < r.cursor(self.buf) {
            Range::new(r.to(), word.start)
        } else {
            Range::new(r.from(), word.end)
        };
        self.set_sel(vec![to], 0);
    }

    fn goto_last_modified_file(&mut self) {
        let here = self.ctx.file;
        let other = self
            .hx
            .modified
            .iter()
            .flatten()
            .find(|f| Some(f.as_str()) != here)
            .cloned();
        match other {
            Some(path) => self.out.push(Effect::Edit {
                path: Some(path),
                force: false,
            }),
            None => self.err("no other file was modified"),
        }
    }

    fn goto_next_parameter(&mut self) {
        let o = self.arguments();
        self.goto_object(o, true);
    }
    fn goto_prev_parameter(&mut self) {
        let o = self.arguments();
        self.goto_object(o, false);
    }

    // ---- the view ----------------------------------------------------------------

    fn page(&mut self, rows: isize) {
        let e = self.extend();
        self.vertical(rows, e);
        self.out.push(Effect::Scroll(rows));
    }
    fn page_up(&mut self) {
        if self.view.mode == Mode::Insert {
            let rows = self.ctx.viewport.rows.max(1);
            return self.insert_move(move |c, b| c.move_page(b, rows, true, false));
        }
        // The view at its top cannot move, and the cursor goes with it alone.
        if self.ctx.viewport.top > 0 {
            let rows = self.ctx.viewport.rows.max(1) as isize;
            self.page(-rows);
        }
    }
    fn page_down(&mut self) {
        if self.view.mode == Mode::Insert {
            let rows = self.ctx.viewport.rows.max(1);
            return self.insert_move(move |c, b| c.move_page(b, rows, false, false));
        }
        let rows = self.ctx.viewport.rows.max(1) as isize;
        let e = self.extend();
        // A whole page takes the row after the final line break in.
        self.vertical_to(rows, e, true);
        self.out.push(Effect::Scroll(rows));
    }
    fn half_page_up(&mut self) {
        self.page_cursor_half_up();
    }
    fn half_page_down(&mut self) {
        self.page_cursor_half_down();
    }
    fn page_cursor_half_up(&mut self) {
        let rows = (self.ctx.viewport.rows.max(2) / 2) as isize;
        self.page(-rows);
    }
    fn page_cursor_half_down(&mut self) {
        let rows = (self.ctx.viewport.rows.max(2) / 2) as isize;
        self.page(rows);
    }

    /// The view scrolled by rows, the cursor only moved to stay in it.
    fn scroll(&mut self, rows: isize) {
        let (top, bottom) = self.view_rows();
        let last = text::end_row(self.buf) as isize;
        let new_top = (top as isize + rows).clamp(0, last);
        // By what the top can move: at the text's start not at all.
        let new_bottom = (bottom as isize + new_top - top as isize).clamp(new_top, last);
        let row = row_of(self.buf, self.primary().cursor(self.buf)) as isize;
        let delta = if row < new_top {
            new_top - row
        } else if row > new_bottom {
            new_bottom - row
        } else {
            0
        };
        if delta != 0 {
            let e = self.extend();
            self.vertical_to(delta, e, true);
        }
        self.out.push(Effect::Scroll(rows));
    }
    fn scroll_up(&mut self) {
        let n = self.count() as isize;
        self.scroll(-n);
    }
    fn scroll_down(&mut self) {
        let n = self.count() as isize;
        self.scroll(n);
    }
    fn align_view_center(&mut self) {
        self.out.push(Effect::ScrollCaret(ScrollTo::Center));
    }
    fn align_view_middle(&mut self) {
        self.out.push(Effect::ScrollCaret(ScrollTo::Middle));
    }
    fn align_view_top(&mut self) {
        self.out.push(Effect::ScrollCaret(ScrollTo::Top));
    }
    fn align_view_bottom(&mut self) {
        self.out.push(Effect::ScrollCaret(ScrollTo::Bottom));
    }

    // ---- modes -------------------------------------------------------------------

    fn normal_mode(&mut self) {
        match self.view.mode {
            Mode::Insert => self.leave_insert(),
            _ => self.view.mode = Mode::Normal,
        }
    }
    fn select_mode(&mut self) {
        // Each selection at least a char wide, as Helix makes them: at the
        // text's end the char before the cursor.
        self.map_sel(|b, r| {
            if r.is_empty() && r.head == b.len_chars() {
                Range::new(r.head.saturating_sub(1), r.head)
            } else {
                r.widened(b)
            }
        });
        self.view.mode = Mode::Select;
    }
    fn exit_select_mode(&mut self) {
        if self.view.mode == Mode::Select {
            self.view.mode = Mode::Normal;
        }
    }

    /// Insert mode with a caret at each of `carets` (in text order), each
    /// with the other end of its selection, if it keeps one.
    pub(crate) fn enter_insert(
        &mut self,
        carets: Vec<usize>,
        anchors: Vec<Option<usize>>,
        append: bool,
        depth: usize,
    ) {
        let primary = self.view.primary.min(carets.len().saturating_sub(1));
        let sels = carets
            .iter()
            .map(|&c| weep_text::Selection::caret(c))
            .collect();
        self.cur.set_selections(self.buf, sels, primary);
        self.view.mode = Mode::Insert;
        self.view.rendered = None;
        self.view.inserts += 1;
        self.view.insert = Some(InsertState {
            depth,
            anchors,
            append,
            version: self.buf.version(),
            steps: Vec::new(),
            command: self.command,
            serial: self.view.inserts,
        });
    }

    fn insert_mode(&mut self) {
        let carets = self.view.sel.iter().map(Range::from).collect();
        let anchors = self.view.sel.iter().map(|r| Some(r.to())).collect();
        let depth = self.buf.undo_depth();
        self.enter_insert(carets, anchors, false, depth);
    }

    fn append_mode(&mut self) {
        let len = self.len();
        let depth = self.buf.undo_depth();
        // The last selection up to the text's end gets a line break after
        // what is typed there.
        let last = self.view.sel.last().copied();
        let breaks = last.is_some_and(|r| !r.is_empty() && r.to() == len);
        let mut carets: Vec<usize> = Vec::new();
        let mut anchors: Vec<Option<usize>> = Vec::new();
        let mut primary = 0;
        let mut touched = None;
        for (i, r) in self.view.sel.iter().enumerate() {
            // One before the cursor after the final line break stays on its
            // own char; that cursor has none to stay behind.
            let at_end = !r.is_empty() && r.to() == len && !breaks;
            let caret = if at_end {
                text::prev(self.buf, len)
            } else {
                r.to()
            };
            if touched == Some(r.from()) && !r.is_empty() {
                // Selections that touch are one.
                *carets.last_mut().expect("one touched") = caret;
            } else {
                carets.push(caret);
                anchors.push((!r.is_empty() && !at_end).then(|| r.from()));
            }
            touched = Some(r.to());
            if i == self.view.primary {
                primary = carets.len() - 1;
            }
        }
        if breaks {
            self.edit(vec![(len..len, "\n".to_string())]);
        }
        self.view.primary = primary;
        self.enter_insert(carets, anchors, true, depth);
    }

    fn insert_at_line_start(&mut self) {
        let b = &*self.buf;
        let carets: Vec<usize> = self
            .view
            .sel
            .iter()
            .map(|r| first_non_blank(b, row_of(b, r.cursor(b))))
            .collect();
        let anchors = vec![None; carets.len()];
        let depth = self.buf.undo_depth();
        self.enter_insert(carets, anchors, false, depth);
    }

    fn insert_at_line_end(&mut self) {
        let b = &*self.buf;
        let carets: Vec<usize> = self
            .view
            .sel
            .iter()
            .map(|r| line_end(b, row_of(b, r.cursor(b))))
            .collect();
        let anchors = vec![None; carets.len()];
        let depth = self.buf.undo_depth();
        self.enter_insert(carets, anchors, false, depth);
    }

    fn open(&mut self, below: bool) {
        let n = self.count();
        if n > 1 && n.saturating_mul(self.view.sel.len()) > MAX_COUNTED {
            self.err(format!(
                "Not done: one key opens {MAX_COUNTED} lines at most"
            ));
            return;
        }
        // The rows' indents, each line opened having its own.
        let widest = self
            .view
            .sel
            .iter()
            .map(|r| {
                let (first, last) = rows_of(self.buf, *r);
                indent_of(self.buf, if below { last } else { first }).len()
            })
            .sum::<usize>();
        if !self.fits(widest.saturating_mul(n), n > 1) {
            return;
        }
        let depth = self.buf.undo_depth();
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        // Where each new line's caret is in its edit's text.
        let mut carets_in: Vec<Vec<usize>> = Vec::new();
        for r in &self.view.sel {
            let (first, last) = rows_of(self.buf, *r);
            let row = if below { last } else { first };
            // The row after the final line break becomes the new line, which
            // `o` indents by the row before it.
            let on_end = below && row > 0 && text::on_end_row(self.buf, r.cursor(self.buf));
            let row = if on_end { row - 1 } else { row };
            let indent = indent_of(self.buf, row);
            let deeper = below
                && self.ctx.indenter
                && self.buf.line(row).trim_end().ends_with(['{', '(', '[']);
            let indent = if deeper {
                format!("{indent}{}", self.buf.indent.unit())
            } else {
                indent
            };
            let width = indent.chars().count();
            let (at, text, offsets) = if below && !on_end {
                let at = line_end(self.buf, row);
                let text = format!("\n{indent}").repeat(n);
                let offsets = (1..=n).map(|i| i * (width + 1)).collect();
                (at, text, offsets)
            } else {
                let at = if on_end {
                    self.len()
                } else {
                    line_start(self.buf, row)
                };
                let text = format!("{indent}\n").repeat(n);
                let offsets = (0..n).map(|i| i * (width + 1) + width).collect();
                (at, text, offsets)
            };
            edits.push((at..at, text));
            carets_in.push(offsets);
        }
        let lens = self.edit(edits);
        let mut carets = Vec::new();
        let mut shift = 0;
        for ((range, len), offsets) in lens.iter().zip(&carets_in) {
            for o in offsets {
                carets.push(range.start + shift + o);
            }
            shift += len;
        }
        let anchors = vec![None; carets.len()];
        self.view.primary = carets
            .len()
            .saturating_sub(1)
            .min(self.view.primary * n + n - 1);
        self.enter_insert(carets, anchors, false, depth);
    }
    fn open_below(&mut self) {
        self.open(true);
    }
    fn open_above(&mut self) {
        self.open(false);
    }

    fn add_newline(&mut self, below: bool) {
        let n = self.count();
        if !self.fits(n.saturating_mul(self.view.sel.len()), n > 1) {
            return;
        }
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        for r in &self.view.sel {
            let (first, last) = rows_of(self.buf, *r);
            let at = if below {
                line_end(self.buf, last)
            } else {
                line_start(self.buf, first)
            };
            if !edits.iter().any(|(e, _)| e.start == at) {
                edits.push((at..at, "\n".repeat(n)));
            }
        }
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        let ranges = old
            .iter()
            .map(|r| {
                // The text stays selected: lines above push it down, as any
                // line does the cursor after the final line break.
                let from = mapped(r.from(), &lens, !below || r.is_empty());
                Range::new(from, from + r.len()).directed(r.forward())
            })
            .collect();
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }
    fn add_newline_above(&mut self) {
        self.add_newline(false);
    }
    fn add_newline_below(&mut self) {
        self.add_newline(true);
    }

    fn command_mode(&mut self) {
        self.open_prompt(PromptKind::Command);
    }

    // ---- changes -------------------------------------------------------------------

    fn replace(&mut self) {
        self.view.wait = Some(Wait::Replace);
    }

    fn replace_with(&mut self, c: char) {
        let edits = self
            .view
            .sel
            .iter()
            .map(|r| {
                let mut text = String::new();
                for g in r.text(self.buf).graphemes(true) {
                    // A char for each, a line break left as it is.
                    match g.strip_suffix('\n') {
                        Some(before) => {
                            text.extend(before.chars().map(|_| c));
                            text.push('\n');
                        }
                        None => text.push(c),
                    }
                }
                (r.from()..r.to(), text)
            })
            .collect();
        self.replace_sel(edits);
    }

    /// Each selection's text replaced by `f` of it, the new text selected.
    fn replace_each(&mut self, f: impl Fn(usize, &str) -> String) {
        let edits = self
            .view
            .sel
            .iter()
            .enumerate()
            .map(|(i, r)| (r.from()..r.to(), f(i, &r.text(self.buf))))
            .collect();
        self.replace_sel(edits);
    }

    /// The selections' texts replaced (`edits`: each one's range and new
    /// text), the new texts selected.
    fn replace_sel(&mut self, edits: Vec<(Span<usize>, String)>) {
        let forward: Vec<bool> = self.view.sel.iter().map(Range::forward).collect();
        // The new lengths of them all: `edit` leaves out one that does
        // nothing (the cursor after the final line break has no text).
        let lens: Vec<(Span<usize>, usize)> = edits
            .iter()
            .map(|(r, t)| (r.clone(), t.chars().count()))
            .collect();
        let acts = |(r, len): &(Span<usize>, usize)| !r.is_empty() || *len > 0;
        if self.edit(edits).is_empty() && lens.iter().any(acts) {
            return self.adopt();
        }
        let mut shift = 0isize;
        let mut ranges = Vec::new();
        for ((range, len), fwd) in lens.iter().zip(forward) {
            let from = (range.start as isize + shift) as usize;
            ranges.push(Range::new(from, from + len).directed(fwd));
            shift += *len as isize - range.len() as isize;
        }
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }

    fn replace_with_yanked(&mut self) {
        let reg = self.view.register.unwrap_or('"');
        self.replace_from(reg);
    }
    fn replace_selections_with_clipboard(&mut self) {
        self.replace_from('+');
    }
    fn replace_from(&mut self, reg: char) {
        let values = self.read_register(reg);
        if values.is_empty() {
            return;
        }
        let n = self.count();
        if !self.copies_fit(&values, n) {
            return;
        }
        self.replace_each(|i, old| match old {
            // No text, nothing to replace.
            "" => String::new(),
            _ => values[i.min(values.len() - 1)].repeat(n),
        });
        self.exit_select_mode();
    }

    fn switch_case(&mut self) {
        self.replace_each(|_, t| {
            t.chars()
                .flat_map(|c| {
                    // One of the two is empty; a case may be several chars.
                    let lower = c.is_uppercase().then(|| c.to_lowercase());
                    let upper = (!c.is_uppercase()).then(|| c.to_uppercase());
                    lower
                        .into_iter()
                        .flatten()
                        .chain(upper.into_iter().flatten())
                })
                .collect()
        });
    }
    fn switch_to_uppercase(&mut self) {
        self.replace_each(|_, t| t.chars().flat_map(char::to_uppercase).collect());
    }
    fn switch_to_lowercase(&mut self) {
        self.replace_each(|_, t| t.chars().flat_map(char::to_lowercase).collect());
    }

    fn undo(&mut self) {
        for _ in 0..self.count() {
            if !self.buf.can_undo() {
                self.err("Already at oldest change");
                break;
            }
            self.cur.undo(self.buf);
        }
        self.adopt();
    }
    fn redo(&mut self) {
        for _ in 0..self.count() {
            if !self.buf.can_redo() {
                self.err("Already at newest change");
                break;
            }
            self.cur.redo(self.buf);
        }
        self.adopt();
    }
    fn earlier(&mut self) {
        self.undo();
    }
    fn later(&mut self) {
        self.redo();
    }

    fn yank_values(&mut self, reg: char, values: Vec<String>) {
        let n = values.len();
        self.write_register(reg, values);
        let s = if n == 1 { "" } else { "s" };
        self.msg(format!("yanked {n} selection{s} to register {reg}"));
    }
    fn yank(&mut self) {
        let reg = self.view.register.unwrap_or('"');
        let values = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
        self.yank_values(reg, values);
        self.exit_select_mode();
    }
    fn yank_to_clipboard(&mut self) {
        let values = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
        self.yank_values('+', values);
        self.exit_select_mode();
    }
    fn yank_main_selection_to_clipboard(&mut self) {
        let value = self.primary().text(self.buf);
        self.yank_values('+', vec![value]);
        self.exit_select_mode();
    }
    fn yank_joined(&mut self) {
        let reg = self.view.register.unwrap_or('"');
        let joined = self
            .view
            .sel
            .iter()
            .map(|r| r.text(self.buf))
            .collect::<Vec<_>>()
            .join("\n");
        self.yank_values(reg, vec![joined]);
        self.exit_select_mode();
    }

    /// Whether `n` copies of the register's `values`, one value a
    /// selection, are few enough ([`Exec::fits`]).
    fn copies_fit(&mut self, values: &[String], n: usize) -> bool {
        let sels = self.view.sel.len();
        let one = (0..sels)
            .map(|i| values[i.min(values.len() - 1)].len())
            .fold(0, usize::saturating_add);
        self.fits(one.saturating_mul(n), n > 1 || sels > values.len())
    }

    pub(crate) fn paste(&mut self, reg: char, after: bool) {
        let values = self.read_register(reg);
        if values.is_empty() {
            return;
        }
        let n = self.count();
        if !self.copies_fit(&values, n) {
            return;
        }
        let linewise = values.iter().any(|v| v.ends_with('\n'));
        let b = &*self.buf;
        let edits: Vec<(Span<usize>, String)> = self
            .view
            .sel
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (first, last) = rows_of(b, *r);
                let at = match (linewise, after) {
                    (true, true) => line_after(b, last),
                    (true, false) => line_start(b, first),
                    (false, true) => r.to(),
                    (false, false) => r.from(),
                };
                let mut text = values[i.min(values.len() - 1)].repeat(n);
                // A line pasted after a last line that has no line break.
                if linewise
                    && after
                    && at == b.len_chars()
                    && ch(b, at.wrapping_sub(1)) != Some('\n')
                    && at > 0
                {
                    text = format!("\n{}", text.trim_end_matches('\n'));
                }
                (at..at, text)
            })
            .collect();
        let old = self.view.sel.clone();
        let select = self.view.mode == Mode::Select;
        let lens = self.edit(edits);
        if select || lens.len() != old.len() {
            let ranges = old.iter().map(|r| map_range(*r, &lens)).collect();
            let p = self.view.primary;
            return self.set_sel(ranges, p);
        }
        let mut shift = 0;
        let mut ranges = Vec::new();
        for (range, len) in &lens {
            let from = range.start + shift;
            ranges.push(Range::new(from, from + len));
            shift += len;
        }
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }
    fn paste_after(&mut self) {
        let reg = self.view.register.unwrap_or('"');
        self.paste(reg, true);
    }
    fn paste_before(&mut self) {
        let reg = self.view.register.unwrap_or('"');
        self.paste(reg, false);
    }
    fn paste_clipboard_after(&mut self) {
        self.paste('+', true);
    }
    fn paste_clipboard_before(&mut self) {
        self.paste('+', false);
    }

    /// Deletes every selection, a cursor left where each was.
    fn delete_sel(&mut self, yank: bool) {
        if yank {
            let reg = self.view.register.unwrap_or('"');
            if reg != '_' {
                let values = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
                self.write_register(reg, values);
            }
        }
        let edits = self
            .view
            .sel
            .iter()
            .map(|r| (r.from()..r.to(), String::new()))
            .collect();
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        let ranges = old
            .iter()
            .map(|r| Range::point(mapped(r.from(), &lens, false)))
            .collect();
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }
    fn delete_selection(&mut self) {
        self.delete_sel(true);
        self.exit_select_mode();
    }
    fn delete_selection_noyank(&mut self) {
        self.delete_sel(false);
        self.exit_select_mode();
    }

    fn change(&mut self, yank: bool) {
        let depth = self.buf.undo_depth();
        if yank {
            let reg = self.view.register.unwrap_or('"');
            if reg != '_' {
                let values = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
                self.write_register(reg, values);
            }
        }
        // Whole lines, and nothing else, leave a line of their indent (one
        // for lines that touch, no indent at the text's end).
        let b = &*self.buf;
        let whole = |r: &Range| {
            let (first, last) = rows_of(b, *r);
            r.from() == line_start(b, first)
                && r.to() == line_after(b, last)
                && r.text(b).contains('\n')
        };
        let lines = self.view.sel.iter().all(whole);
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        let mut primary = 0;
        for (i, r) in self.view.sel.iter().enumerate() {
            match edits.last_mut() {
                Some((last, _)) if lines && last.end == r.from() => last.end = r.to(),
                _ => edits.push((r.from()..r.to(), String::new())),
            }
            if i == self.view.primary {
                primary = edits.len() - 1;
            }
        }
        if lines {
            for (r, text) in &mut edits {
                if r.end < b.len_chars() {
                    *text = indent_of(b, row_of(b, r.start));
                }
                text.push('\n');
            }
        }
        self.view.primary = primary;
        let typed: Vec<usize> = edits
            .iter()
            .map(|(_, t)| t.chars().count().saturating_sub(1))
            .collect();
        let starts: Vec<usize> = edits.iter().map(|(r, _)| r.start).collect();
        let lens = self.edit(edits);
        let carets: Vec<usize> = starts
            .iter()
            .zip(typed)
            .map(|(s, n)| mapped(*s, &lens, false) + n)
            .collect();
        let anchors = vec![None; carets.len()];
        self.enter_insert(carets, anchors, false, depth);
    }
    fn change_selection(&mut self) {
        self.change(true);
    }
    fn change_selection_noyank(&mut self) {
        self.change(false);
    }

    /// The rows the selections cover, each once.
    fn selected_rows(&self) -> Vec<usize> {
        let mut rows = Vec::new();
        for r in &self.view.sel {
            let (first, last) = rows_of(self.buf, *r);
            for row in first..=last {
                if rows.last() != Some(&row) {
                    rows.push(row);
                }
            }
        }
        rows.dedup();
        rows
    }

    fn remap(&mut self, old: Vec<Range>, lens: &[(Span<usize>, usize)]) {
        let ranges = old.iter().map(|r| map_range(*r, lens)).collect();
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }

    fn indent(&mut self) {
        let n = self.count();
        let rows = self.selected_rows();
        let one = self.buf.indent.unit();
        if !self.fits(
            rows.len().saturating_mul(one.len()).saturating_mul(n),
            n > 1,
        ) {
            return;
        }
        let unit = one.repeat(n);
        let edits = rows
            .into_iter()
            .filter(|&row| self.buf.line_len(row) > 0)
            .map(|row| {
                let at = line_start(self.buf, row);
                (at..at, unit.clone())
            })
            .collect();
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        self.remap(old, &lens);
        self.exit_select_mode();
    }

    fn unindent(&mut self) {
        let width = self.buf.indent.width.max(1) * self.count();
        let edits = self
            .selected_rows()
            .into_iter()
            .filter_map(|row| {
                let line = self.buf.line(row);
                let mut cols = 0;
                let mut chars = 0;
                for c in line.chars() {
                    if cols >= width {
                        break;
                    }
                    match c {
                        ' ' => cols += 1,
                        '\t' => cols += self.buf.indent.width.max(1),
                        _ => break,
                    }
                    chars += 1;
                }
                let at = line_start(self.buf, row);
                (chars > 0).then(|| (at..at + chars, String::new()))
            })
            .collect();
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        self.remap(old, &lens);
        self.exit_select_mode();
    }

    fn format_selections(&mut self) {
        self.out.push(Effect::FormatSelection);
    }

    fn join(&mut self, select_space: bool) {
        // No count: Helix joins a single line with the next, once.
        let n = 1;
        let b = &*self.buf;
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        let last_row = text::end_row(b);
        for r in &self.view.sel {
            let (first, last) = rows_of(b, *r);
            let end = if first == last { first + n } else { last };
            for row in first..end.min(last_row) {
                let start = line_end(b, row);
                let mut stop = line_start(b, row + 1);
                while matches!(ch(b, stop), Some(' ' | '\t')) {
                    stop += 1;
                }
                let sep = if stop == line_end(b, row + 1) {
                    ""
                } else {
                    " "
                };
                if !edits.iter().any(|(e, _)| e.start == start) {
                    edits.push((start..stop, sep.to_string()));
                }
            }
        }
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        if select_space {
            let mut shift = 0isize;
            let mut ranges = Vec::new();
            for (range, len) in &lens {
                let from = (range.start as isize + shift) as usize;
                if *len > 0 {
                    ranges.push(Range::new(from, from + len));
                }
                shift += *len as isize - range.len() as isize;
            }
            if !ranges.is_empty() {
                return self.set_sel(ranges, 0);
            }
        }
        self.remap(old, &lens);
    }
    fn join_selections(&mut self) {
        self.join(false);
    }
    fn join_selections_space(&mut self) {
        self.join(true);
    }

    fn align_selections(&mut self) {
        let b = &*self.buf;
        // The selections of each row, in order: column k of every row is aligned.
        let mut rows: Vec<Vec<Range>> = Vec::new();
        let mut last_row = usize::MAX;
        for r in &self.view.sel {
            let (first, last) = rows_of(b, *r);
            if first != last {
                self.err("align cannot work with multi line selections");
                return;
            }
            if first != last_row {
                rows.push(Vec::new());
                last_row = first;
            }
            rows.last_mut().expect("a row was pushed").push(*r);
        }
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let mut added = vec![0usize; rows.len()];
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        for k in 0..columns {
            let col = |r: &Range| r.to() - line_start(b, row_of(b, r.from()));
            let target = rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| row.get(k).map(|r| col(r) + added[i]))
                .max()
                .unwrap_or(0);
            for (i, row) in rows.iter().enumerate() {
                if let Some(r) = row.get(k) {
                    let pad = target - (col(r) + added[i]);
                    if pad > 0 {
                        edits.push((r.from()..r.from(), " ".repeat(pad)));
                        added[i] += pad;
                    }
                }
            }
        }
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        self.remap(old, &lens);
    }

    fn number(&mut self, delta: i64) {
        let delta = delta * self.count() as i64;
        let b = &*self.buf;
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        for r in &self.view.sel {
            let Some((range, radix)) = weep_vim::motion::number_at(b, r.from()) else {
                continue;
            };
            // The number the selection is on, not one further along the row.
            if range.start > r.to().max(r.from() + 1) - 1 {
                continue;
            }
            let Some(new) = weep_vim::motion::add_to_number(&b.slice(range.clone()), radix, delta)
            else {
                continue;
            };
            if !edits.iter().any(|(e, _)| *e == range) {
                edits.push((range, new));
            }
        }
        if edits.is_empty() {
            return;
        }
        let lens = self.edit(edits);
        let mut shift = 0isize;
        let mut ranges = Vec::new();
        for (range, len) in &lens {
            let from = (range.start as isize + shift) as usize;
            ranges.push(Range::new(from, from + len));
            shift += *len as isize - range.len() as isize;
        }
        self.set_sel(ranges, 0);
    }
    fn increment(&mut self) {
        self.number(1);
    }
    fn decrement(&mut self) {
        self.number(-1);
    }

    fn toggle_comments(&mut self) {
        self.action("comment-line");
    }
    fn toggle_line_comments(&mut self) {
        self.action("comment-line");
    }
    fn toggle_block_comments(&mut self) {
        self.action("comment-block");
    }

    // ---- selections -------------------------------------------------------------------

    fn select_all(&mut self) {
        let len = self.len();
        self.set_sel(vec![Range::new(0, len)], 0);
    }

    fn select_regex(&mut self) {
        self.open_prompt(PromptKind::Select);
    }
    fn split_selection(&mut self) {
        self.open_prompt(PromptKind::Split);
    }
    fn keep_selections(&mut self) {
        self.open_prompt(PromptKind::Keep);
    }
    fn remove_selections(&mut self) {
        self.open_prompt(PromptKind::Remove);
    }
    fn search(&mut self) {
        self.open_prompt(PromptKind::Search { forward: true });
    }
    fn rsearch(&mut self) {
        self.open_prompt(PromptKind::Search { forward: false });
    }
    fn shell_pipe(&mut self) {
        self.open_prompt(PromptKind::Pipe);
    }
    fn shell_pipe_to(&mut self) {
        self.open_prompt(PromptKind::PipeTo);
    }
    fn shell_insert_output(&mut self) {
        self.open_prompt(PromptKind::InsertOutput);
    }
    fn shell_append_output(&mut self) {
        self.open_prompt(PromptKind::AppendOutput);
    }
    fn shell_keep_pipe(&mut self) {
        self.open_prompt(PromptKind::KeepPipe);
    }

    fn split_selection_on_newline(&mut self) {
        let b = &*self.buf;
        let mut ranges = Vec::new();
        for r in &self.view.sel {
            let (first, last) = rows_of(b, *r);
            if first == last {
                ranges.push(*r);
                continue;
            }
            for row in first..=last {
                let from = line_start(b, row).max(r.from());
                let to = line_end(b, row).min(r.to());
                if to >= from {
                    ranges.push(Range::new(from, to));
                }
            }
        }
        self.set_sel(ranges, 0);
    }

    fn merge_selections(&mut self) {
        let from = self.view.sel.first().map_or(0, Range::from);
        let to = self.view.sel.last().map_or(0, Range::to);
        self.set_sel(vec![Range::new(from, to)], 0);
    }

    fn merge_consecutive_selections(&mut self) {
        let mut out: Vec<Range> = Vec::new();
        let mut primary = 0;
        for (i, r) in self.view.sel.iter().enumerate() {
            match out.last_mut() {
                Some(last) if last.to() == r.from() => {
                    *last = Range::new(last.from(), r.to());
                }
                _ => out.push(*r),
            }
            if i == self.view.primary {
                primary = out.len() - 1;
            }
        }
        self.set_sel(out, primary);
    }

    fn collapse_selection(&mut self) {
        self.map_sel(|b, r| Range::point(r.cursor(b)));
    }
    fn flip_selections(&mut self) {
        self.map_sel(|_, r| r.flip());
    }
    fn ensure_selections_forward(&mut self) {
        self.map_sel(|_, r| r.directed(true));
    }
    fn keep_primary_selection(&mut self) {
        let r = self.primary();
        self.set_sel(vec![r], 0);
    }
    fn remove_primary_selection(&mut self) {
        if self.view.sel.len() == 1 {
            self.err("no selections remaining");
            return;
        }
        let p = self.view.primary;
        let mut ranges = self.view.sel.clone();
        ranges.remove(p);
        let p = p.min(ranges.len() - 1);
        self.set_sel(ranges, p);
    }

    fn trim_selections(&mut self) {
        let b = &*self.buf;
        let mut ranges = Vec::new();
        let mut primary = 0;
        for (i, r) in self.view.sel.iter().enumerate() {
            let (mut from, mut to) = (r.from(), r.to());
            while from < to && ch(b, from).is_some_and(char::is_whitespace) {
                from += 1;
            }
            while to > from && ch(b, to - 1).is_some_and(char::is_whitespace) {
                to -= 1;
            }
            if to > from {
                if i == self.view.primary {
                    primary = ranges.len();
                }
                ranges.push(Range::new(from, to).directed(r.forward()));
            }
        }
        if ranges.is_empty() {
            return self.collapse_selection();
        }
        self.set_sel(ranges, primary);
    }

    fn copy_on_line(&mut self, down: bool) {
        let n = self.count();
        let b = &*self.buf;
        let last_row = text::end_row(b);
        let mut ranges = self.view.sel.clone();
        let mut primary = self.view.primary;
        let mut full = false;
        let began = self.began;
        'all: for (i, r) in self.view.sel.iter().enumerate() {
            // The cells the anchor and the cursor stand on.
            let (head, anchor) = if r.anchor < r.head {
                (text::prev(b, r.head), r.anchor)
            } else {
                (r.head, text::prev(b, r.anchor))
            };
            let cell = |p: usize| {
                let row = row_of(b, p);
                (row, p - line_start(b, row))
            };
            let ((hr, hc), (ar, ac)) = (cell(head), cell(anchor));
            let height = hr.abs_diff(ar) + 1;
            let mut made = 0;
            let mut step = 1;
            while made < n {
                let offset = step * height;
                let (h_row, a_row) = if down {
                    (hr + offset, ar + offset)
                } else if hr.max(ar) + height > offset {
                    // One that would begin above the first row begins on it.
                    (hr.saturating_sub(offset), ar.saturating_sub(offset))
                } else {
                    break;
                };
                if h_row > last_row || a_row > last_row {
                    break;
                }
                if n > 1 && ranges.len() >= MAX_COUNTED.max(self.view.sel.len())
                    || step % 1024 == 0 && began.elapsed() > KEY_TIME
                {
                    full = true;
                    break 'all;
                }
                // Lines too short for the columns are passed over.
                if hc <= b.line_len(h_row) && ac <= b.line_len(a_row) {
                    let a = line_start(b, a_row) + ac;
                    let h = line_start(b, h_row) + hc;
                    let copy = Range::point(a).put_cursor(b, h, true);
                    ranges.push(copy);
                    if i == self.view.primary {
                        primary = ranges.len() - 1;
                    }
                    made += 1;
                }
                step += 1;
            }
        }
        self.set_sel(ranges, primary);
        if full {
            self.err(format!(
                "Stopped: one key makes {MAX_COUNTED} selections at most, in {} s",
                KEY_TIME.as_secs()
            ));
        }
    }
    fn copy_selection_on_next_line(&mut self) {
        self.copy_on_line(true);
    }
    fn copy_selection_on_prev_line(&mut self) {
        self.copy_on_line(false);
    }

    fn rotate(&mut self, forward: bool) {
        let len = self.view.sel.len();
        let n = self.count() % len;
        self.view.primary = if forward {
            (self.view.primary + n) % len
        } else {
            (self.view.primary + len - n) % len
        };
    }
    fn rotate_selections_forward(&mut self) {
        self.rotate(true);
    }
    fn rotate_selections_backward(&mut self) {
        self.rotate(false);
    }

    fn rotate_contents(&mut self, forward: bool) {
        let texts: Vec<String> = self.view.sel.iter().map(|r| r.text(self.buf)).collect();
        let len = texts.len();
        let n = self.count() % len;
        self.replace_each(|i, _| {
            let from = if forward {
                (i + len - n) % len
            } else {
                (i + n) % len
            };
            texts[from].clone()
        });
        self.rotate(forward);
    }
    fn rotate_selection_contents_forward(&mut self) {
        self.rotate_contents(true);
    }
    fn rotate_selection_contents_backward(&mut self) {
        self.rotate_contents(false);
    }

    fn extend_lines(&mut self, below: bool) {
        let n = self.count();
        self.map_sel(|b, r| {
            let (first, last) = rows_of(b, r);
            let start = line_start(b, first);
            let end = line_after(b, last);
            let whole = r.from() == start && r.to() == end;
            let more = if whole { n } else { n - 1 };
            if below {
                let last_row = text::end_row(b);
                Range::new(start, line_after(b, (last + more).min(last_row)))
            } else {
                Range::new(end, line_start(b, first.saturating_sub(more)))
            }
        });
    }
    fn extend_line_below(&mut self) {
        self.extend_lines(true);
    }
    fn extend_line_above(&mut self) {
        self.extend_lines(false);
    }
    fn extend_line(&mut self) {
        let below = self.primary().forward();
        self.extend_lines(below);
    }

    fn extend_to_line_bounds(&mut self) {
        self.map_sel(|b, r| {
            let (first, last) = rows_of(b, r);
            Range::new(line_start(b, first), line_after(b, last)).directed(r.forward())
        });
    }

    fn shrink_to_line_bounds(&mut self) {
        self.map_sel(|b, r| {
            let (first, last) = rows_of(b, r);
            if first == last {
                return r;
            }
            let mut from = r.from();
            let mut to = r.to();
            if from != line_start(b, first) {
                from = line_start(b, first + 1);
            }
            if to != line_after(b, last) {
                to = line_start(b, last);
            }
            if to <= from {
                return r;
            }
            Range::new(from, to).directed(r.forward())
        });
    }

    // ---- the tree ----------------------------------------------------------------------

    fn tree(&mut self, f: impl Fn(&dyn crate::engine::Syntax, &Range) -> Option<Span<usize>>) {
        let Some(syntax) = self.ctx.syntax else {
            self.err("Syntax-tree is not available in current buffer");
            return;
        };
        self.map_sel(|_, r| match f(syntax, &r) {
            Some(span) if !span.is_empty() => {
                Range::new(span.start, span.end).directed(r.forward())
            }
            _ => r,
        });
    }
    fn expand_selection(&mut self) {
        let before = (self.view.sel.clone(), self.view.primary);
        self.tree(|s, r| s.expand(r.from()..r.to()));
        if self.view.sel != before.0 {
            self.view
                .expanded
                .push((before.0, before.1, self.view.sel.clone()));
        }
    }
    /// Back to what `Alt-o` grew from, else to the node's first child.
    fn shrink_selection(&mut self) {
        match self.view.expanded.pop() {
            Some((sel, primary, grown)) if grown == self.view.sel => self.set_sel(sel, primary),
            _ => {
                self.view.expanded.clear();
                self.tree(|s, r| s.shrink(r.from()..r.to(), r.from()));
            }
        }
    }
    /// Every selection replaced by the nodes `f` names for it (one that
    /// gets none stays).
    fn tree_all(&mut self, f: impl Fn(&dyn crate::engine::Syntax, &Range) -> Vec<Span<usize>>) {
        let Some(syntax) = self.ctx.syntax else {
            self.err("Syntax-tree is not available in current buffer");
            return;
        };
        let mut out = Vec::new();
        let mut primary = 0;
        for (i, r) in self.view.sel.iter().enumerate() {
            let found: Vec<Range> = f(syntax, r)
                .into_iter()
                .filter(|s| !s.is_empty())
                .map(|s| Range::new(s.start, s.end).directed(r.forward()))
                .collect();
            if i == self.view.primary {
                // The primary stays on the node its cursor was in.
                let c = r.cursor(self.buf);
                let own = found.iter().position(|f| f.from() <= c && c < f.to());
                primary = out.len() + own.unwrap_or(0);
            }
            if found.is_empty() {
                out.push(*r);
            } else {
                out.extend(found);
            }
        }
        self.set_sel(out, primary);
    }
    fn select_all_siblings(&mut self) {
        self.tree_all(|s, r| s.siblings(r.from()..r.to()));
    }
    fn select_all_children(&mut self) {
        self.tree_all(|s, r| s.children(r.from()..r.to()));
    }
    fn select_next_sibling(&mut self) {
        self.tree(|s, r| s.sibling(r.from()..r.to(), true));
    }
    fn select_prev_sibling(&mut self) {
        self.tree(|s, r| s.sibling(r.from()..r.to(), false));
    }
    fn parent_node(&mut self, end: bool, extend: bool) {
        let Some(syntax) = self.ctx.syntax else {
            self.err("Syntax-tree is not available in current buffer");
            return;
        };
        self.map_sel(|b, r| match syntax.expand(r.from()..r.to()) {
            Some(span) => {
                let pos = if end {
                    span.end.saturating_sub(1)
                } else {
                    span.start
                };
                r.put_cursor(b, pos, extend)
            }
            None => r,
        });
    }
    fn move_parent_node_end(&mut self) {
        self.parent_node(true, false);
    }
    fn move_parent_node_start(&mut self) {
        self.parent_node(false, false);
    }
    fn extend_parent_node_end(&mut self) {
        self.parent_node(true, true);
    }
    fn extend_parent_node_start(&mut self) {
        self.parent_node(false, true);
    }

    // ---- match mode ----------------------------------------------------------------------

    fn match_brackets(&mut self) {
        let e = self.extend();
        self.map_sel(|b, r| {
            let c = r.cursor(b);
            let here = ch(b, c);
            let on = PAIRS
                .iter()
                .find(|(o, cl)| here == Some(*o) || here == Some(*cl));
            let pos = match on {
                Some((o, cl)) if here == Some(*o) => {
                    weep_vim::motion::scan_unmatched(b, c + 1, *o, *cl, true)
                }
                Some((o, cl)) => weep_vim::motion::scan_unmatched(b, c, *o, *cl, false),
                None => closest_pair(b, c, 1).map(|(_, right)| right),
            };
            match pos {
                Some(pos) => r.put_cursor(b, pos, e),
                None => r,
            }
        });
    }

    fn surround_add(&mut self) {
        self.view.wait = Some(Wait::SurroundAdd);
    }
    fn surround_replace(&mut self) {
        self.view.wait = Some(Wait::SurroundReplaceFrom);
    }
    fn surround_delete(&mut self) {
        self.view.wait = Some(Wait::SurroundDelete);
    }
    fn select_textobject_around(&mut self) {
        self.view.wait = Some(Wait::TextObject { around: true });
    }
    fn select_textobject_inner(&mut self) {
        self.view.wait = Some(Wait::TextObject { around: false });
    }

    fn surround_add_with(&mut self, c: char) {
        let (open, close) = pair_of(c);
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        for r in &self.view.sel {
            edits.push((r.from()..r.from(), open.to_string()));
            edits.push((r.to()..r.to(), close.to_string()));
        }
        let old = self.view.sel.clone();
        self.edit(edits);
        let ranges = old
            .iter()
            .enumerate()
            .map(|(i, r)| Range::new(r.from() + 2 * i, r.to() + 2 * i + 2).directed(r.forward()))
            .collect();
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }

    /// `md` (no `to`) and `mr`: the pair `from` names round each cursor
    /// (`m`: the closest) deleted or made `to`'s.
    fn surround_change(&mut self, from: char, to: Option<char>) {
        let n = self.count();
        let b = &*self.buf;
        let mut edits: Vec<(Span<usize>, String)> = Vec::new();
        for r in &self.view.sel {
            let found = if from == 'm' {
                closest_pair(b, r.cursor(b), n)
            } else {
                let (o, c) = pair_of(from);
                surround_pair(b, r.cursor(b), o, c, n)
            };
            let Some((left, right)) = found else {
                self.err("Surround pair not found around all cursors");
                return;
            };
            let (open, close) = match to {
                Some(c) => {
                    let (o, c) = pair_of(c);
                    (o.to_string(), c.to_string())
                }
                None => (String::new(), String::new()),
            };
            if edits
                .iter()
                .any(|(e, _)| e.start == left || e.start == right)
            {
                self.err("Cursors overlap for a single surround pair range");
                return;
            }
            edits.push((left..left + 1, open));
            edits.push((right..right + 1, close));
        }
        let old = self.view.sel.clone();
        let lens = self.edit(edits);
        let ranges = old
            .iter()
            .map(|r| {
                let from = mapped(r.from(), &lens, false);
                let to = mapped(r.to(), &lens, false).max(from);
                Range::new(from, to).directed(r.forward())
            })
            .collect();
        let p = self.view.primary;
        self.set_sel(ranges, p);
    }

    pub(crate) fn textobject(&mut self, around: bool, name: char) {
        let n = self.count();
        let objects = match name {
            'f' => Some(self.tree_objects(ObjectKind::Function)),
            't' => Some(self.tree_objects(ObjectKind::Class)),
            'c' => Some(self.tree_objects(ObjectKind::Comment)),
            'T' | 'e' | 'x' => {
                let kind = match name {
                    'T' => ObjectKind::Test,
                    'e' => ObjectKind::Entry,
                    _ => ObjectKind::Element,
                };
                match (around, self.ctx.syntax) {
                    (true, _) => Some(self.tree_objects(kind)),
                    (false, Some(s)) => Some(s.objects_inside(kind)),
                    (false, None) => Some(self.tree_objects(kind)),
                }
            }
            'g' => {
                let changes = self.changes();
                let ranges: Vec<Range> = self
                    .view
                    .sel
                    .iter()
                    .map(|r| {
                        let row = row_of(self.buf, r.cursor(self.buf));
                        match changes.iter().find(|h| h.start <= row && row < h.end) {
                            Some(h) => self.change_range(h),
                            None => *r,
                        }
                    })
                    .collect();
                let p = self.view.primary;
                return self.set_sel(ranges, p);
            }
            _ => None,
        };
        self.map_sel(|b, r| {
            let c = r.cursor(b);
            let span: Option<Span<usize>> = match name {
                'w' | 'W' => word_object(b, c, name == 'W', around),
                'a' => weep_vim::object::object(b, c, name, !around, n).map(|s| s.range),
                'p' => weep_vim::object::object(b, on_text(b, c), 'p', !around, n).map(|s| {
                    let first = row_of(b, s.range.start);
                    let last = row_of(b, s.range.end.max(s.range.start + 1) - 1);
                    line_start(b, first)..line_after(b, last)
                }),
                'T' | 'e' | 'x' => objects.as_ref().and_then(|list| {
                    list.iter()
                        .filter(|o| o.start <= c && c < o.end)
                        .min_by_key(|o| o.len())
                        .cloned()
                }),
                'f' | 't' | 'c' => objects.as_ref().and_then(|list| {
                    let o = list
                        .iter()
                        .filter(|o| o.start <= c && c < o.end)
                        .min_by_key(|o| o.len())?;
                    if around || name == 'c' {
                        return Some(o.clone());
                    }
                    // Inside: the body, from its opening brace.
                    let brace = (o.start..o.end).find(|&p| ch(b, p) == Some('{'));
                    Some(brace.map_or(o.clone(), |p| p..o.end))
                }),
                _ => {
                    let found = if name == 'm' {
                        closest_pair(b, c, n)
                    } else {
                        let (o, cl) = pair_of(name);
                        surround_pair(b, c, o, cl, n)
                    };
                    found.map(|(left, right)| {
                        if around {
                            left..right + 1
                        } else {
                            left + 1..right
                        }
                    })
                }
            };
            match span {
                Some(s) if s.end > s.start => Range::new(s.start, s.end),
                _ => r,
            }
        });
    }

    // ---- registers, macros, the jumplist ---------------------------------------------------

    fn select_register(&mut self) {
        self.view.wait = Some(Wait::Register);
    }
    fn insert_register(&mut self) {
        if self.view.mode == Mode::Insert {
            self.view.wait = Some(Wait::InsertRegister);
        }
    }

    fn record_macro(&mut self) {
        if let Some((reg, mut keys)) = self.hx.recording.take() {
            // The keys that stopped it are not the macro's.
            let n = self.view.typed.len().min(keys.len());
            keys.truncate(keys.len() - n);
            let text = crate::keymap::keys_text(&keys);
            self.write_register(reg, vec![text]);
            self.msg(format!("Recorded to register [{reg}]"));
        } else {
            let reg = self.view.register.unwrap_or('@');
            self.hx.recording = Some((reg, Vec::new()));
            self.msg(format!("Recording to register [{reg}]"));
        }
    }

    fn replay_macro(&mut self) {
        let reg = self.view.register.unwrap_or('@');
        let n = self.count();
        if self.hx.recording.as_ref().is_some_and(|(r, _)| *r == reg) {
            self.err("Cannot replay from a register being recorded to");
            return;
        }
        let Some(text) = self.read_register(reg).into_iter().next() else {
            self.err(format!("Register [{reg}] empty"));
            return;
        };
        let keys = crate::keymap::parse_keys(&text);
        if keys.is_empty() {
            return;
        }
        for _ in 0..n {
            self.replay(&keys);
            if self.stopped {
                break;
            }
        }
    }

    /// `.`: the command that began the last insert once more, without the
    /// count or the register it had (as hx 25.07.1), then what was done in
    /// it, step by step.
    fn repeat_last_insert(&mut self) {
        let Some((command, steps)) = self.hx.last_insert.clone() else {
            return;
        };
        let n = self.count();
        self.repeating = true;
        self.hx.replaying += 1;
        self.reset_pending();
        for _ in 0..n {
            if self.out_of_time() {
                break;
            }
            self.command = Some(command);
            (COMMANDS[command].run)(self);
            for step in &steps {
                if self.view.mode != Mode::Insert || self.out_of_time() {
                    break;
                }
                self.step(step);
            }
            if self.view.mode == Mode::Insert {
                self.leave_insert();
            }
        }
        self.hx.replaying -= 1;
        self.repeating = false;
    }

    fn save_selection(&mut self) {
        self.push_jump();
        self.msg("Selection saved to jumplist");
    }

    fn jump(&mut self, to: usize) {
        self.follow_places();
        let Some((file, sel, primary)) = self.view.jumps.get(to).cloned() else {
            return;
        };
        self.view.jump_at = to;
        if !file.is_empty() && Some(file.as_str()) != self.ctx.file {
            // The other file's text is not at hand: the last code point of
            // a char of several, which the jump there takes whole.
            let offset = sel.get(primary).map_or(0, |r| match r.forward() {
                true => r.head.saturating_sub(1).max(r.anchor),
                false => r.head,
            });
            self.out.push(Effect::OpenAt { path: file, offset });
            return;
        }
        self.set_sel(sel, primary);
    }
    fn jump_backward(&mut self) {
        let n = self.count();
        if self.view.jump_at == self.view.jumps.len() {
            // Where we are, so `C-i` comes back.
            let at = self.view.jump_at;
            self.push_jump();
            self.view.jump_at = at.min(self.view.jumps.len().saturating_sub(1));
        }
        if let Some(to) = self.view.jump_at.checked_sub(n) {
            self.jump(to);
        } else if self.view.jump_at > 0 {
            self.jump(0);
        }
    }
    fn jump_forward(&mut self) {
        let to = self.view.jump_at + self.count();
        if to < self.view.jumps.len() {
            self.jump(to);
        }
    }

    // ---- windows, pickers, the IDE's actions ------------------------------------------------

    fn jump_view_right(&mut self) {
        self.out.push(Effect::Focus(Focus::Right));
    }
    fn jump_view_left(&mut self) {
        self.out.push(Effect::Focus(Focus::Left));
    }
    fn jump_view_up(&mut self) {
        self.out.push(Effect::Focus(Focus::Up));
    }
    fn jump_view_down(&mut self) {
        self.out.push(Effect::Focus(Focus::Down));
    }
    fn rotate_view(&mut self) {
        self.out.push(Effect::Focus(Focus::Next));
    }
    fn hsplit(&mut self) {
        self.out.push(Effect::Split {
            vertical: false,
            path: None,
        });
    }
    fn vsplit(&mut self) {
        self.out.push(Effect::Split {
            vertical: true,
            path: None,
        });
    }
    fn swap_view_left(&mut self) {
        self.out.push(Effect::SwapSplit(Focus::Left));
    }
    fn swap_view_right(&mut self) {
        self.out.push(Effect::SwapSplit(Focus::Right));
    }
    fn swap_view_up(&mut self) {
        self.out.push(Effect::SwapSplit(Focus::Up));
    }
    fn swap_view_down(&mut self) {
        self.out.push(Effect::SwapSplit(Focus::Down));
    }
    /// The files the selections name, each in a split of its own.
    fn goto_file_split(&mut self, vertical: bool) {
        let before = self.out.len();
        self.goto_file();
        let opened: Vec<Effect> = self.out.drain(before..).collect();
        for effect in opened {
            self.out.push(match effect {
                Effect::OpenFile { .. } => Effect::SplitAlone {
                    vertical,
                    open: Box::new(effect),
                },
                effect => effect,
            });
        }
    }
    fn goto_file_hsplit(&mut self) {
        self.goto_file_split(false);
    }
    fn goto_file_vsplit(&mut self) {
        self.goto_file_split(true);
    }
    fn hsplit_new(&mut self) {
        self.split_new(false);
    }
    fn vsplit_new(&mut self) {
        self.split_new(true);
    }
    fn split_new(&mut self, vertical: bool) {
        self.out.push(Effect::SplitAlone {
            vertical,
            open: Box::new(Effect::NewTab(None)),
        });
    }
    fn wclose(&mut self) {
        self.out.push(Effect::Close { force: false });
    }
    fn wonly(&mut self) {
        self.out.push(Effect::CloseOthers);
    }

    fn file_picker(&mut self) {
        self.action("goto/file");
    }
    fn file_picker_in_current_directory(&mut self) {
        self.action("goto/file");
    }
    fn file_explorer(&mut self) {
        self.action("files/jump-to-tool");
    }
    fn file_explorer_in_current_buffer_directory(&mut self) {
        // The Files tool shows the active file's row among its folder's.
        self.action("files/jump-to-tool");
    }
    fn buffer_picker(&mut self) {
        self.action("goto/recent-file");
    }
    fn jumplist_picker(&mut self) {
        self.action("weep/recent-locations");
    }
    fn symbol_picker(&mut self) {
        self.action("goto/symbol-in-file");
    }
    fn workspace_symbol_picker(&mut self) {
        self.action("goto/symbol");
    }
    fn diagnostics_picker(&mut self) {
        self.action("weep/problems/jump-to-tool");
    }
    fn workspace_diagnostics_picker(&mut self) {
        self.action("weep/problems/jump-to-tool");
    }
    fn changed_file_picker(&mut self) {
        self.action("weep/goto/git");
    }
    fn code_action(&mut self) {
        self.action("quick-fixes");
    }
    fn select_references_to_symbol_under_cursor(&mut self) {
        self.action("find-usages");
    }
    fn global_search(&mut self) {
        self.action("search/jump-to-tool");
    }
    fn hover(&mut self) {
        self.action("show-documentation");
    }
    fn rename_symbol(&mut self) {
        self.action("rename");
    }
    fn command_palette(&mut self) {
        self.action("goto/action");
    }
    fn completion(&mut self) {
        self.out.push(Effect::Complete { forward: true });
    }
    fn dap_launch(&mut self) {
        self.action("debug/debug-in-context");
    }
    fn dap_restart(&mut self) {
        self.action("run/rerun");
    }
    fn dap_toggle_breakpoint(&mut self) {
        self.action("debug/toggle-breakpoint");
    }
    fn dap_continue(&mut self) {
        self.action("debug/resume");
    }
    fn dap_pause(&mut self) {
        self.action("debug/pause");
    }
    fn dap_step_in(&mut self) {
        self.action("debug/step-into");
    }
    fn dap_step_out(&mut self) {
        self.action("debug/step-out");
    }
    fn dap_next(&mut self) {
        self.action("debug/step-over");
    }
    fn dap_variables(&mut self) {
        self.action("debug/jump-to-tool");
    }
    fn dap_terminate(&mut self) {
        self.action("debug/stop");
    }
    // The threads and frames are the Debug tool's lists; the exception
    // breakpoints, a breakpoint's condition and its log message the
    // Breakpoints tool's.
    fn dap_switch_thread(&mut self) {
        self.action("debug/jump-to-tool");
    }
    fn dap_switch_stack_frame(&mut self) {
        self.action("debug/jump-to-tool");
    }
    fn dap_enable_exceptions(&mut self) {
        self.action("debug/breakpoints/jump-to-tool");
    }
    fn dap_disable_exceptions(&mut self) {
        self.action("debug/breakpoints/jump-to-tool");
    }
    fn dap_edit_condition(&mut self) {
        self.action("debug/breakpoints/jump-to-tool");
    }
    fn dap_edit_log(&mut self) {
        self.action("debug/breakpoints/jump-to-tool");
    }
}
