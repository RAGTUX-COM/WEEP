//! Keymaps in JetBrains Fleet's JSON format, so WEEP's bindings are written
//! in the same file a Fleet user already edits (`user.json`'s `keymap`
//! array) and a Fleet keymap drops in unchanged.
//!
//! The format is `{ "keymap": [ { "key": "ctrl-f4", "mac": "cmd-w",
//! "linux": ..., "win": ..., "action": "close-tab" }, ... ] }`. `key` is
//! the chord on every platform that has no more specific entry; `mac`,
//! `win` and `linux` override it. Chords are dash-joined modifier names
//! (`ctrl`, `alt`, `shift`, `cmd`, `meta`) and one key name, Fleet's
//! spelling (`period`, `leftbracket`, `digit7`, `numpadenter`, `return`).
//! Fleet allows `//` comments and trailing commas, so the parser strips
//! them first.
//!
//! WEEP adds one key of its own to an entry, `weep.when`: the condition the
//! chord is heard under, a gpui key context predicate (`Editor`,
//! `Editor && !Terminal`, `Workspace > FileTree`). Fleet's entries have
//! none (its classes read `key`, the platform keys, `action` and
//! `trigger`); without it the app binds the action where its own table
//! says. Every binding also carries the [`Source`] it came from, which the
//! Keymap tab shows and the precedence follows: a later binding wins
//! over an earlier one in the same context.

pub mod user;

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Mac,
    Windows,
}

impl Platform {
    pub fn current() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(target_os = "windows") {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

/// Where a binding comes from, in the order the app lays them over each
/// other: a later layer's binding wins over an earlier one's in the same
/// context.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    /// Fleet's defaults, bundled with WEEP.
    #[default]
    Default,
    /// The preset the `keymap` setting names (one of Fleet's files).
    Preset,
    /// WEEP's own chords for that preset, where it leaves them free.
    Weep,
    /// The user's `keymap.json`.
    User,
}

/// One entry of the `keymap` array.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub key: Option<String>,
    pub mac: Option<String>,
    pub win: Option<String>,
    pub linux: Option<String>,
    pub action: String,
    /// WEEP's `weep.when`: the gpui key context predicate the chord is
    /// heard under, in place of the one the app's table gives the action
    /// (normalised: [`normalize_when`]; empty is none).
    #[serde(default, rename = "weep.when", deserialize_with = "when_field")]
    pub when: Option<String>,
    /// The layer the entry was read from; not in the file.
    #[serde(skip)]
    pub source: Source,
}

fn when_field<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let raw: Option<String> = Option::deserialize(d)?;
    Ok(raw.as_deref().and_then(normalize_when))
}

/// A `weep.when` as WEEP compares and writes it: its runs of white space
/// made one space, trimmed; `None` when nothing is left.
pub fn normalize_when(when: &str) -> Option<String> {
    let s = when.split_whitespace().collect::<Vec<_>>().join(" ");
    (!s.is_empty()).then_some(s)
}

impl Binding {
    /// The chord this entry means on `platform`, if any.
    pub fn chord_for(&self, platform: Platform) -> Option<&str> {
        let specific = match platform {
            Platform::Linux => &self.linux,
            Platform::Mac => &self.mac,
            Platform::Windows => &self.win,
        };
        specific.as_deref().or(self.key.as_deref())
    }
}

/// A binding resolved for one platform, in both spellings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    /// Fleet's spelling, for display and for writing back.
    pub chord: String,
    /// gpui's spelling (`ctrl-shift-[`), for `KeyBinding::new`.
    pub keystroke: String,
    pub action: String,
    /// The entry's `weep.when`, if any.
    pub when: Option<String>,
    pub source: Source,
    /// The entry's place in [`Keymap::bindings`]: the order the app binds
    /// in, a higher one winning over a lower in the same context.
    pub index: usize,
}

/// An entry that takes a chord away (`"action": "-debug/step-into"`), as
/// the Keymap tab lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    pub chord: String,
    /// The action it takes the chord from, without the `-`.
    pub action: String,
    /// Only the bindings with this same `weep.when` lose the chord (none:
    /// those with none).
    pub when: Option<String>,
    pub source: Source,
    pub index: usize,
}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    keymap: Vec<Binding>,
}

