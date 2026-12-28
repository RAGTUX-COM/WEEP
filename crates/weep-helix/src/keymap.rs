//! The keymaps: a tree of keys per mode whose leaves are commands by
//! Helix's names (so a `config.toml`'s `[keys]` tables remap them), a
//! key's name in Helix's notation (`C-s`, `A-.`, `ret`, `space`), and the
//! default bindings as a table.

use crate::commands::COMMANDS;
use crate::engine::Mode;
use weep_vim::{Key, KeyCode};

/// What a key is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// A static command, by its place in [`COMMANDS`].
    Command(usize),
    /// Several, run in order (`["open_below", "normal_mode"]`).
    Seq(Vec<Binding>),
    /// A typable command (`":w"`).
    Typable(String),
    /// Keys played back (`"@miw"`).
    Macro(Vec<Key>),
    Menu(Menu),
}

/// A minor mode: the keys that may follow, in the order they were bound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Menu {
    pub name: String,
    /// Stays open after a command (`Z`), until Escape.
    pub sticky: bool,
    pub keys: Vec<(Key, Binding)>,
}

impl Menu {
    pub fn get(&self, key: &Key) -> Option<&Binding> {
        self.keys.iter().find(|(k, _)| k == key).map(|(_, b)| b)
    }

    /// Binds `path` to `binding`, making the menus on the way; a menu
    /// bound over a menu is merged into it.
    pub fn bind(&mut self, path: &[Key], binding: Binding) {
        let Some((first, rest)) = path.split_first() else {
            return;
        };
        let at = self.keys.iter().position(|(k, _)| k == first);
        if rest.is_empty() {
            match (at, binding) {
                (Some(i), Binding::Menu(new)) => {
                    if let Binding::Menu(old) = &mut self.keys[i].1 {
                        if !new.name.is_empty() {
                            old.name = new.name;
                        }
                        old.sticky |= new.sticky;
                        for (k, b) in new.keys {
                            old.bind(&[k], b);
                        }
                    } else {
                        self.keys[i].1 = Binding::Menu(new);
                    }
                }
                (Some(i), binding) => self.keys[i].1 = binding,
                (None, binding) => self.keys.push((*first, binding)),
            }
            return;
        }
        let i = match at {
            Some(i) if matches!(self.keys[i].1, Binding::Menu(_)) => i,
            Some(i) => {
                self.keys[i].1 = Binding::Menu(Menu::default());
                i
            }
            None => {
                self.keys.push((*first, Binding::Menu(Menu::default())));
                self.keys.len() - 1
            }
        };
        if let Binding::Menu(menu) = &mut self.keys[i].1 {
            if menu.name.is_empty() {
                menu.name = key_name(first);
            }
            menu.bind(rest, binding);
        }
    }

    fn walk(&self, prefix: &mut Vec<Key>, out: &mut Vec<(Vec<Key>, Binding)>) {
        for (key, binding) in &self.keys {
            prefix.push(*key);
            match binding {
                Binding::Menu(menu) => menu.walk(prefix, out),
                other => out.push((prefix.clone(), other.clone())),
            }
            prefix.pop();
        }
    }
}

impl Binding {
    /// What the key hints say of it.
    pub fn describe(&self) -> String {
        match self {
            Binding::Command(ix) => COMMANDS[*ix].doc.to_string(),
            Binding::Seq(list) => list.iter().map(|b| b.name()).collect::<Vec<_>>().join(", "),
            Binding::Typable(line) => format!(":{line}"),
            Binding::Macro(keys) => format!("@{}", keys_text(keys)),
            Binding::Menu(menu) => menu.name.clone(),
        }
    }

    /// Its name as a config writes it.
    pub fn name(&self) -> String {
        match self {
            Binding::Command(ix) => COMMANDS[*ix].name.to_string(),
            other => other.describe(),
        }
    }
}

/// The three modes' keymaps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keymaps {
    pub normal: Menu,
    pub select: Menu,
    pub insert: Menu,
}

impl Default for Keymaps {
    fn default() -> Self {
        defaults()
    }
}

