//! The table's rows for vim mode (`vimEmulationEnabled`), as plain data:
//! what vim takes before the keymap while it is on, and which keymap
//! bindings that leaves unheard in the editor.
//!
//! With vim on and an editor focused, the interceptor (`workspace/vim.rs`)
//! hands a Ctrl chord of `vim::ctrl_chords` to the engine before gpui's
//! keymap is asked, and stops it only when the engine takes it; the engine
//! takes a chord only in the modes it has a meaning in
//! (`weep_vim::Vim::ctrl_chord_modes`) or a mapping of it is for. Plain
//! chars and the named keys go to vim first and the keymap gets what vim
//! leaves (`vim::route`). So the table gets, while vim is on:
//!
//! - a row per vimrc mapping (Source "Vim RC"): its left side a box per
//!   key, written as the table writes keys ("Ctrl+L", "Space", "f"); the
//!   title of the action an `<Action>(id)` right side runs, with the id
//!   muted after it, else "Vim | " and the right side, with the left side
//!   in Vim's notation as the id; its modes in When;
//! - a row per Ctrl chord vim takes in some mode (Source "Vim"), titled
//!   from [`ctrl_title`], heard in `Editor`, its When naming the modes when
//!   not all three (a chord a mapping of it alone has is that mapping's row
//!   instead);
//! - a few rows for `weep.vim.lists` (j, k, gg, G, Ctrl+D, Ctrl+U, `/` and
//!   a panel's Ctrl+W in `List, FileTree`) and `weep.vim.fields` (Escape in
//!   `Input`);
//!
//! and a keymap binding heard while an editor has the focus (its condition
//! or contexts evaluated against the editor's key context stack,
//! [`heard_in_editor`]) is marked ([`vim_hears`]): "Vim takes it" when vim
//! takes its first stroke in normal, visual and insert mode, "Vim in
//! normal, visual mode" when only in some, "Vim first" when it is a key
//! vim's normal mode uses (a char, Shift with one, or a named key other
//! than F1 to F12).

use super::rows::{Entry, Origin, VimRow};
use gpui::{KeyBindingContextPredicate, KeyContext};
use weep_keymap::Platform;
use weep_vim::{ChordModes, Key, KeyCode, MappingInfo, Vim};

/// What of vim mode the table shows: the rows are built again only when
/// this changes (the engine's global changes with every key).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VimState {
    /// `vimEmulationEnabled`; everything else is empty while it is off.
    pub on: bool,
    /// The Ctrl chords vim is handed in the editor (`vim::ctrl_chords`).
    pub chords: Vec<char>,
    /// `weep.vim.lists` and `weep.vim.fields`.
    pub lists: bool,
    pub fields: bool,
    /// The vimrc's (and `:map`'s) mappings.
    pub mappings: Vec<MappingInfo>,
}

impl VimState {
    /// The modes vim takes each chord of [`VimState::chords`] in: the
    /// engine's own ([`Vim::ctrl_chord_modes`]) and those of the mappings
    /// its left side starts with (`select` and `operator` as nothing of
    /// the three). A chord taken in no mode goes on to the keymap.
    pub fn taken(&self) -> Vec<(char, ChordModes)> {
        self.taken_with(Vim::ctrl_chord_modes)
    }

    fn taken_with(&self, engine: impl Fn(char) -> ChordModes) -> Vec<(char, ChordModes)> {
        self.chords
            .iter()
            .map(|&c| {
                let mapped = self
                    .mappings
                    .iter()
                    .filter(|m| m.lhs.first() == Some(&Key::ctrl(c)))
                    .fold(ChordModes::default(), |acc, m| {
                        acc.or(ChordModes {
                            normal: m.modes.contains(&"normal"),
                            visual: m.modes.contains(&"visual"),
                            insert: m.modes.contains(&"insert"),
                        })
                    });
                (c, engine(c).or(mapped))
            })
            .collect()
    }
}

/// What vim does to a keymap binding heard in the editor while it is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VimHears {
    /// A Ctrl chord vim takes in normal, visual and insert mode: the
    /// binding is never heard in the editor.
    Takes,
    /// A Ctrl chord vim takes in these modes only: the binding is heard in
    /// the others.
    In(ChordModes),
    /// A key vim's normal mode uses: the binding gets it only when vim
    /// leaves it (insert mode's typing aside).
    First,
    /// Helix mode's engine takes it in these modes (`visual` its select
    /// mode; `helix_rows.rs`).
    Helix(ChordModes),
}