#[derive(Clone, Debug, Default)]
pub struct Keymap {
    pub bindings: Vec<Binding>,
}

/// Removes `//` line comments (outside strings) and trailing commas.
fn strip_json5(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                in_string = !in_string;
                out.push(c);
            }
            '\\' if in_string => {
                out.push(c);
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            '/' if !in_string && chars.peek() == Some(&'/') => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    // Trailing commas: a comma followed only by whitespace and a closer.
    let mut cleaned = String::with_capacity(out.len());
    let bytes: Vec<char> = out.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '"' && (i == 0 || bytes[i - 1] != '\\') {
            in_string = !in_string;
        }
        if c == ',' && !in_string {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_whitespace() {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == '}' || bytes[j] == ']') {
                i += 1;
                continue;
            }
        }
        cleaned.push(c);
        i += 1;
    }
    cleaned
}

impl Keymap {
    pub fn parse(src: &str) -> Result<Keymap> {
        let file: File = serde_json::from_str(&strip_json5(src)).context("keymap JSON")?;
        Ok(Keymap {
            bindings: file.keymap,
        })
    }

    /// The same keymap with every entry marked as read from `source`.
    pub fn with_source(mut self, source: Source) -> Keymap {
        for b in &mut self.bindings {
            b.source = source;
        }
        self
    }

    /// The entries that take a chord away on `platform`, in file order.
    pub fn removals(&self, platform: Platform) -> Vec<Removal> {
        self.bindings
            .iter()
            .enumerate()
            .filter_map(|(index, b)| {
                let action = b.action.strip_prefix('-')?;
                Some(Removal {
                    chord: b.chord_for(platform)?.to_string(),
                    action: action.to_string(),
                    when: b.when.clone(),
                    source: b.source,
                    index,
                })
            })
            .collect()
    }

    /// Every binding that applies on `platform`, in file order. Chords that
    /// gpui cannot express (mouse buttons) are left out.
    ///
    /// An entry whose action starts with `-` (`{"key": "f11", "action":
    /// "-debug/step-into"}`, what Fleet's Keymap tab writes to remove a
    /// chord the preset gives) takes that chord away from that action as
    /// bound by the entries before it, and binds nothing. It takes the chord
    /// only from the bindings with the same `weep.when` (none from none, as
    /// in Fleet's files, which have none), so a removal written for one
    /// binding leaves a conditioned one on the same chord alone.
    pub fn resolved(&self, platform: Platform) -> Vec<Resolved> {
        let mut out: Vec<Resolved> = Vec::new();
        for (index, b) in self.bindings.iter().enumerate() {
            let Some(chord) = b.chord_for(platform) else {
                continue;
            };
            if let Some(action) = b.action.strip_prefix('-') {
                out.retain(|r| {
                    !(r.action == action
                        && same_chord(&r.chord, chord, platform)
                        && r.when == b.when)
                });
                continue;
            }
            let Some(keystroke) = chord_to_gpui_on(chord, platform) else {
                continue;
            };
            out.push(Resolved {
                chord: chord.to_string(),
                keystroke,
                action: b.action.clone(),
                when: b.when.clone(),
                source: b.source,
                index,
            });
        }
        out
    }

    /// Adds or overrides bindings with those of `other` (a user keymap over
    /// the default one).
    pub fn merge(&mut self, other: Keymap) {
        self.bindings.extend(other.bindings);
    }