impl Keymaps {
    pub fn menu(&self, mode: Mode) -> &Menu {
        match mode {
            Mode::Normal => &self.normal,
            Mode::Select => &self.select,
            Mode::Insert => &self.insert,
        }
    }

    pub fn menu_mut(&mut self, mode: Mode) -> &mut Menu {
        match mode {
            Mode::Normal => &mut self.normal,
            Mode::Select => &mut self.select,
            Mode::Insert => &mut self.insert,
        }
    }

    pub fn lookup(&self, mode: Mode, path: &[Key]) -> Option<&Binding> {
        let mut menu = self.menu(mode);
        let (last, before) = path.split_last()?;
        for key in before {
            match menu.get(key)? {
                Binding::Menu(m) => menu = m,
                _ => return None,
            }
        }
        menu.get(last)
    }

    pub fn menu_at(&self, mode: Mode, path: &[Key]) -> Option<&Menu> {
        match self.lookup(mode, path)? {
            Binding::Menu(m) => Some(m),
            _ => None,
        }
    }

    /// Every binding of a mode: its keys and what they run.
    pub fn bindings(&self, mode: Mode) -> Vec<(Vec<Key>, Binding)> {
        let mut out = Vec::new();
        self.menu(mode).walk(&mut Vec::new(), &mut out);
        out
    }

    /// The Ctrl chords (lower-case) a mode's keymap starts a binding with.
    pub fn ctrl_chords(&self, mode: Mode) -> Vec<char> {
        let mut out = Vec::new();
        for (key, _) in &self.menu(mode).keys {
            if let (true, false, KeyCode::Char(c)) = (key.ctrl, key.alt, key.code) {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        out
    }
}

// ---- key names --------------------------------------------------------------------

const NAMED: &[(&str, KeyCode)] = &[
    ("esc", KeyCode::Esc),
    ("ret", KeyCode::Enter),
    ("backspace", KeyCode::Backspace),
    ("tab", KeyCode::Tab),
    ("del", KeyCode::Delete),
    ("ins", KeyCode::Insert),
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("space", KeyCode::Char(' ')),
    ("minus", KeyCode::Char('-')),
    ("lt", KeyCode::Char('<')),
    ("gt", KeyCode::Char('>')),
];

/// A key in Helix's notation: `x`, `C-s`, `A-.`, `S-tab`, `ret`, `space`,
/// `minus`, `F5`.
pub fn key_name(key: &Key) -> String {
    let mut s = String::new();
    if key.ctrl {
        s.push_str("C-");
    }
    if key.alt {
        s.push_str("A-");
    }
    if key.shift && !matches!(key.code, KeyCode::Char(_)) {
        s.push_str("S-");
    }
    let modified = !s.is_empty();
    match key.code {
        KeyCode::Char(' ') => s.push_str("space"),
        KeyCode::Char('-') if modified => s.push_str("minus"),
        KeyCode::Char('<') => s.push_str("lt"),
        KeyCode::Char('>') => s.push_str("gt"),
        KeyCode::Char(c) => s.push(c),
        KeyCode::F(n) => s.push_str(&format!("F{n}")),
        code => s.push_str(
            NAMED
                .iter()
                .find(|(_, k)| *k == code)
                .map_or("", |(n, _)| *n),
        ),
    }
    s
}

/// A key from Helix's notation; None for a name it does not have (the
/// Super key's prefixes among them).
pub fn parse_key(text: &str) -> Option<Key> {
    let mut rest = text;
    let (mut ctrl, mut alt, mut shift) = (false, false, false);
    loop {
        if rest.len() > 2 && rest.starts_with("C-") {
            ctrl = true;
        } else if rest.len() > 2 && rest.starts_with("A-") {
            alt = true;
        } else if rest.len() > 2 && rest.starts_with("S-") {
            shift = true;
        } else {
            break;
        }
        rest = &rest[2..];
    }
    let mut chars = rest.chars();
    let code = match (chars.next(), chars.next()) {
        (Some(c), None) => {
            let c = if shift { c.to_ascii_uppercase() } else { c };
            KeyCode::Char(if ctrl { c.to_ascii_lowercase() } else { c })
        }
        _ => {
            if let Some((_, code)) = NAMED.iter().find(|(n, _)| *n == rest) {
                *code
            } else {
                let n: u8 = rest.strip_prefix('F')?.parse().ok()?;
                if !(1..=12).contains(&n) {
                    return None;
                }
                KeyCode::F(n)
            }
        }
    };
    Some(Key {
        code,
        ctrl,
        alt,
        shift: shift && !matches!(code, KeyCode::Char(_)),
    })
}

/// Keys as a macro writes them: chars as they are, the others in `<...>`.
pub fn keys_text(keys: &[Key]) -> String {
    let mut s = String::new();
    for key in keys {
        match key.code {
            KeyCode::Char(c) if !key.ctrl && !key.alt && c != '<' && c != '>' => s.push(c),
            _ => {
                s.push('<');
                s.push_str(&key_name(key));
                s.push('>');
            }
        }
    }
    s
}

/// A macro's keys from its text ([`keys_text`]'s inverse); a `<` that
/// starts no key's name is itself.
pub fn parse_keys(text: &str) -> Vec<Key> {
    let chars: Vec<char> = text.chars().collect();
    let mut keys = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<' {
            if let Some(len) = chars[i + 1..].iter().position(|&c| c == '>') {
                let inner: String = chars[i + 1..i + 1 + len].iter().collect();
                if inner.chars().count() > 1 || inner == "<" {
                    if let Some(key) = parse_key(&inner) {
                        keys.push(key);
                        i += len + 2;
                        continue;
                    }
                }
            }
        }
        keys.push(Key::char(chars[i]));
        i += 1;
    }
    keys
}