impl VimHears {
    /// The binding is never heard in the editor.
    pub fn always(self) -> bool {
        match self {
            VimHears::Takes => true,
            VimHears::Helix(modes) => modes.all(),
            _ => false,
        }
    }

    /// The note in front of the When cell.
    pub fn note(self) -> String {
        match self {
            VimHears::Takes => "Vim takes it".into(),
            VimHears::In(modes) => format!("Vim in {} mode", modes.names().join(", ")),
            VimHears::First => "Vim first".into(),
            VimHears::Helix(modes) if modes.all() => "Helix takes it".into(),
            VimHears::Helix(modes) => format!(
                "Helix in {} mode",
                super::helix_rows::mode_names(modes).join(", ")
            ),
        }
    }

    /// A chord taken in `modes`: all three, some, or none (no mark).
    fn of(modes: ChordModes) -> Option<VimHears> {
        if modes.all() {
            Some(VimHears::Takes)
        } else if modes.any() {
            Some(VimHears::In(modes))
        } else {
            None
        }
    }
}

/// What vim does with Ctrl and `c` in normal mode, as a row's title after
/// "Vim | "; None for a chord with no meaning of its own here.
pub fn ctrl_title(c: char) -> Option<&'static str> {
    Some(match c {
        'd' => "Half Page Down",
        'u' => "Half Page Up",
        'f' => "Page Down",
        'b' => "Page Up",
        'e' => "Scroll Line Down",
        'y' => "Scroll Line Up",
        'o' => "Older Jump",
        'i' => "Newer Jump",
        'r' => "Redo",
        'a' => "Increment Number",
        'x' => "Decrement Number",
        'w' => "Window Command",
        'v' | 'q' => "Visual Block",
        '[' | 'c' => "Escape",
        _ => return None,
    })
}

/// A key in Vim's notation, a space as `<Space>`: a row's id and what the
/// search's quoted keys are compared with.
pub fn key_text(k: &Key) -> String {
    if *k == Key::char(' ') {
        "<Space>".into()
    } else {
        k.to_string()
    }
}

/// A key as a box of the Keybinding cell shows it, as the table writes
/// the keymap's chords (`keymap::presentable_on`): "Ctrl+L", "Space",
/// "Escape", "Enter", "Shift+Up"; a plain char as itself ("j", "G", "<").
pub fn key_shown(k: &Key, platform: Platform) -> String {
    if let KeyCode::Char(c) = k.code {
        if !k.ctrl && !k.alt && c != ' ' {
            return c.to_string();
        }
    }
    let name = match k.code {
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => c.to_ascii_lowercase().to_string(),
        KeyCode::Esc => "escape".into(),
        KeyCode::Enter => "return".into(),
        KeyCode::Backspace => "backspace".into(),
        KeyCode::Tab => "tab".into(),
        KeyCode::Delete => "delete".into(),
        KeyCode::Insert => "insert".into(),
        KeyCode::Up => "up".into(),
        KeyCode::Down => "down".into(),
        KeyCode::Left => "left".into(),
        KeyCode::Right => "right".into(),
        KeyCode::Home => "home".into(),
        KeyCode::End => "end".into(),
        KeyCode::PageUp => "pageup".into(),
        KeyCode::PageDown => "pagedown".into(),
        KeyCode::F(n) => format!("f{n}"),
    };
    // A chord's own "-" key would split as a separator.
    if name == "-" {
        let mut out = String::new();
        if k.ctrl {
            out.push_str("Ctrl+");
        }
        if k.alt {
            out.push_str("Alt+");
        }
        return out + "-";
    }
    let mut chord = String::new();
    if k.ctrl {
        chord.push_str("ctrl-");
    }
    if k.alt {
        chord.push_str("alt-");
    }
    if k.shift && !matches!(k.code, KeyCode::Char(_)) {
        chord.push_str("shift-");
    }
    chord.push_str(&name);
    crate::keymap::presentable_on(&chord, platform)
}