    /// A preset (one of Fleet's keymap files) over this keymap, with `own`:
    /// the chords an application gives its own actions in that preset, in
    /// this same format (the IDE's defaults for actions Fleet has no id
    /// for). The preset is merged in whole; each of `own`'s chords only
    /// where the preset leaves it free on `platform`: no binding of the
    /// preset holds it, and no binding of this keymap does but those of
    /// actions the preset binds elsewhere. Such a moved binding is left
    /// behind no longer: it goes, and the chord is `own`'s alone. The
    /// result is for `platform` (a dropped entry goes on every platform).
    pub fn merge_preset(&mut self, preset: Keymap, own: Option<Keymap>, platform: Platform) {
        // The actions the preset binds on this platform: their chords here
        // are the preset's, wherever this keymap had them.
        let moved: std::collections::HashSet<String> = preset
            .bindings
            .iter()
            .filter(|b| b.chord_for(platform).is_some())
            .map(|b| b.action.clone())
            .collect();
        let preset_chords: Vec<String> = preset
            .bindings
            .iter()
            .filter_map(|b| b.chord_for(platform).map(str::to_string))
            .collect();
        self.merge(preset);
        let on = |b: &Binding, chord: &str| {
            b.chord_for(platform)
                .is_some_and(|c| same_chord(c, chord, platform))
        };
        for b in own.map(|k| k.bindings).unwrap_or_default() {
            let Some(chord) = b.chord_for(platform).map(str::to_string) else {
                continue;
            };
            let preset_holds = preset_chords
                .iter()
                .any(|c| same_chord(c, &chord, platform));
            // This keymap's binding of an action the preset left alone, or
            // an earlier chord of `own`.
            let others_hold = self
                .bindings
                .iter()
                .any(|x| on(x, &chord) && !moved.contains(&x.action));
            if preset_holds || others_hold {
                continue;
            }
            // Only bindings the preset moved away hold it, if any: they go.
            self.bindings.retain(|x| !on(x, &chord));
            self.bindings.push(b);
        }
    }
}

/// Whether two chords in Fleet's spelling are one key on `platform`
/// (`return` and `numpadenter` are both gpui's `enter`; `shift-ctrl-w`
/// is `ctrl-shift-w`).
pub fn same_chord(a: &str, b: &str, platform: Platform) -> bool {
    // Through gpui's spelling and back: the modifiers in one order.
    let norm = |c: &str| chord_to_gpui_on(c, platform).map(|k| chord_from_gpui(&k, platform));
    match (norm(a), norm(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Fleet's key names that gpui spells differently.
fn key_name(fleet: &str) -> Option<String> {
    let k = fleet.to_ascii_lowercase();
    let mapped = match k.as_str() {
        "return" | "numpadenter" => "enter",
        "escape" | "esc" => "escape",
        "backspace" => "backspace",
        "delete" | "del" => "delete",
        "tab" => "tab",
        "space" => "space",
        "up" | "down" | "left" | "right" | "home" | "end" | "insert" => k.as_str(),
        "pageup" | "page_up" => "pageup",
        "pagedown" | "page_down" => "pagedown",
        "period" | "numpaddecimal" => ".",
        "comma" => ",",
        "slash" | "numpaddivide" => "/",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" | "apostrophe" => "'",
        "backquote" | "grave" | "graveaccent" | "backtick" => "`",
        "minus" | "numpadsubtract" => "-",
        "equals" | "equal" | "equalssign" => "=",
        "plus" | "numpadadd" => "+",
        "numpadmultiply" | "asterisk" => "*",
        "leftbracket" | "openbracket" => "[",
        "rightbracket" | "closebracket" => "]",
        "mouse4" | "mouse5" | "mouse3" | "mouse1" | "mouse2" => return None,
        _ => {
            if let Some(d) = k.strip_prefix("digit") {
                return Some(d.to_string());
            }
            if let Some(d) = k.strip_prefix("numpad") {
                return d.chars().all(|c| c.is_ascii_digit()).then(|| d.to_string());
            }
            if k.len() == 1 || (k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit())) {
                return Some(k);
            }
            return None;
        }
    };
    Some(mapped.to_string())
}

/// `ctrl-shift-leftbracket` → `ctrl-shift-[`. Returns `None` for chords
/// gpui has no spelling for. A two-chord sequence (`ctrl-shift-g
/// ctrl-shift-a`, Fleet's git keys) becomes gpui's space-separated one.
pub fn chord_to_gpui(chord: &str) -> Option<String> {
    chord_to_gpui_on(chord, Platform::Mac)
}

/// [`chord_to_gpui`] for a platform: on Windows and Linux gpui reports a
/// shifted symbol key as the shifted character without Shift (Ctrl+Shift+`
/// arrives as `ctrl-~`), so `ctrl-shift-graveaccent` becomes `ctrl-~` there.
pub fn chord_to_gpui_on(chord: &str, platform: Platform) -> Option<String> {
    let fold = platform != Platform::Mac;
    let mut chords = chord.split_whitespace();
    let first = chords.next()?;
    let mut out = single_chord_to_gpui(first, fold)?;
    for next in chords {
        out.push(' ');
        out.push_str(&single_chord_to_gpui(next, fold)?);
    }
    Some(out)
}

/// The character Shift puts on a US keyboard's symbol or digit key.
fn shifted_symbol(key: &str) -> Option<&'static str> {
    Some(match key {
        "`" => "~",
        "1" => "!",
        "2" => "@",
        "3" => "#",
        "4" => "$",
        "5" => "%",
        "6" => "^",
        "7" => "&",
        "8" => "*",
        "9" => "(",
        "0" => ")",
        "-" => "_",
        "=" => "+",
        "[" => "{",
        "]" => "}",
        "\\" => "|",
        ";" => ":",
        "'" => "\"",
        "," => "<",
        "." => ">",
        "/" => "?",
        _ => return None,
    })
}

fn single_chord_to_gpui(chord: &str, fold_shift: bool) -> Option<String> {
    let mut parts: Vec<&str> = chord.split('-').collect();
    // A chord ending in the "-" key itself splits into an empty last part.
    if parts.last() == Some(&"") && parts.len() >= 2 {
        parts.pop();
        let n = parts.len();
        parts[n - 1] = "minus";
        if parts[n - 1].is_empty() {
            return None;
        }
    }
    let (key, mods) = parts.split_last()?;
    let key = key_name(key)?;
    let mut out = String::new();
    let mut seen = Vec::new();
    let mut mods: Vec<&str> = mods.to_vec();
    let shifted = fold_shift
        .then(|| shifted_symbol(&key))
        .flatten()
        .filter(|_| mods.iter().any(|m| m.eq_ignore_ascii_case("shift")));
    if shifted.is_some() {
        mods.retain(|m| !m.eq_ignore_ascii_case("shift"));
    }
    for m in mods {
        let m = match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "ctrl",
            "alt" | "option" => "alt",
            "shift" => "shift",
            "cmd" | "command" | "meta" | "super" | "win" => "cmd",
            _ => return None,
        };
        if !seen.contains(&m) {
            seen.push(m);
            out.push_str(m);
            out.push('-');
        }
    }
    match shifted {
        Some(s) => out.push_str(s),
        None => out.push_str(&key),
    }
    Some(out)
}