pub fn command_index(name: &str) -> Option<usize> {
    COMMANDS.iter().position(|c| c.name == name)
}

// ---- the defaults -------------------------------------------------------------------

/// Helix's default bindings: a mode (`n` normal, which select mode takes
/// too; `s` select's own; `i` insert), the keys, the command. A `=` row
/// names a menu (`!` after the name: sticky).
const DEFAULTS: &str = "
n h move_char_left
n j move_visual_line_down
n k move_visual_line_up
n l move_char_right
n left move_char_left
n down move_visual_line_down
n up move_visual_line_up
n right move_char_right
n t find_till_char
n f find_next_char
n T till_prev_char
n F find_prev_char
n r replace
n R replace_with_yanked
n A-. repeat_last_motion
n ~ switch_case
n ` switch_to_lowercase
n A-` switch_to_uppercase
n home goto_line_start
n end goto_line_end
n w move_next_word_start
n b move_prev_word_start
n e move_next_word_end
n W move_next_long_word_start
n B move_prev_long_word_start
n E move_next_long_word_end
n v select_mode
n G goto_line
n g = Goto
n g g goto_file_start
n g | goto_column
n g e goto_last_line
n g f goto_file
n g h goto_line_start
n g l goto_line_end
n g s goto_first_nonwhitespace
n g d goto_definition
n g D goto_declaration
n g y goto_type_definition
n g r goto_reference
n g i goto_implementation
n g t goto_window_top
n g c goto_window_center
n g b goto_window_bottom
n g a goto_last_accessed_file
n g n goto_next_buffer
n g p goto_previous_buffer
n g k move_line_up
n g j move_line_down
n g . goto_last_modification
n g w goto_word
n g m goto_last_modified_file
n : command_mode
n i insert_mode
n I insert_at_line_start
n a append_mode
n A insert_at_line_end
n o open_below
n O open_above
n d delete_selection
n A-d delete_selection_noyank
n c change_selection
n A-c change_selection_noyank
n C copy_selection_on_next_line
n A-C copy_selection_on_prev_line
n s select_regex
n A-s split_selection_on_newline
n A-minus merge_selections
n A-_ merge_consecutive_selections
n S split_selection
n ; collapse_selection
n A-; flip_selections
n A-o expand_selection
n A-up expand_selection
n A-i shrink_selection
n A-down shrink_selection
n A-p select_prev_sibling
n A-left select_prev_sibling
n A-n select_next_sibling
n A-right select_next_sibling
n A-a select_all_siblings
n A-I select_all_children
n A-e move_parent_node_end
n A-b move_parent_node_start
n % select_all
n x extend_line_below
n X extend_to_line_bounds
n A-x shrink_to_line_bounds
n m = Match
n m m match_brackets
n m s surround_add
n m r surround_replace
n m d surround_delete
n m a select_textobject_around
n m i select_textobject_inner
n [ = Left bracket
n [ d goto_prev_diag
n [ D goto_first_diag
n [ g goto_prev_change
n [ G goto_first_change
n [ T goto_prev_test
n [ e goto_prev_entry
n [ x goto_prev_xml_element
n [ f goto_prev_function
n [ t goto_prev_class
n [ a goto_prev_parameter
n [ c goto_prev_comment
n [ p goto_prev_paragraph
n [ space add_newline_above
n ] = Right bracket
n ] d goto_next_diag
n ] D goto_last_diag
n ] g goto_next_change
n ] G goto_last_change
n ] T goto_next_test
n ] e goto_next_entry
n ] x goto_next_xml_element
n ] f goto_next_function
n ] t goto_next_class
n ] a goto_next_parameter
n ] c goto_next_comment
n ] p goto_next_paragraph
n ] space add_newline_below
n / search
n ? rsearch
n n search_next
n N search_prev
n * search_selection_detect_word_boundaries
n A-* search_selection
n u undo
n U redo
n A-u earlier
n A-U later
n y yank
n p paste_after
n P paste_before
n Q record_macro
n q replay_macro
n > indent
n < unindent
n = format_selections
n J join_selections
n A-J join_selections_space
n K keep_selections
n A-K remove_selections
n , keep_primary_selection
n A-, remove_primary_selection
n & align_selections
n _ trim_selections
n ( rotate_selections_backward
n ) rotate_selections_forward
n A-( rotate_selection_contents_backward
n A-) rotate_selection_contents_forward
n A-: ensure_selections_forward
n esc normal_mode
n C-b page_up
n C-f page_down
n pageup page_up
n pagedown page_down
n C-u page_cursor_half_up
n C-d page_cursor_half_down
n C-w = Window
n C-w w rotate_view
n C-w C-w rotate_view
n C-w s hsplit
n C-w C-s hsplit
n C-w v vsplit
n C-w C-v vsplit
n C-w q wclose
n C-w C-q wclose
n C-w o wonly
n C-w C-o wonly
n C-w h jump_view_left
n C-w C-h jump_view_left
n C-w left jump_view_left
n C-w j jump_view_down
n C-w C-j jump_view_down
n C-w down jump_view_down
n C-w k jump_view_up
n C-w C-k jump_view_up
n C-w up jump_view_up
n C-w l jump_view_right
n C-w C-l jump_view_right
n C-w right jump_view_right
n C-w f goto_file_hsplit
n C-w F goto_file_vsplit
n C-w H swap_view_left
n C-w J swap_view_down
n C-w K swap_view_up
n C-w L swap_view_right
n C-w n = New split scratch buffer
n C-w n s hsplit_new
n C-w n C-s hsplit_new
n C-w n v vsplit_new
n C-w n C-v vsplit_new
n C-c toggle_comments
n tab jump_forward
n C-i jump_forward
n C-o jump_backward
n C-s save_selection
n space = Space
n space f file_picker
n space F file_picker_in_current_directory
n space e file_explorer
n space E file_explorer_in_current_buffer_directory
n space b buffer_picker
n space j jumplist_picker
n space s symbol_picker
n space S workspace_symbol_picker
n space d diagnostics_picker
n space D workspace_diagnostics_picker
n space g changed_file_picker
n space a code_action
n space G = Debug!
n space G l dap_launch
n space G r dap_restart
n space G b dap_toggle_breakpoint
n space G c dap_continue
n space G h dap_pause
n space G i dap_step_in
n space G o dap_step_out
n space G n dap_next
n space G v dap_variables
n space G t dap_terminate
n space G C-c dap_edit_condition
n space G C-l dap_edit_log
n space G s = Switch
n space G s t dap_switch_thread
n space G s f dap_switch_stack_frame
n space G e dap_enable_exceptions
n space G E dap_disable_exceptions
n space w = Window
n space w w rotate_view
n space w s hsplit
n space w v vsplit
n space w q wclose
n space w o wonly
n space w h jump_view_left
n space w j jump_view_down
n space w k jump_view_up
n space w l jump_view_right
n space w f goto_file_hsplit
n space w F goto_file_vsplit
n space w H swap_view_left
n space w J swap_view_down
n space w K swap_view_up
n space w L swap_view_right
n space w n = New split scratch buffer
n space w n s hsplit_new
n space w n C-s hsplit_new
n space w n v vsplit_new
n space w n C-v vsplit_new
n space y yank_to_clipboard
n space Y yank_main_selection_to_clipboard
n space p paste_clipboard_after
n space P paste_clipboard_before
n space R replace_selections_with_clipboard
n space / global_search
n space k hover
n space r rename_symbol
n space h select_references_to_symbol_under_cursor
n space c toggle_comments
n space C toggle_block_comments
n space A-c toggle_line_comments
n space ? command_palette
n z = View
n z z align_view_center
n z c align_view_center
n z t align_view_top
n z b align_view_bottom
n z m align_view_middle
n z k scroll_up
n z up scroll_up
n z j scroll_down
n z down scroll_down
n z C-b page_up
n z pageup page_up
n z C-f page_down
n z pagedown page_down
n z C-u page_cursor_half_up
n z C-d page_cursor_half_down
n z / search
n z ? rsearch
n z n search_next
n z N search_prev
n Z = View!
n Z z align_view_center
n Z c align_view_center
n Z t align_view_top
n Z b align_view_bottom
n Z m align_view_middle
n Z k scroll_up
n Z up scroll_up
n Z j scroll_down
n Z down scroll_down
n Z C-b page_up
n Z pageup page_up
n Z C-f page_down
n Z pagedown page_down
n Z C-u page_cursor_half_up
n Z C-d page_cursor_half_down
n Z / search
n Z ? rsearch
n Z n search_next
n Z N search_prev
n \" select_register
n | shell_pipe
n A-| shell_pipe_to
n ! shell_insert_output
n A-! shell_append_output
n $ shell_keep_pipe
n C-a increment
n C-x decrement
n . repeat_last_insert
s h extend_char_left
s j extend_visual_line_down
s k extend_visual_line_up
s l extend_char_right
s left extend_char_left
s down extend_visual_line_down
s up extend_visual_line_up
s right extend_char_right
s w extend_next_word_start
s b extend_prev_word_start
s e extend_next_word_end
s W extend_next_long_word_start
s B extend_prev_long_word_start
s E extend_next_long_word_end
s A-e extend_parent_node_end
s A-b extend_parent_node_start
s n extend_search_next
s N extend_search_prev
s t extend_till_char
s f extend_next_char
s T extend_till_prev_char
s F extend_prev_char
s home extend_to_line_start
s end extend_to_line_end
s esc exit_select_mode
s v normal_mode
s g g extend_to_file_start
s g | extend_to_column
s g e extend_to_last_line
s g k extend_line_up
s g j extend_line_down
s g h extend_to_line_start
s g l extend_to_line_end
s g s extend_to_first_nonwhitespace
s g w extend_to_word
i esc normal_mode
i C-s commit_undo_checkpoint
i C-x completion
i C-r insert_register
i C-w delete_word_backward
i A-backspace delete_word_backward
i A-d delete_word_forward
i A-del delete_word_forward
i C-u kill_to_line_start
i C-k kill_to_line_end
i C-h delete_char_backward
i backspace delete_char_backward
i S-backspace delete_char_backward
i C-d delete_char_forward
i del delete_char_forward
i C-j insert_newline
i ret insert_newline
i tab smart_tab
i S-tab insert_tab
i up move_visual_line_up
i down move_visual_line_down
i left move_char_left
i right move_char_right
i pageup page_up
i pagedown page_down
i home goto_line_start
i end goto_line_end_newline
";