/// Vim's notation for comparing: the names in `<...>` in any case
/// (`<space>ff` is `<Space>ff`), the plain chars as they are (`G` is not
/// `g`).
pub fn notation_key(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ => {}
        }
        if inside {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// A Vim-origin row heard in `contexts`.
#[allow(clippy::too_many_arguments)]
fn vim_row(
    title: String,
    notation: &str,
    chord: Option<String>,
    keys: Vec<String>,
    contexts: Vec<&'static str>,
    modes: Vec<&'static str>,
) -> Entry {
    Entry {
        id: "",
        spelt: notation.to_string(),
        title,
        chord,
        when: None,
        contexts,
        origin: Some(Origin::Vim),
        removed: false,
        precedence: None,
        vim: Some(VimRow {
            keys,
            notation: notation.to_string(),
            modes,
            action: None,
        }),
        hears: None,
    }
}

/// The vim rows for `state` (none while vim is off) with the chords vim
/// takes in `taken` ([`VimState::taken`]): the vimrc's mappings, then the
/// Ctrl chords, then the lists' and the fields' keys. `title` gives an
/// action id's title (`rows::title`).
pub fn vim_entries(
    state: &VimState,
    taken: &[(char, ChordModes)],
    title: impl Fn(&str) -> String,
    platform: Platform,
) -> Vec<Entry> {
    if !state.on {
        return Vec::new();
    }
    let mut out: Vec<Entry> = state
        .mappings
        .iter()
        .map(|m| {
            let command = match m.actions.as_slice() {
                [] if m.rhs_text == "<Nop>" => "Vim | Disabled".to_string(),
                [] => format!("Vim | {}", m.rhs_text),
                ids => ids
                    .iter()
                    .map(|id| title(id))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            let notation: String = m.lhs.iter().map(key_text).collect();
            Entry {
                id: "",
                // The action's id, else the left side: something to find
                // the row by.
                spelt: m.actions.first().cloned().unwrap_or(notation.clone()),
                title: command,
                chord: None,
                when: None,
                contexts: Vec::new(),
                origin: Some(Origin::VimRc),
                removed: false,
                precedence: None,
                vim: Some(VimRow {
                    keys: m.lhs.iter().map(|k| key_shown(k, platform)).collect(),
                    notation,
                    modes: m.modes.clone(),
                    action: m.actions.first().cloned(),
                }),
                hears: None,
            }
        })
        .collect();
    // A chord a mapping of its own key alone has (in any mode): the
    // mapping's row says what it does.
    let mapped = |c: char| state.mappings.iter().any(|m| m.lhs == [Key::ctrl(c)]);
    for &(c, modes) in taken {
        if !modes.any() || mapped(c) {
            continue;
        }
        let what = match ctrl_title(c) {
            Some(t) => t.to_string(),
            None => format!("Ctrl+{}", c.to_ascii_uppercase()),
        };
        // The modes said only when not all three.
        let names = if modes.all() {
            Vec::new()
        } else {
            modes.names()
        };
        out.push(vim_row(
            format!("Vim | {what}"),
            &key_text(&Key::ctrl(c)),
            Some(format!("ctrl-{c}")),
            Vec::new(),
            vec!["Editor"],
            names,
        ));
    }
    if state.lists {
        let lists = || vec!["List", "FileTree"];
        let keys = |k: &str| k.chars().map(|c| c.to_string()).collect::<Vec<_>>();
        for (k, what) in [
            ("j", "Next Row"),
            ("k", "Previous Row"),
            ("gg", "First Row"),
            ("G", "Last Row"),
        ] {
            out.push(vim_row(
                format!("Vim | {what}"),
                k,
                None,
                keys(k),
                lists(),
                Vec::new(),
            ));
        }
        for (c, what) in [
            ('d', "Half Page Down"),
            ('u', "Half Page Up"),
            // `workspace/vim.rs`' `vim_panel_key`: then h, j, k, l or w.
            ('w', "Window Command"),
        ] {
            out.push(vim_row(
                format!("Vim | {what}"),
                &key_text(&Key::ctrl(c)),
                Some(format!("ctrl-{c}")),
                Vec::new(),
                lists(),
                Vec::new(),
            ));
        }
        out.push(vim_row(
            "Vim | Search".into(),
            "/",
            None,
            keys("/"),
            lists(),
            Vec::new(),
        ));
    }
    if state.fields {
        out.push(vim_row(
            "Vim | Normal Mode in a Field".into(),
            "<Esc>",
            Some("escape".into()),
            Vec::new(),
            vec!["Input"],
            Vec::new(),
        ));
    }
    out
}

/// The key contexts on the path from the window's root to a focused
/// editor, outermost first: the workspace's root element and the editor
/// (`workspace.rs`, `editor.rs`; no element between them sets one).
pub fn editor_stack() -> Vec<KeyContext> {
    ["Workspace", "Editor"]
        .into_iter()
        .filter_map(|c| KeyContext::parse(c).ok())
        .collect()
}

/// Whether gpui hears a binding under `predicate` with the focus at the
/// end of `stack`: as its keymap matches, the predicate holding at some
/// depth of the stack (an ancestor's binding too).
fn heard_at(predicate: &str, stack: &[KeyContext]) -> bool {
    KeyBindingContextPredicate::parse(predicate)
        .is_ok_and(|p| (1..=stack.len()).any(|d| p.eval_inner(&stack[..d], stack)))
}

/// Whether a binding with this `weep.when` or these table `contexts` is
/// heard while an editor has the focus ([`editor_stack`]): the workspace's
/// bindings too, not one under a popup (`Editor > Popup`) or another tool.
pub fn heard_in_editor(when: Option<&str>, contexts: &[&str], stack: &[KeyContext]) -> bool {
    match when {
        Some(w) => heard_at(w, stack),
        None => contexts.iter().any(|c| heard_at(c, stack)),
    }
}

/// gpui's name for `platform`, for a chord's parse.
pub(super) fn os_of(platform: Platform) -> gpui::OperatingSystem {
    match platform {
        Platform::Mac => gpui::OperatingSystem::Mac,
        Platform::Windows => gpui::OperatingSystem::Windows,
        Platform::Linux => gpui::OperatingSystem::Linux,
    }
}

/// What vim does in the editor with a binding on `chord` (Fleet's
/// spelling; a sequence by its first stroke), vim taking the Ctrl chords
/// of `taken` in their modes: takes it ([`VimHears::Takes`], or
/// [`VimHears::In`] some modes), hears it first (a key its normal mode
/// uses: a char with or without Shift, Space, Escape, Enter, Backspace,
/// Tab, Delete, Insert, the arrows, Home, End, Page Up and Down, with or
/// without Shift), or leaves it (Alt, Ctrl+Shift, the platform's key,
/// another Ctrl chord, F1 to F12, keys vim has no name for).
pub fn vim_hears(
    chord: &str,
    taken: &[(char, ChordModes)],
    platform: Platform,
) -> Option<VimHears> {
    let gpui = weep_keymap::chord_to_gpui_on(chord, platform)?;
    let first = gpui.split(' ').next()?;
    let stroke = gpui::Keystroke::parse_with_os(first, os_of(platform)).ok()?;
    let key = crate::vim::key_of(&stroke)?;
    match key.code {
        KeyCode::Char(c) if key.ctrl => {
            let (_, modes) = taken.iter().find(|(t, _)| *t == c)?;
            VimHears::of(*modes)
        }
        _ if key.ctrl => None,
        KeyCode::F(_) => None,
        _ => Some(VimHears::First),
    }
}

/// Marks the keymap's bindings in `entries` that vim hears before the
/// keymap while an editor has the focus ([`vim_hears`]); removals and
/// unbound rows stay.
pub fn mark_overrides(entries: &mut [Entry], taken: &[(char, ChordModes)], platform: Platform) {
    let stack = editor_stack();
    for e in entries.iter_mut() {
        if e.removed || e.is_vim() {
            continue;
        }
        let Some(chord) = &e.chord else { continue };
        if heard_in_editor(e.when.as_deref(), &e.contexts, &stack) {
            e.hears = vim_hears(chord, taken, platform);
        }
    }
}

/// The Ctrl chords vim takes in some mode (`taken`) as rows for the
/// shortcut dialog's conflicts, each titled from its row among `entries`
/// (vim's chord row, or a mapping of that chord alone) and said to be
/// vim's in the editor, in which modes when not all three.
pub fn conflict_rows(entries: &[Entry], taken: &[(char, ChordModes)]) -> Vec<super::Row> {
    taken
        .iter()
        .filter(|(_, modes)| modes.any())
        .map(|&(c, modes)| {
            let chord = format!("ctrl-{c}");
            let notation = key_text(&Key::ctrl(c));
            let what = entries
                .iter()
                .find(|e| {
                    (e.origin == Some(Origin::Vim)
                        && e.contexts == ["Editor"]
                        && e.chord.as_deref() == Some(chord.as_str()))
                        || (e.origin == Some(Origin::VimRc)
                            && e.vim.as_ref().is_some_and(|v| v.notation == notation))
                })
                .map(|e| e.title.clone())
                .unwrap_or_else(|| format!("Vim | Ctrl+{}", c.to_ascii_uppercase()));
            let whose = if modes.all() {
                "taken by vim in the editor".to_string()
            } else {
                format!(
                    "taken by vim in the editor in {} mode",
                    modes.names().join(", ")
                )
            };
            super::Row {
                id: "",
                title: format!("{what} ({whose})"),
                chords: vec![chord],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_vim::{parse_keys, FLEET_CTRL_CHORDS};

    fn state(rc: &str) -> VimState {
        let mut vim = Vim::new();
        assert!(vim.source(rc).is_empty());
        VimState {
            on: true,
            chords: FLEET_CTRL_CHORDS.to_vec(),
            lists: false,
            fields: false,
            mappings: vim.mappings(),
        }
    }

    fn title(id: &str) -> String {
        format!("T({id})")
    }

    const L: Platform = Platform::Linux;

    fn entries(s: &VimState) -> Vec<Entry> {
        vim_entries(s, &s.taken(), title, L)
    }

    #[test]
    fn nothing_while_vim_is_off() {
        let mut s = state("nmap j gj\n");
        s.on = false;
        assert!(entries(&s).is_empty());
    }

    #[test]
    fn mappings_then_chords_then_lists_and_fields() {
        let mut s = state(
            "let mapleader = \" \"\n\
             nnoremap <leader>ff <Action>(goto/file)\n\
             xnoremap <leader>ff <Action>(goto/file)\n\
             nmap j gj\n\
             inoremap <C-l> <Nop>\n\
             nnoremap <C-d> <C-d>zz\n",
        );
        // Ctrl+S has no meaning to vim: no row.
        s.chords.push('s');
        s.chords.push('l');
        s.lists = true;
        s.fields = true;
        let e = entries(&s);
        let rc: Vec<&Entry> = e
            .iter()
            .filter(|e| e.origin == Some(Origin::VimRc))
            .collect();
        assert_eq!(rc.len(), 4);
        assert_eq!(rc[0].title, "T(goto/file)");
        assert_eq!(rc[0].spelt, "goto/file");
        assert_eq!(rc[0].when_text(), "vim normal, visual");
        assert_eq!(
            rc[0].vim.as_ref().unwrap().keys,
            ["Space", "f", "f"].map(String::from)
        );
        assert_eq!(rc[0].keys_text().as_deref(), Some("<Space>ff"));
        assert_eq!(rc[0].action_id().as_deref(), Some("goto/file"));
        // No action: the left side as its id.
        assert_eq!(rc[1].title, "Vim | gj");
        assert_eq!(rc[1].spelt, "j");
        assert_eq!(rc[1].action_id(), None);
        assert_eq!(rc[2].title, "Vim | <C-d>zz");
        assert_eq!(rc[3].title, "Vim | Disabled");
        assert_eq!(rc[3].spelt, "<C-l>");
        assert_eq!(rc[3].when_text(), "vim insert");
        assert_eq!(rc[3].vim.as_ref().unwrap().keys, ["Ctrl+L"]);
        // Ctrl+D and Ctrl+L are the mappings' rows; Ctrl+S none at all.
        let chords: Vec<(&str, &str, &str, String)> = e
            .iter()
            .filter(|e| e.origin == Some(Origin::Vim) && e.contexts == ["Editor"])
            .map(|e| {
                (
                    e.chord.as_deref().unwrap(),
                    e.title.as_str(),
                    e.spelt.as_str(),
                    e.when_text(),
                )
            })
            .collect();
        assert_eq!(chords.len(), FLEET_CTRL_CHORDS.len() - 1);
        assert_eq!(
            chords[0],
            ("ctrl-u", "Vim | Half Page Up", "<C-u>", "Editor".into())
        );
        assert!(!chords
            .iter()
            .any(|c| ["ctrl-d", "ctrl-s", "ctrl-l"].contains(&c.0)));
        // Modes said when not all three.
        let of = |chord: &str| chords.iter().find(|c| c.0 == chord).unwrap().3.clone();
        assert_eq!(of("ctrl-x"), "Editor, vim normal, visual");
        assert_eq!(of("ctrl-["), "Editor, vim visual, insert");
        assert_eq!(of("ctrl-w"), "Editor");
        // Lists and fields after them.
        let rest: Vec<&str> = e
            .iter()
            .filter(|e| e.contexts != ["Editor"] && e.origin == Some(Origin::Vim))
            .map(|e| e.spelt.as_str())
            .collect();
        assert_eq!(
            rest,
            ["j", "k", "gg", "G", "<C-d>", "<C-u>", "<C-w>", "/", "<Esc>"]
        );
        let gg = e.iter().find(|e| e.spelt == "gg").unwrap();
        assert_eq!(gg.when_text(), "List, FileTree");
        assert_eq!(gg.vim.as_ref().unwrap().keys, ["g", "g"]);
        assert_eq!(e.last().unwrap().when_text(), "Input");
        assert!(e
            .iter()
            .filter(|e| e.origin == Some(Origin::Vim))
            .all(|e| e.action_id().is_none()));
    }

    #[test]
    fn a_chord_is_taken_in_the_engines_modes_and_its_mappings() {
        let mut s = state("inoremap <C-l> <Nop>\nnnoremap <C-b>x dd\n");
        s.chords = vec!['x', 'l', 'b', 's', 'd'];
        let taken = s.taken();
        let of = |c: char| taken.iter().find(|t| t.0 == c).unwrap().1.names();
        assert_eq!(of('x'), ["normal", "visual"]);
        assert_eq!(of('l'), ["insert"]);
        assert_eq!(of('b'), ["normal", "visual"]);
        assert!(of('s').is_empty());
        assert_eq!(of('d'), ["normal", "visual", "insert"]);
    }

    #[test]
    fn the_dialog_hears_of_vims_chords() {
        let mut s = state("nnoremap <C-d> <C-d>zz\n");
        s.chords = vec!['d', 'u', 'x', 's'];
        let e = entries(&s);
        let rows = conflict_rows(&e, &s.taken());
        let got: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.chords[0].as_str(), r.title.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("ctrl-d", "Vim | <C-d>zz (taken by vim in the editor)"),
                ("ctrl-u", "Vim | Half Page Up (taken by vim in the editor)"),
                (
                    "ctrl-x",
                    "Vim | Decrement Number (taken by vim in the editor in normal, visual mode)"
                ),
            ]
        );
        let found = crate::shortcut_dialog::conflicts(&rows, "ctrl-u", "copy", L);
        assert_eq!(found, ["Vim | Half Page Up (taken by vim in the editor)"]);
    }

    #[test]
    fn the_keys_are_shown_as_the_table_writes_keys() {
        let keys = parse_keys("<Space>a<C-w><Esc><lt>G<CR><S-Up><F5>");
        let shown: Vec<String> = keys.iter().map(|k| key_shown(k, L)).collect();
        assert_eq!(
            shown,
            ["Space", "a", "Ctrl+W", "Escape", "<", "G", "Enter", "Shift+Up", "F5"]
        );
        let notation: String = keys.iter().map(key_text).collect();
        assert_eq!(notation, "<Space>a<C-w><Esc><lt>G<CR><S-Up><F5>");
        assert_eq!(notation_key("<space>FF<c-W>"), "<space>FF<c-w>");
        assert_eq!(notation_key("<Space>ff"), notation_key("<SPACE>ff"));
        assert_ne!(notation_key("G"), notation_key("g"));
    }

    #[test]
    fn heard_in_the_editor_as_gpui_matches_its_stack() {
        let s = editor_stack();
        let h = |when: Option<&str>, ctx: &[&str]| heard_in_editor(when, ctx, &s);
        assert!(h(None, &["Workspace", "Editor"]));
        // The workspace's bindings are heard with an editor focused.
        assert!(h(None, &["Workspace"]));
        assert!(!h(None, &["List", "FileTree"]));
        assert!(!h(None, &["Terminal"]));
        assert!(!h(None, &[]));
        assert!(h(Some("Editor && !Popup"), &["Workspace"]));
        assert!(h(Some("Workspace > Editor"), &[]));
        assert!(h(Some("Workspace"), &[]));
        assert!(!h(Some("Editor > Popup"), &["Editor"]));
        assert!(!h(Some("!Editor"), &["Editor"]));
        assert!(!h(Some("EditorTabs"), &[]));
        assert!(!h(Some("Terminal"), &["Editor"]));
        assert!(!h(Some("not a ( predicate"), &["Editor"]));
    }

    fn fleet_taken() -> Vec<(char, ChordModes)> {
        let s = state("");
        s.taken()
    }

    #[test]
    fn what_vim_does_with_a_chord() {
        let taken = fleet_taken();
        let h = |chord: &str| vim_hears(chord, &taken, L);
        assert_eq!(h("ctrl-d"), Some(VimHears::Takes));
        assert_eq!(h("ctrl-w ctrl-s"), Some(VimHears::Takes));
        assert_eq!(h("ctrl-s"), None);
        assert_eq!(h("ctrl-shift-d"), None);
        assert_eq!(h("alt-d"), None);
        assert_eq!(h("ctrl-home"), None);
        assert_eq!(h("f5"), None);
        assert_eq!(h("shift-f6"), None);
        // Insert mode leaves Ctrl+X (cut) and Ctrl+B to the keymap.
        let nv = ChordModes {
            normal: true,
            visual: true,
            insert: false,
        };
        assert_eq!(h("ctrl-x"), Some(VimHears::In(nv)));
        assert_eq!(h("ctrl-b"), Some(VimHears::In(nv)));
        assert_eq!(VimHears::In(nv).note(), "Vim in normal, visual mode");
        // Normal mode leaves Ctrl+[ with nothing to end.
        assert!(matches!(h("ctrl-["), Some(VimHears::In(m)) if !m.normal && m.insert));
        for k in [
            "escape",
            "return",
            "shift-return",
            "backspace",
            "tab",
            "shift-tab",
            "delete",
            "insert",
            "up",
            "shift-down",
            "home",
            "end",
            "pageup",
            "pagedown",
            "a",
            "shift-a",
            "space",
            "shift-1",
            "/",
        ] {
            assert_eq!(h(k), Some(VimHears::First), "{k}");
        }
        // A chord handed to vim that it has no meaning for is the keymap's.
        let mut s = state("");
        s.chords = vec!['s'];
        assert_eq!(vim_hears("ctrl-s", &s.taken(), L), None);
        // Not handed to vim at all.
        s.chords = vec!['s'];
        assert_eq!(vim_hears("ctrl-d", &s.taken(), L), None);
        // The Mac's Cmd is the platform's key.
        assert_eq!(vim_hears("cmd-d", &taken, Platform::Mac), None);
        assert_eq!(
            vim_hears("ctrl-d", &taken, Platform::Mac),
            Some(VimHears::Takes)
        );
    }

    /// Linux's defaults Ctrl+F (find), Ctrl+R (run) and Ctrl+O (open) are
    /// the workspace's: vim takes them in the editor all the same; Ctrl+X
    /// (cut) still cuts while typing.
    #[test]
    fn workspace_bindings_and_insert_modes_chords_are_marked_as_heard() {
        let entry = |chord: &str, contexts: Vec<&'static str>| Entry {
            id: "x",
            spelt: "x".into(),
            title: "X".into(),
            chord: Some(chord.into()),
            when: None,
            contexts,
            origin: Some(Origin::Keymap(weep_keymap::Source::Default)),
            removed: false,
            precedence: Some(0),
            vim: None,
            hears: None,
        };
        let mut e = vec![
            entry("ctrl-f", vec!["Workspace"]),
            entry("ctrl-r", vec!["Workspace"]),
            entry("ctrl-o", vec!["Workspace"]),
            entry("ctrl-x", vec!["Editor"]),
            entry("ctrl-d", vec!["List"]),
            entry("ctrl-s", vec!["Workspace"]),
        ];
        mark_overrides(&mut e, &fleet_taken(), L);
        let notes: Vec<Option<String>> = e.iter().map(Entry::note).collect();
        assert_eq!(
            notes,
            [
                Some("Vim in normal, visual mode".into()),
                Some("Vim in normal, insert mode".into()),
                Some("Vim in normal, insert mode".into()),
                Some("Vim in normal, visual mode".into()),
                None,
                None,
            ]
        );
    }
}