/// A shortcut as gpui reports a key press (`ctrl-shift-[`, `super-k`,
/// Linux's shift-folded `ctrl-~`) in Fleet's keymap spelling, for writing
/// into a keymap file: `ctrl-shift-leftbracket`, `meta-k` (`cmd-k` on
/// macOS), `ctrl-shift-graveaccent`. Modifiers in Fleet's order (ctrl,
/// shift, alt, then meta or cmd); a sequence stays one, space-separated.
pub fn chord_from_gpui(keystroke: &str, platform: Platform) -> String {
    keystroke
        .split_whitespace()
        .map(|chord| single_chord_from_gpui(chord, platform))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The key under a shifted symbol on a US keyboard (`~` is Shift+`).
fn unshifted(key: &str) -> Option<&'static str> {
    Some(match key {
        "~" => "`",
        "!" => "1",
        "@" => "2",
        "#" => "3",
        "$" => "4",
        "%" => "5",
        "^" => "6",
        "&" => "7",
        "*" => "8",
        "(" => "9",
        ")" => "0",
        "_" => "-",
        "+" => "=",
        "{" => "[",
        "}" => "]",
        "|" => "\\",
        ":" => ";",
        "\"" => "'",
        "<" => ",",
        ">" => ".",
        "?" => "/",
        _ => return None,
    })
}

/// A key's name in Fleet's files.
fn fleet_key_name(key: &str) -> String {
    match key {
        "enter" => "return".into(),
        "escape" => "escape".into(),
        "/" => "slash".into(),
        "\\" => "backslash".into(),
        "." => "period".into(),
        "," => "comma".into(),
        ";" => "semicolon".into(),
        "'" => "apostrophe".into(),
        "`" => "graveaccent".into(),
        "-" => "minus".into(),
        "=" => "equalssign".into(),
        "[" => "leftbracket".into(),
        "]" => "rightbracket".into(),
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => format!("digit{k}"),
        k => k.to_ascii_lowercase(),
    }
}

