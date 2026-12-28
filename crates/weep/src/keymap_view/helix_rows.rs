//! The table's rows for Helix mode (`weep.helix.enabled`), as plain data,
//! beside vim's (`vim_rows.rs`): its keymaps' bindings, and which of the
//! keymap's bindings the engine takes while an editor has the focus.
//!
//! What the engine is handed is `helix::route`'s to say, so the rows and
//! the marks ask it: a binding is listed in a mode when its first key
//! reaches the engine there, the ones after it being the engine's (`C-c` and `C-s` only when
//! `weep.helix.ctrlKeys` names them), and a keymap binding heard in the
//! editor is marked with the modes its first stroke is taken in. Each row
//! has Helix's description as its title ("Helix | Goto last line"), the
//! command's name (what a config calls it) as its id, a box per key, and
//! its modes in When.

use super::rows::{Entry, Origin, VimRow};
use super::vim_rows::{editor_stack, heard_in_editor, key_shown, os_of, VimHears};
use crate::vim::Route;
use weep_helix::{keys_text, parse_keys, Key, KeyCode, Listed, Mode};
use weep_keymap::Platform;
use weep_vim::ChordModes;

/// What of Helix mode the table shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelixState {
    /// Helix mode is the one in use; everything else is empty while not.
    pub on: bool,
    /// The Ctrl chords it may take (`helix::ctrl_chords`).
    pub chords: Vec<char>,
    pub bindings: Vec<Listed>,
    /// `weep.helix.lists`.
    pub lists: bool,
}

const MODES: [Mode; 3] = [Mode::Normal, Mode::Select, Mode::Insert];

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "normal",
        Mode::Select => "select",
        Mode::Insert => "insert",
    }
}

/// The modes of `modes` by Helix's names (vim's visual is its select).
pub fn mode_names(modes: ChordModes) -> Vec<&'static str> {
    [
        (modes.normal, Mode::Normal),
        (modes.visual, Mode::Select),
        (modes.insert, Mode::Insert),
    ]
    .into_iter()
    .filter_map(|(on, m)| on.then_some(mode_name(m)))
    .collect()
}

/// A mode in vim's terms, as `helix::route` takes it.
fn vim_mode(mode: Mode) -> weep_vim::Mode {
    match mode {
        Mode::Normal => weep_vim::Mode::Normal,
        Mode::Select => weep_vim::Mode::Visual(weep_vim::VisualKind::Char),
        Mode::Insert => weep_vim::Mode::Insert,
    }
}

impl HelixState {
    /// Whether `key` reaches the engine in `mode`, `bound` saying whether
    /// its keymap has it there.
    fn reaches(&self, key: Key, mode: Mode, bound: bool) -> bool {
        crate::helix::route(Some(key), vim_mode(mode), false, bound, &self.chords) != Route::Keymap
    }

    /// The modes the engine takes `key` in as the first of a binding.
    pub fn taken(&self, key: Key) -> ChordModes {
        let takes = |mode: Mode| {
            let bound = key.code == KeyCode::Esc
                || self
                    .bindings
                    .iter()
                    .any(|b| b.keys.first() == Some(&key) && b.modes.contains(&mode));
            self.reaches(key, mode, bound)
        };
        ChordModes {
            normal: takes(Mode::Normal),
            visual: takes(Mode::Select),
            insert: takes(Mode::Insert),
        }
    }

    /// The modes `row`'s first key reaches the engine in.
    fn modes(&self, row: &Listed) -> Vec<Mode> {
        MODES
            .into_iter()
            .filter(|m| {
                row.modes.contains(m)
                    && row.keys.first().is_some_and(|k| self.reaches(*k, *m, true))
            })
            .collect()
    }
}

/// A lone key as the keymap's chord spelling where it has one a recorded
/// shortcut finds: Ctrl or Alt with a letter or digit.
fn chord(keys: &[Key]) -> Option<String> {
    let [key] = keys else {
        return None;
    };
    let KeyCode::Char(c) = key.code else {
        return None;
    };
    if !(key.ctrl || key.alt) || !c.is_ascii_alphanumeric() {
        return None;
    }
    Some(format!(
        "{}{}{}{}",
        if key.ctrl { "ctrl-" } else { "" },
        if key.alt { "alt-" } else { "" },
        if c.is_ascii_uppercase() { "shift-" } else { "" },
        c.to_ascii_lowercase()
    ))
}

/// Keys as a macro writes them (`keys_text`), a space as `<space>`.
fn notation(keys: &[Key]) -> String {
    keys_text(keys).replace(' ', "<space>")
}