fn defaults() -> Keymaps {
    let mut normal = Menu {
        name: "Normal".to_string(),
        ..Default::default()
    };
    let mut select_rows = Vec::new();
    let mut insert = Menu {
        name: "Insert".to_string(),
        ..Default::default()
    };
    for line in DEFAULTS.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        if words.len() < 3 {
            continue;
        }
        let mode = words[0];
        let (path, binding) = if let Some(eq) = words[1..].iter().rposition(|w| *w == "=") {
            // A menu's name; `=` as the first key is the key itself.
            if eq == 0 {
                (vec!["="], command(words[2]))
            } else {
                let name = words[eq + 2..].join(" ");
                let sticky = name.ends_with('!');
                let menu = Menu {
                    name: name.trim_end_matches('!').to_string(),
                    sticky,
                    keys: Vec::new(),
                };
                (words[1..eq + 1].to_vec(), Binding::Menu(menu))
            }
        } else {
            (
                words[1..words.len() - 1].to_vec(),
                command(words[words.len() - 1]),
            )
        };
        let keys: Vec<Key> = path
            .iter()
            .map(|k| parse_key(k).unwrap_or_else(|| panic!("the default keymap's key {k}")))
            .collect();
        match mode {
            "n" => normal.bind(&keys, binding),
            "s" => select_rows.push((keys, binding)),
            _ => insert.bind(&keys, binding),
        }
    }
    let mut select = normal.clone();
    select.name = "Select".to_string();
    for (keys, binding) in select_rows {
        select.bind(&keys, binding);
    }
    Keymaps {
        normal,
        select,
        insert,
    }
}

