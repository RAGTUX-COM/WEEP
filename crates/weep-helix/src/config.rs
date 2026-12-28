//! A Helix `config.toml` read for what WEEP's Helix mode can use: the
//! `[keys.normal]`, `[keys.select]` and `[keys.insert]` tables laid over
//! the default keymaps, and the `[editor]` options the engine has. What it
//! cannot use is passed over and named once in what comes back.

use crate::engine::{Helix, Mode};
use crate::keymap::{command_index, parse_key, parse_keys, Binding, Keymaps, Menu};
use crate::prompt::TYPABLE;
use toml::{Table, Value};

/// One binding as [`Helix::listed`] gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub modes: Vec<Mode>,
    pub keys: Vec<weep_vim::Key>,
    /// The command as a config names it, and what it does.
    pub name: String,
    pub doc: String,
    /// The config's, not the default keymap's.
    pub configured: bool,
}

impl Helix {
    /// Reads `text` as a `config.toml`: the keymaps start again from the
    /// defaults and take its `[keys]` tables, the options start again from
    /// theirs and take what `[editor]` has of them. What was passed over,
    /// a line each; a text that is no TOML changes nothing and says why.
    ///
    /// With `editor` false only the `[keys]` tables are taken (Helix's own
    /// file read for an editor that is not Helix: its options stay its).
    pub fn load_config(&mut self, text: &str, editor: bool) -> Vec<String> {
        let table: Table = match text.parse() {
            Ok(t) => t,
            Err(e) => return vec![format!("config.toml: {}", e.message())],
        };
        let mut said = Vec::new();
        self.reset_config();
        if let Some(Value::Table(keys)) = table.get("keys") {
            for (name, mode) in [
                ("normal", Mode::Normal),
                ("select", Mode::Select),
                ("insert", Mode::Insert),
            ] {
                if let Some(Value::Table(t)) = keys.get(name) {
                    let menu = read_menu(t, &format!("keys.{name}"), &mut said);
                    let root = self.keymaps.menu_mut(mode);
                    for (key, binding) in menu.keys {
                        root.bind(&[key], binding);
                    }
                }
            }
        }
        if !editor {
            return said;
        }
        if let Some(Value::Table(editor)) = table.get("editor") {
            let mut flat = Vec::new();
            flatten(editor, "", &mut flat);
            let mut ignored = Vec::new();
            for (key, value) in flat {
                match self.set_option(&key, &value) {
                    Ok(true) => {}
                    Ok(false) => ignored.push(key),
                    Err(e) => said.push(format!("editor.{e}")),
                }
            }
            if !ignored.is_empty() {
                said.push(format!(
                    "[editor] options WEEP's Helix mode does not take: {}",
                    ignored.join(", ")
                ));
            }
        }
        let other: Vec<&str> = table
            .keys()
            .map(String::as_str)
            .filter(|k| !matches!(*k, "keys" | "editor"))
            .collect();
        if !other.is_empty() {
            said.push(format!("Not read: {}", other.join(", ")));
        }
        said
    }

    /// The default keymaps and options again.
    pub fn reset_config(&mut self) {
        self.keymaps = Keymaps::default();
        self.options = Default::default();
    }

    /// Every binding of a mode, its keys in Helix's notation and what it
    /// runs, for an app to list.
    pub fn bindings(&self, mode: Mode) -> Vec<(Vec<weep_vim::Key>, Binding)> {
        self.keymaps.bindings(mode)
    }

    /// The three modes' bindings as one list for an app to show: normal
    /// mode's in the keymap's order, then what select mode has beside or
    /// instead of them, then insert mode's; a binding two modes share is
    /// one row.
    pub fn listed(&self) -> Vec<Listed> {
        let default = Keymaps::default();
        let mut out: Vec<Listed> = Vec::new();
        for mode in [Mode::Normal, Mode::Select, Mode::Insert] {
            for (keys, binding) in self.keymaps.bindings(mode) {
                let configured = default.lookup(mode, &keys) != Some(&binding);
                let row = Listed {
                    modes: vec![mode],
                    name: binding.name(),
                    doc: binding.describe(),
                    keys,
                    configured,
                };
                // The rows of one key path are few: the first of its keys
                // and name is the one.
                match out.iter_mut().find(|r| {
                    r.keys == row.keys && r.name == row.name && r.configured == row.configured
                }) {
                    Some(same) => same.modes.push(mode),
                    None => out.push(row),
                }
            }
        }
        out
    }

    /// The Ctrl chords a mode's keymap begins a binding with.
    pub fn ctrl_chords(&self, mode: Mode) -> Vec<char> {
        self.keymaps.ctrl_chords(mode)
    }
}

fn flatten(table: &Table, prefix: &str, out: &mut Vec<(String, String)>) {
    for (key, value) in table {
        let name = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            Value::Table(t) => flatten(t, &name, out),
            Value::String(s) => out.push((name, s.clone())),
            Value::Boolean(b) => out.push((name, b.to_string())),
            Value::Integer(i) => out.push((name, i.to_string())),
            Value::Float(f) => out.push((name, f.to_string())),
            _ => out.push((name, String::new())),
        }
    }
}

fn read_menu(table: &Table, at: &str, said: &mut Vec<String>) -> Menu {
    let mut menu = Menu::default();
    for (name, value) in table {
        let Some(key) = parse_key(name) else {
            said.push(format!("{at}: no key is named \"{name}\""));
            continue;
        };
        if let Some(binding) = read_binding(value, &format!("{at}.{name}"), said) {
            menu.bind(&[key], binding);
        }
    }
    menu
}

fn read_binding(value: &Value, at: &str, said: &mut Vec<String>) -> Option<Binding> {
    match value {
        Value::String(s) => {
            if let Some(line) = s.strip_prefix(':') {
                let name = line.split_whitespace().next().unwrap_or("");
                if !TYPABLE.iter().any(|(names, _)| names.contains(&name))
                    && name.parse::<usize>().is_err()
                {
                    said.push(format!("{at}: WEEP's Helix mode has no command :{name}"));
                    return None;
                }
                Some(Binding::Typable(line.to_string()))
            } else if let Some(keys) = s.strip_prefix('@') {
                Some(Binding::Macro(parse_keys(keys)))
            } else {
                match command_index(s) {
                    Some(ix) => Some(Binding::Command(ix)),
                    None => {
                        said.push(format!("{at}: WEEP's Helix mode has no command {s}"));
                        None
                    }
                }
            }
        }
        Value::Array(list) => {
            let all: Vec<Binding> = list
                .iter()
                .filter_map(|v| read_binding(v, at, said))
                .collect();
            (all.len() == list.len()).then_some(Binding::Seq(all))
        }
        Value::Table(t) => Some(Binding::Menu(read_menu(t, at, said))),
        _ => {
            said.push(format!(
                "{at}: not a command, a list of them or a table of keys"
            ));
            None
        }
    }
}