fn single_chord_from_gpui(chord: &str, platform: Platform) -> String {
    let mut parts: Vec<&str> = chord.split('-').collect();
    // The "-" key itself: `ctrl--` splits into a last empty part.
    let mut key = parts.pop().unwrap_or_default().to_string();
    if key.is_empty() && parts.last() == Some(&"") {
        parts.pop();
        key = "-".into();
    }
    let has = |names: &[&str]| {
        parts
            .iter()
            .any(|p| names.contains(&p.to_ascii_lowercase().as_str()))
    };
    let mut shift = has(&["shift"]);
    if let Some(base) = unshifted(&key) {
        key = base.to_string();
        shift = true;
    }
    // Fleet's Keymap tab writes `ctrl-shift-alt-i` (the probe); meta and
    // cmd last, an estimate.
    let mut out = Vec::new();
    if has(&["ctrl", "control"]) {
        out.push("ctrl".to_string());
    }
    if shift {
        out.push("shift".to_string());
    }
    if has(&["alt", "option"]) {
        out.push("alt".to_string());
    }
    if has(&["cmd", "super", "win", "platform", "meta", "command"]) {
        out.push(
            if platform == Platform::Mac {
                "cmd"
            } else {
                "meta"
            }
            .to_string(),
        );
    }
    out.push(fleet_key_name(&key));
    out.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_key_in_fleet_spelling() {
        let l = Platform::Linux;
        assert_eq!(chord_from_gpui("ctrl-shift-[", l), "ctrl-shift-leftbracket");
        assert_eq!(chord_from_gpui("ctrl-~", l), "ctrl-shift-graveaccent");
        assert_eq!(chord_from_gpui("super-k", l), "meta-k");
        assert_eq!(chord_from_gpui("cmd-k", Platform::Mac), "cmd-k");
        assert_eq!(chord_from_gpui("shift-alt-enter", l), "shift-alt-return");
        assert_eq!(chord_from_gpui("ctrl-alt-shift-i", l), "ctrl-shift-alt-i");
        assert_eq!(chord_from_gpui("ctrl--", l), "ctrl-minus");
        assert_eq!(chord_from_gpui("ctrl-1", l), "ctrl-digit1");
        assert_eq!(chord_from_gpui("f5", l), "f5");
        assert_eq!(
            chord_from_gpui("ctrl-shift-g ctrl-shift-a", l),
            "ctrl-shift-g ctrl-shift-a"
        );
        // Back again, as the keymap binds it.
        for k in [
            "ctrl-shift-[",
            "shift-alt-enter",
            "ctrl-1",
            "ctrl-/",
            "ctrl-=",
        ] {
            let fleet = chord_from_gpui(k, Platform::Mac);
            assert_eq!(
                chord_to_gpui_on(&fleet, Platform::Mac).as_deref(),
                Some(k),
                "{k} via {fleet}"
            );
        }
        assert_eq!(
            chord_to_gpui_on(&chord_from_gpui("ctrl-~", l), l).as_deref(),
            Some("ctrl-~")
        );
    }

    #[test]
    fn a_minus_entry_takes_a_chord_from_its_action() {
        let k = Keymap::parse(
            r#"{"keymap": [
                {"key": "f11", "action": "debug/step-into"},
                {"key": "ctrl-semicolon", "action": "debug/step-into"},
                {"key": "f11", "action": "debug/other"},
                {"key": "f11", "action": "-debug/step-into"}
            ]}"#,
        )
        .unwrap();
        let r = k.resolved(Platform::Linux);
        let of = |a: &str| {
            r.iter()
                .filter(|x| x.action == a)
                .map(|x| x.chord.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(of("debug/step-into"), ["ctrl-semicolon"]);
        assert_eq!(of("debug/other"), ["f11"]);
        assert!(of("-debug/step-into").is_empty());
    }

    #[test]
    fn when_is_weeps_key_and_a_removal_with_one_takes_only_its_own() {
        let k = Keymap::parse(
            r#"{"keymap": [
                {"key": "f11", "action": "step"},
                {"key": "f11", "action": "step", "weep.when": "  Editor   &&  !Terminal "},
                {"key": "f12", "action": "step", "weep.when": "Editor"},
                {"key": "f12", "action": "step"},
                {"key": "f11", "action": "-step", "weep.when": "Editor && !Terminal"},
                {"key": "f12", "action": "-step"},
                {"key": "f9", "action": "other", "weep.when": "   "},
                {"key": "f8", "action": "other", "when": "Editor"}
            ]}"#,
        )
        .unwrap()
        .with_source(Source::User);
        assert_eq!(k.bindings[1].when.as_deref(), Some("Editor && !Terminal"));
        assert_eq!(k.bindings[6].when, None, "a blank weep.when is none");
        assert_eq!(
            k.bindings[7].when, None,
            "VS Code's `when` is not WEEP's key"
        );
        let r = k.resolved(Platform::Linux);
        let got: Vec<(&str, Option<&str>, usize)> = r
            .iter()
            .map(|x| (x.chord.as_str(), x.when.as_deref(), x.index))
            .collect();
        // The f12 removal has no condition: the conditioned f12 stays.
        assert_eq!(
            got,
            [
                ("f11", None, 0),
                ("f12", Some("Editor"), 2),
                ("f9", None, 6),
                ("f8", None, 7)
            ],
            "{r:?}"
        );
        assert!(r.iter().all(|x| x.source == Source::User));
        let removals = k.removals(Platform::Linux);
        assert_eq!(removals.len(), 2);
        assert_eq!(removals[0].action, "step");
        assert_eq!(removals[0].when.as_deref(), Some("Editor && !Terminal"));
        assert_eq!(removals[1].index, 5);
    }

    #[test]
    fn sources_follow_the_layers_through_a_preset() {
        let base = Keymap::parse(r#"{"keymap": [{"key": "f1", "action": "a"}]}"#).unwrap();
        let preset = Keymap::parse(r#"{"keymap": [{"key": "f2", "action": "b"}]}"#)
            .unwrap()
            .with_source(Source::Preset);
        let own = Keymap::parse(r#"{"keymap": [{"key": "f3", "action": "weep/c"}]}"#)
            .unwrap()
            .with_source(Source::Weep);
        let user = Keymap::parse(r#"{"keymap": [{"key": "f4", "action": "a"}]}"#)
            .unwrap()
            .with_source(Source::User);
        let mut k = base;
        k.merge_preset(preset, Some(own), Platform::Linux);
        k.merge(user);
        let got: Vec<(String, Source, usize)> = k
            .resolved(Platform::Linux)
            .into_iter()
            .map(|r| (r.chord, r.source, r.index))
            .collect();
        assert_eq!(
            got,
            [
                ("f1".into(), Source::Default, 0),
                ("f2".into(), Source::Preset, 1),
                ("f3".into(), Source::Weep, 2),
                ("f4".into(), Source::User, 3),
            ]
        );
    }

    #[test]
    fn chords() {
        assert_eq!(
            chord_to_gpui_on("ctrl-shift-graveaccent", Platform::Windows).as_deref(),
            Some("ctrl-~")
        );
        assert_eq!(
            chord_to_gpui_on("ctrl-shift-graveaccent", Platform::Mac).as_deref(),
            Some("ctrl-shift-`")
        );
        assert_eq!(
            chord_to_gpui_on("ctrl-shift-a", Platform::Windows).as_deref(),
            Some("ctrl-shift-a")
        );
        assert_eq!(
            chord_to_gpui("ctrl-shift-leftbracket").as_deref(),
            Some("ctrl-shift-[")
        );
        assert_eq!(
            chord_to_gpui("cmd-alt-shift-digit7").as_deref(),
            Some("cmd-alt-shift-7")
        );
        assert_eq!(
            chord_to_gpui("shift-numpadenter").as_deref(),
            Some("shift-enter")
        );
        assert_eq!(chord_to_gpui("ctrl-period").as_deref(), Some("ctrl-."));
        assert_eq!(chord_to_gpui("f4").as_deref(), Some("f4"));
        assert_eq!(chord_to_gpui("ctrl-minus").as_deref(), Some("ctrl--"));
        assert_eq!(chord_to_gpui("mouse4"), None);
        assert_eq!(
            chord_to_gpui("ctrl-shift-g ctrl-shift-a").as_deref(),
            Some("ctrl-shift-g ctrl-shift-a")
        );
        assert_eq!(chord_to_gpui("ctrl-shift-g mouse4"), None);
        assert_eq!(chord_to_gpui(""), None);
    }

    /// An application's own chords for a preset go only where the preset
    /// leaves them free, and a base binding the preset moved goes.
    #[test]
    fn own_chords_go_where_the_preset_leaves_them_free() {
        let base = Keymap::parse(
            r#"{"keymap": [
                {"mac": "cmd-shift-e", "key": "ctrl-shift-e", "action": "previous-problem"},
                {"key": "f11", "action": "step-into"},
                {"key": "ctrl-shift-x", "action": "a"},
                {"win": "f3", "linux": "f3", "action": "next-occurrence"},
                {"key": "ctrl-return", "action": "new-line-below"}
            ]}"#,
        )
        .unwrap();
        let preset = Keymap::parse(
            r#"{"keymap": [
                {"key": "shift-f2", "action": "previous-problem"},
                {"key": "f7", "action": "step-into"},
                {"key": "ctrl-numpadenter", "action": "split-line"},
                {"mac": "cmd-g", "action": "next-occurrence"}
            ]}"#,
        )
        .unwrap();
        let own = Keymap::parse(
            r#"{"keymap": [
                {"mac": "cmd-shift-e", "key": "ctrl-shift-e", "action": "own/recent"},
                {"mac": "f3", "key": "f11", "action": "own/toggle"},
                {"mac": "cmd-shift-x", "key": "ctrl-shift-x", "action": "own/b"},
                {"key": "ctrl-return", "action": "own/c"},
                {"mac": "f3", "linux": "f3", "action": "own/d"},
                {"key": "f11", "action": "own/e"}
            ]}"#,
        )
        .unwrap();
        let on = |platform, chord: &str| -> Vec<String> {
            let mut keymap = base.clone();
            keymap.merge_preset(preset.clone(), Some(own.clone()), platform);
            keymap
                .resolved(platform)
                .into_iter()
                .filter(|r| r.chord == chord)
                .map(|r| r.action)
                .collect()
        };
        for p in [Platform::Linux, Platform::Windows] {
            // Moved by the preset: the chord is free and the stale binding goes.
            assert_eq!(on(p, "ctrl-shift-e"), ["own/recent"], "{p:?}");
            assert_eq!(on(p, "f11"), ["own/toggle"], "{p:?}");
            // Still the base's: left alone.
            assert_eq!(on(p, "ctrl-shift-x"), ["a"], "{p:?}");
            // Held by the preset under another spelling of the key.
            assert_eq!(on(p, "ctrl-return"), ["new-line-below"], "{p:?}");
        }
        // F3 is the base's next-occurrence on Linux, which the preset moves
        // only on macOS; on macOS F3 was free all along.
        assert_eq!(on(Platform::Linux, "f3"), ["next-occurrence"]);
        assert_eq!(on(Platform::Mac, "f3"), ["own/toggle"]);
        assert_eq!(on(Platform::Mac, "cmd-shift-e"), ["own/recent"]);
        // With no chords of its own the preset is merged as it is.
        let mut plain = base.clone();
        plain.merge_preset(preset.clone(), None, Platform::Linux);
        assert_eq!(plain.bindings.len(), 9);
    }

    #[test]
    fn parses_fleet_style_json_and_picks_the_platform() {
        let src = r#"{
          // Fleet allows comments
          "keymap": [
            { "mac": "cmd-w", "key": "ctrl-f4", "action": "close-tab" },
            { "win": "ctrl-w", "linux": "ctrl-w", "action": "close-tab" },
            { "mac": "cmd-l", "action": "terminal/clear" },
            { "key": "mouse4", "action": "back", },
          ],
        }"#;
        let km = Keymap::parse(src).unwrap();
        assert_eq!(km.bindings.len(), 4);
        let linux = km.resolved(Platform::Linux);
        assert_eq!(linux.len(), 2);
        assert_eq!(linux[0].keystroke, "ctrl-f4");
        assert_eq!(linux[1].keystroke, "ctrl-w");
        let mac = km.resolved(Platform::Mac);
        assert_eq!(
            mac.iter().map(|r| r.keystroke.as_str()).collect::<Vec<_>>(),
            ["cmd-w", "cmd-l"]
        );
    }
}