fn command(name: &str) -> Binding {
    Binding::Command(
        command_index(name).unwrap_or_else(|| panic!("the default keymap's command {name}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_name_commands_that_exist() {
        let maps = Keymaps::default();
        assert!(maps.bindings(Mode::Normal).len() > 200);
        let g = maps.menu_at(Mode::Normal, &[Key::char('g')]).unwrap();
        assert_eq!(g.name, "Goto");
        assert!(maps
            .menu_at(Mode::Normal, &[Key::char('Z')])
            .is_some_and(|m| m.sticky));
        // Select mode is normal mode with its motions extending.
        let name = |mode, keys: &[Key]| maps.lookup(mode, keys).map(Binding::name);
        assert_eq!(
            name(Mode::Normal, &[Key::char('w')]).as_deref(),
            Some("move_next_word_start")
        );
        assert_eq!(
            name(Mode::Select, &[Key::char('w')]).as_deref(),
            Some("extend_next_word_start")
        );
        assert_eq!(
            name(Mode::Select, &[Key::char('g'), Key::char('e')]).as_deref(),
            Some("extend_to_last_line")
        );
        assert_eq!(
            name(Mode::Normal, &[Key::char('=')]).as_deref(),
            Some("format_selections")
        );
    }

    #[test]
    fn keys_are_named_as_helix_names_them() {
        for name in [
            "x", "C-s", "A-.", "A-minus", "ret", "space", "S-tab", "F5", "A-|", "C-A-x", "lt",
        ] {
            let key = parse_key(name).unwrap_or_else(|| panic!("{name}"));
            let back = key_name(&key);
            assert_eq!(parse_key(&back), Some(key), "{name} -> {back}");
        }
        assert_eq!(parse_key("S-x"), Some(Key::char('X')));
        assert_eq!(parse_key("Cmd-s"), None);
        let keys = parse_keys("miw<A-o><ret><lt>x");
        assert_eq!(keys.len(), 7);
        assert!(keys[3].alt);
        assert_eq!(keys_text(&keys), "miw<A-o><ret><lt>x");
    }
}