/// Helix mode's rows (none while it is off): the config's bindings, then
/// the default keymaps', in the engine's order, then the lists' keys.
pub fn entries(state: &HelixState, platform: Platform) -> Vec<Entry> {
    if !state.on {
        return Vec::new();
    }
    let (own, default): (Vec<&Listed>, Vec<&Listed>) =
        state.bindings.iter().partition(|b| b.configured);
    let mut out: Vec<Entry> = own
        .into_iter()
        .chain(default)
        .filter_map(|b| {
            let modes = state.modes(b);
            if modes.is_empty() {
                return None;
            }
            let chord = chord(&b.keys);
            Some(Entry {
                id: "",
                spelt: b.name.clone(),
                title: format!("Helix | {}", b.doc),
                when: None,
                contexts: vec!["Editor"],
                origin: Some(if b.configured {
                    Origin::HelixConfig
                } else {
                    Origin::Helix
                }),
                removed: false,
                precedence: None,
                vim: Some(VimRow {
                    keys: match chord {
                        Some(_) => Vec::new(),
                        None => b.keys.iter().map(|k| key_shown(k, platform)).collect(),
                    },
                    notation: notation(&b.keys),
                    modes: modes.into_iter().map(mode_name).collect(),
                    action: None,
                }),
                chord,
                hears: None,
            })
        })
        .collect();
    if state.lists {
        for (keys, what) in LIST_KEYS {
            let keys = parse_keys(keys);
            let chord = chord(&keys);
            out.push(Entry {
                id: "",
                spelt: keys_text(&keys),
                title: format!("Helix | {what}"),
                when: None,
                contexts: vec!["List", "FileTree"],
                origin: Some(Origin::Helix),
                removed: false,
                precedence: None,
                vim: Some(VimRow {
                    keys: match chord {
                        Some(_) => Vec::new(),
                        None => keys.iter().map(|k| key_shown(k, platform)).collect(),
                    },
                    notation: notation(&keys),
                    modes: Vec::new(),
                    action: None,
                }),
                chord,
                hears: None,
            });
        }
    }
    out
}

/// The lists' keys (`list::modal_list_key`, and a panel's Ctrl+W).
const LIST_KEYS: [(&str, &str); 8] = [
    ("j", "Next row"),
    ("k", "Previous row"),
    ("gg", "First row"),
    ("ge", "Last row"),
    ("<C-d>", "Half page down"),
    ("<C-u>", "Half page up"),
    ("<C-w>", "Window mode"),
    ("/", "Search"),
];

/// Marks the keymap's bindings in `entries` whose first stroke the engine
/// takes while an editor has the focus, with the modes it does.
pub fn mark_overrides(entries: &mut [Entry], state: &HelixState, platform: Platform) {
    let stack = editor_stack();
    for e in entries.iter_mut() {
        if e.removed || e.is_vim() {
            continue;
        }
        let Some(chord) = &e.chord else { continue };
        if heard_in_editor(e.when.as_deref(), &e.contexts, &stack) {
            e.hears = hears(chord, state, platform);
        }
    }
}

/// What Helix mode does in the editor with a binding on `chord` (Fleet's
/// spelling, a sequence by its first stroke).
pub fn hears(chord: &str, state: &HelixState, platform: Platform) -> Option<VimHears> {
    let gpui = weep_keymap::chord_to_gpui_on(chord, platform)?;
    let first = gpui.split(' ').next()?;
    let stroke = gpui::Keystroke::parse_with_os(first, os_of(platform)).ok()?;
    let taken = state.taken(crate::helix::key_of(&stroke)?);
    taken.any().then_some(VimHears::Helix(taken))
}

/// The chords that begin a binding of Helix mode's, as rows for the
/// shortcut dialog's conflicts: what each does (a menu's by how many keys
/// follow it) and the modes it is taken in.
pub fn conflict_rows(state: &HelixState) -> Vec<super::Row> {
    let mut out: Vec<super::Row> = Vec::new();
    for b in &state.bindings {
        let Some(first) = b.keys.first() else {
            continue;
        };
        let Some(chord) = chord(&[*first]) else {
            continue;
        };
        let taken = state.taken(*first);
        if !taken.any() || out.iter().any(|r| r.chords == [chord.clone()]) {
            continue;
        }
        let what = if b.keys.len() == 1 {
            b.doc.clone()
        } else {
            format!("{} …", weep_helix::key_name(first))
        };
        let whose = if taken.all() {
            "taken by Helix in the editor".to_string()
        } else {
            format!(
                "taken by Helix in the editor in {} mode",
                mode_names(taken).join(", ")
            )
        };
        out.push(super::Row {
            id: "",
            title: format!("Helix | {what} ({whose})"),
            chords: vec![chord],
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::rows::filter_entries;
    use super::*;
    use weep_helix::Helix;
    use weep_settings::helix::HELIX_CTRL_CHORDS;

    const L: Platform = Platform::Linux;

    fn state(config: &str) -> HelixState {
        let mut hx = Helix::new();
        assert_eq!(hx.load_config(config, true), Vec::<String>::new());
        HelixState {
            on: true,
            chords: HELIX_CTRL_CHORDS.to_vec(),
            bindings: hx.listed(),
            lists: false,
        }
    }

    fn find<'a>(e: &'a [Entry], keys: &str) -> Vec<&'a Entry> {
        e.iter()
            .filter(|e| e.vim.as_ref().is_some_and(|v| v.notation == keys))
            .collect()
    }

    #[test]
    fn nothing_while_helix_mode_is_off() {
        let mut s = state("");
        s.on = false;
        assert!(entries(&s, L).is_empty());
    }

    #[test]
    fn a_row_per_binding_with_its_modes() {
        let e = entries(&state(""), L);
        assert!(e
            .iter()
            .all(|e| e.origin == Some(Origin::Helix) && e.is_vim() && e.is_helix()));
        // One command in two modes is one row, two commands are two.
        let ge = find(&e, "ge");
        assert_eq!(ge.len(), 2);
        assert_eq!(ge[0].spelt, "goto_last_line");
        assert_eq!(ge[0].when_text(), "Editor, helix normal");
        assert_eq!(ge[1].when_text(), "Editor, helix select");
        assert_eq!(ge[0].vim.as_ref().unwrap().keys, ["g", "e"]);
        let d = find(&e, "d");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].when_text(), "Editor, helix normal, select");
        assert_eq!(d[0].action_id(), None);
        // A chord is one the recorder finds; Shift is said.
        let half = find(&e, "<C-d>");
        assert_eq!(half[0].chord.as_deref(), Some("ctrl-d"));
        assert!(e.iter().any(|e| e.chord.as_deref() == Some("alt-shift-c")));
        assert_eq!(
            find(&e, "<space>f")[0].vim.as_ref().unwrap().keys,
            ["Space", "f"]
        );
        // The lists' keys last, heard in the lists.
        let mut s = state("");
        s.lists = true;
        let with = entries(&s, L);
        assert_eq!(with.len(), e.len() + 8);
        assert_eq!(with.last().unwrap().when_text(), "List, FileTree");
        assert_eq!(find(&e, "<C-w><C-s>").len(), 1);
        // Ctrl+C and Ctrl+S stay the keymap's: no row, unless listed.
        assert!(find(&e, "<C-c>").is_empty() && find(&e, "<C-s>").is_empty());
        let mut s = state("");
        s.chords.push('c');
        assert_eq!(find(&entries(&s, L), "<C-c>").len(), 1);
        // The search: by Helix's name, by source, by keys.
        let got = |q: &str| filter_entries(&e, q, L).len();
        assert_eq!(got("@command:goto_last_line"), 1);
        assert_eq!(got("@source:helix"), e.len());
        assert_eq!(got("@source:helixconfig"), 0);
        assert_eq!(got("\"ge\""), 2);
    }

    #[test]
    fn the_configs_keys_come_first_with_their_source() {
        let s = state(
            "[keys.normal]\nq = \"extend_line_below\"\nZ = { x = \":w\" }\n[keys.insert]\nC-w = \"normal_mode\"\n",
        );
        let e = entries(&s, L);
        let own: Vec<(&str, String, String)> = e
            .iter()
            .take_while(|e| e.origin == Some(Origin::HelixConfig))
            .map(|e| {
                let v = e.vim.as_ref().unwrap();
                (e.spelt.as_str(), v.notation.clone(), e.when_text())
            })
            .collect();
        let row = |a, b: &str, c: &str| (a, b.to_string(), c.to_string());
        assert_eq!(
            own,
            [
                row("extend_line_below", "q", "Editor, helix normal"),
                row(":w", "Zx", "Editor, helix normal"),
                row("normal_mode", "<C-w>", "Editor, helix insert"),
            ]
        );
        assert_eq!(filter_entries(&e, "@source:helixconfig", L).len(), 3);
    }

    #[test]
    fn the_keymaps_bindings_say_what_helix_takes() {
        let s = state("");
        let note = |chord: &str| hears(chord, &s, L).map(VimHears::note);
        assert_eq!(note("ctrl-w").as_deref(), Some("Helix takes it"));
        assert_eq!(note("ctrl-d").as_deref(), Some("Helix takes it"));
        assert_eq!(
            note("ctrl-o").as_deref(),
            Some("Helix in normal, select mode")
        );
        assert_eq!(
            note("ctrl-a").as_deref(),
            Some("Helix in normal, select mode")
        );
        assert_eq!(note("ctrl-c"), None);
        assert_eq!(note("ctrl-shift-w"), None);
        assert_eq!(note("f5"), None);
        assert_eq!(
            note("alt-s").as_deref(),
            Some("Helix in normal, select mode")
        );
        assert_eq!(note("alt-q"), None);
        assert_eq!(note("escape").as_deref(), Some("Helix takes it"));
        assert!(hears("escape", &s, L).unwrap().always());
        // The dialog's conflicts: a row a chord.
        let rows = conflict_rows(&s);
        let of = |chord: &str| {
            rows.iter()
                .find(|r| r.chords == [chord])
                .map(|r| r.title.clone())
        };
        assert_eq!(
            of("ctrl-w").as_deref(),
            Some("Helix | C-w … (taken by Helix in the editor)")
        );
        assert!(of("alt-s").unwrap().ends_with("in normal, select mode)"));
        assert_eq!(of("ctrl-c"), None);
        assert_eq!(parse_keys("<C-w>")[0], Key::ctrl('w'));
    }
}
