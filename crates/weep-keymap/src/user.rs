//! Edits to the user's keymap file, as the Keymap tab makes them: the file
//! is read as JSON (with the `//` comments and trailing commas Fleet's
//! files allow), its `keymap` array changed, and written back whole, every
//! other key and entry kept as it was. Text that does not parse is never
//! overwritten.

use crate::{normalize_when, same_chord, Platform};
use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};

/// The file's JSON, or an empty keymap for no file.
fn read(text: Option<&str>) -> Result<Map<String, Value>> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Ok(Map::new());
    };
    let value: Value =
        serde_json::from_str(&crate::strip_json5(text)).context("the keymap file's JSON")?;
    match value {
        Value::Object(map) => Ok(map),
        _ => bail!("the keymap file is not a JSON object"),
    }
}

fn entries(map: &mut Map<String, Value>) -> Result<&mut Vec<Value>> {
    let keymap = map
        .entry("keymap")
        .or_insert_with(|| Value::Array(Vec::new()));
    match keymap {
        Value::Array(a) => Ok(a),
        _ => bail!("the keymap file's \"keymap\" is not an array"),
    }
}

/// Two-space indent and no newline at the end, as Fleet writes it.
fn write(map: Map<String, Value>) -> String {
    serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default()
}

/// The chord an entry gives on `platform`, as [`crate::Binding`] reads it.
fn chord_of(entry: &Value, platform: Platform) -> Option<&str> {
    let specific = match platform {
        Platform::Linux => "linux",
        Platform::Mac => "mac",
        Platform::Windows => "win",
    };
    entry
        .get(specific)
        .or_else(|| entry.get("key"))
        .and_then(Value::as_str)
}

fn action_of(entry: &Value) -> Option<&str> {
    entry.get("action").and_then(Value::as_str)
}

/// The entry's `weep.when`, normalised as [`crate::Binding`] reads it.
fn when_of(entry: &Value) -> Option<String> {
    entry
        .get(WHEN)
        .and_then(Value::as_str)
        .and_then(normalize_when)
}

/// WEEP's key for an entry's condition (`crate::Binding::when`).
pub const WHEN: &str = "weep.when";

/// `when` as the file compares and writes it.
fn norm(when: Option<&str>) -> Option<String> {
    when.and_then(normalize_when)
}

/// Whether `entry` is `action` on `chord` on `platform` under `when`.
fn is(entry: &Value, action: &str, chord: &str, when: &Option<String>, platform: Platform) -> bool {
    action_of(entry) == Some(action)
        && chord_of(entry, platform).is_some_and(|c| same_chord(c, chord, platform))
        && when_of(entry) == *when
}

/// A new entry: `{"key": chord, "action": action}`, with its `weep.when`.
fn entry(chord: &str, action: &str, when: &Option<String>) -> Value {
    let mut e = json!({ "key": chord, "action": action });
    if let Some(w) = when {
        e[WHEN] = Value::String(w.clone());
    }
    e
}

/// `chord` added to `action` under `when` (none: where the app's table
/// binds it): a removal entry of it with the same `weep.when` dropped, else
/// an entry `{"key": chord, "action": action}` at the end, unless the file
/// binds it so already on `platform`.
pub fn add(
    text: Option<&str>,
    action: &str,
    chord: &str,
    when: Option<&str>,
    platform: Platform,
) -> Result<String> {
    let when = norm(when);
    let mut map = read(text)?;
    let list = entries(&mut map)?;
    let unbound = format!("-{action}");
    let before = list.len();
    // The chord removed from the preset before: given back.
    list.retain(|e| !is(e, &unbound, chord, &when, platform));
    if list.len() != before {
        return Ok(write(map));
    }
    if !list.iter().any(|e| is(e, action, chord, &when, platform)) {
        list.push(entry(chord, action, &when));
    }
    Ok(write(map))
}

/// The file's own entries binding `action` to `chord` under `when` on
/// `platform` taken out. True in the second value when there was one.
pub fn remove_own(
    text: Option<&str>,
    action: &str,
    chord: &str,
    when: Option<&str>,
    platform: Platform,
) -> Result<(String, bool)> {
    let when = norm(when);
    let mut map = read(text)?;
    let list = entries(&mut map)?;
    let before = list.len();
    list.retain(|e| !is(e, action, chord, &when, platform));
    let removed = list.len() != before;
    Ok((write(map), removed))
}

/// A chord the keymap gives `action` (not the file) taken away from it:
/// Fleet's removal entry, `{"key": "f11", "action": "-debug/step-into"}`,
/// with the binding's `weep.when` when it has one.
pub fn unbind(text: Option<&str>, action: &str, chord: &str, when: Option<&str>) -> Result<String> {
    let mut map = read(text)?;
    entries(&mut map)?.push(entry(chord, &format!("-{action}"), &norm(when)));
    Ok(write(map))
}

/// `chord` of `action` (under `when`) replaced by `new` (Fleet's "Replace
/// ... Shortcut"): the old one removed as [`remove`] does, the new one
/// added under the same `weep.when`.
pub fn replace(
    text: Option<&str>,
    action: &str,
    chord: &str,
    new: &str,
    when: Option<&str>,
    platform: Platform,
) -> Result<String> {
    let out = remove(text, action, chord, when, platform)?;
    add(Some(&out), action, new, when, platform)
}

/// `chord` taken from `action` (its binding under `when`): the file's own
/// entry deleted when it has one, else a removal entry written (Fleet's
/// "Remove <chord>").
pub fn remove(
    text: Option<&str>,
    action: &str,
    chord: &str,
    when: Option<&str>,
    platform: Platform,
) -> Result<String> {
    let (out, own) = remove_own(text, action, chord, when, platform)?;
    if own {
        Ok(out)
    } else {
        unbind(Some(&out), action, chord, when)
    }
}

/// The binding of `action` to `chord` under `old` heard under `new`
/// instead ("Change When Expression"; none: where the app's table binds
/// it). The file's own entry has its `weep.when` set or taken out, its
/// other keys kept; a binding of the preset or the defaults is removed and
/// added again under `new`.
pub fn set_when(
    text: Option<&str>,
    action: &str,
    chord: &str,
    old: Option<&str>,
    new: Option<&str>,
    platform: Platform,
) -> Result<String> {
    let (old, new) = (norm(old), norm(new));
    let mut map = read(text)?;
    if old == new {
        return Ok(write(map));
    }
    let list = entries(&mut map)?;
    if let Some(e) = list
        .iter_mut()
        .find(|e| is(e, action, chord, &old, platform))
    {
        let obj = e
            .as_object_mut()
            .expect("an entry `is` matched is an object");
        match &new {
            Some(w) => {
                obj.insert(WHEN.to_string(), Value::String(w.clone()));
            }
            None => {
                obj.remove(WHEN);
            }
        }
        return Ok(write(map));
    }
    // Not the file's own: the old binding removed, and the chord bound under
    // `new` whatever lies beneath (a removal of it under `new` dropped too,
    // which by itself would bind nothing the layers below lack).
    list.push(entry(chord, &format!("-{action}"), &old));
    let unbound = format!("-{action}");
    list.retain(|e| !is(e, &unbound, chord, &new, platform));
    if !list.iter().any(|e| is(e, action, chord, &new, platform)) {
        list.push(entry(chord, action, &new));
    }
    Ok(write(map))
}

/// "Restore All Defaults...": the file holds no binding of its own.
pub fn restore_all(text: Option<&str>) -> Result<String> {
    let mut map = read(text)?;
    entries(&mut map)?.clear();
    Ok(write(map))
}

/// Every entry of the file for `action`, its removals too, taken out
/// ("Reset Shortcuts"): its chords are the keymap's own again.
pub fn reset(text: Option<&str>, action: &str) -> Result<String> {
    let mut map = read(text)?;
    let unbound = format!("-{action}");
    entries(&mut map)?
        .retain(|e| action_of(e) != Some(action) && action_of(e) != Some(unbound.as_str()));
    Ok(write(map))
}

/// Whether the file has an entry for `action` or a removal of one of its
/// chords: "Reset Shortcuts" is enabled.
pub fn touches(text: Option<&str>, action: &str) -> bool {
    let Ok(mut map) = read(text) else {
        return false;
    };
    let unbound = format!("-{action}");
    entries(&mut map).is_ok_and(|l| {
        l.iter()
            .any(|e| action_of(e) == Some(action) || action_of(e) == Some(unbound.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keymap;

    const L: Platform = Platform::Linux;

    #[test]
    fn adding_appends_an_entry_once_and_keeps_the_rest() {
        let text = "{\n  // mine\n  \"meta\": 1,\n  \"keymap\": [\n    {\"key\": \"ctrl-k\", \"action\": \"copy\"},\n  ]\n}\n";
        let out = add(Some(text), "close-tab", "ctrl-shift-w", None, L).unwrap();
        let k = Keymap::parse(&out).unwrap();
        assert_eq!(k.bindings.len(), 2);
        assert_eq!(k.bindings[1].action, "close-tab");
        assert_eq!(k.bindings[1].key.as_deref(), Some("ctrl-shift-w"));
        assert!(out.contains("\"meta\": 1"));
        // Again: no second entry (`shift-ctrl-w` is the same chord).
        let again = add(Some(&out), "close-tab", "shift-ctrl-w", None, L).unwrap();
        assert_eq!(Keymap::parse(&again).unwrap().bindings.len(), 2);
        // No file yet.
        let fresh = add(None, "copy", "ctrl-c", None, L).unwrap();
        assert_eq!(Keymap::parse(&fresh).unwrap().bindings.len(), 1);
    }

    #[test]
    fn removing_takes_out_only_the_files_own_chord() {
        let text = r#"{"keymap": [
            {"key": "ctrl-k", "action": "copy"},
            {"linux": "ctrl-j", "key": "ctrl-l", "action": "copy"},
            {"key": "ctrl-k", "action": "cut"}
        ]}"#;
        let (out, removed) = remove_own(Some(text), "copy", "ctrl-j", None, L).unwrap();
        assert!(removed);
        let k = Keymap::parse(&out).unwrap();
        assert_eq!(k.bindings.len(), 2);
        let (_, removed) = remove_own(Some(text), "copy", "ctrl-l", None, L).unwrap();
        assert!(!removed, "ctrl-l is the Mac's and Windows' chord there");
    }

    #[test]
    fn removing_a_presets_chord_writes_fleets_removal_and_adding_gives_it_back() {
        let preset = r#"{"keymap": [{"key": "f11", "action": "debug/step-into"},
            {"key": "ctrl-semicolon", "action": "debug/step-into"}]}"#;
        let user = remove(None, "debug/step-into", "f11", None, L).unwrap();
        assert!(user.contains("\"-debug/step-into\""), "{user}");
        let mut k = Keymap::parse(preset).unwrap();
        k.merge(Keymap::parse(&user).unwrap());
        let chords: Vec<String> = k.resolved(L).into_iter().map(|r| r.chord).collect();
        assert_eq!(chords, ["ctrl-semicolon"]);
        assert!(touches(Some(&user), "debug/step-into"));
        // Added again: the removal goes, nothing else is written.
        let back = add(Some(&user), "debug/step-into", "f11", None, L).unwrap();
        assert!(Keymap::parse(&back).unwrap().bindings.is_empty());
        // Replace: a removal and an addition.
        let r = replace(None, "debug/step-into", "f11", "ctrl-shift-alt-i", None, L).unwrap();
        let b = Keymap::parse(&r).unwrap().bindings;
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].action, "-debug/step-into");
        assert_eq!(b[1].key.as_deref(), Some("ctrl-shift-alt-i"));
        assert!(!reset(Some(&r), "debug/step-into")
            .unwrap()
            .contains("step-into"));
        assert!(Keymap::parse(&restore_all(Some(&r)).unwrap())
            .unwrap()
            .bindings
            .is_empty());
    }

    #[test]
    fn reset_takes_out_every_entry_of_the_action() {
        let text = r#"{"keymap": [
            {"key": "ctrl-k", "action": "copy"},
            {"key": "ctrl-j", "action": "copy"},
            {"key": "ctrl-k", "action": "cut"}
        ]}"#;
        assert!(touches(Some(text), "copy"));
        let out = reset(Some(text), "copy").unwrap();
        assert!(!touches(Some(&out), "copy"));
        assert!(touches(Some(&out), "cut"));
    }

    #[test]
    fn a_when_on_the_files_own_entry_is_set_in_place() {
        let text = r#"{"keymap": [{"linux": "ctrl-j", "key": "ctrl-l", "action": "copy"}]}"#;
        let out = set_when(Some(text), "copy", "ctrl-j", None, Some(" Editor  "), L).unwrap();
        let b = Keymap::parse(&out).unwrap().bindings;
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].when.as_deref(), Some("Editor"));
        assert_eq!(b[0].linux.as_deref(), Some("ctrl-j"), "the other keys kept");
        // Taken out again.
        let back = set_when(Some(&out), "copy", "ctrl-j", Some("Editor"), Some(""), L).unwrap();
        assert!(!back.contains(WHEN), "{back}");
        // The same condition: nothing changes.
        assert_eq!(
            set_when(
                Some(&out),
                "copy",
                "ctrl-j",
                Some("Editor"),
                Some("Editor"),
                L
            )
            .unwrap(),
            out
        );
    }

    #[test]
    fn a_when_on_a_presets_binding_removes_and_adds_it() {
        let preset = r#"{"keymap": [{"key": "f11", "action": "step"},
            {"key": "f11", "action": "other"}]}"#;
        let user = set_when(None, "step", "f11", None, Some("Editor"), L).unwrap();
        let mut k = Keymap::parse(preset).unwrap();
        k.merge(Keymap::parse(&user).unwrap());
        let r: Vec<(String, Option<String>)> = k
            .resolved(L)
            .into_iter()
            .map(|r| (r.action, r.when))
            .collect();
        assert_eq!(
            r,
            [
                ("other".to_string(), None),
                ("step".to_string(), Some("Editor".to_string()))
            ]
        );
        // Removing the conditioned binding takes only the file's entry.
        let gone = remove(Some(&user), "step", "f11", Some("Editor"), L).unwrap();
        let b = Keymap::parse(&gone).unwrap().bindings;
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].action, "-step");
        // Removing a preset binding under a condition writes the condition.
        let un = remove(None, "step", "f11", Some("Editor"), L).unwrap();
        assert_eq!(
            Keymap::parse(&un).unwrap().bindings[0].when.as_deref(),
            Some("Editor")
        );
        // Adding the conditioned removal back drops it.
        let again = add(Some(&un), "step", "f11", Some("Editor"), L).unwrap();
        assert!(Keymap::parse(&again).unwrap().bindings.is_empty());
        // Replacing keeps the condition.
        let r = replace(Some(&user), "step", "f11", "f12", Some("Editor"), L).unwrap();
        let b = Keymap::parse(&r).unwrap().bindings;
        assert_eq!(b.last().unwrap().key.as_deref(), Some("f12"));
        assert_eq!(b.last().unwrap().when.as_deref(), Some("Editor"));
    }

    #[test]
    fn removing_a_presets_chord_leaves_the_users_conditioned_one() {
        let preset = r#"{"keymap": [{"key": "f11", "action": "step"}]}"#;
        let own = r#"{"keymap": [{"key": "f11", "action": "step", "weep.when": "Terminal"}]}"#;
        let resolved = |user: &str| {
            let mut k = Keymap::parse(preset).unwrap();
            k.merge(Keymap::parse(user).unwrap());
            k.resolved(L)
                .into_iter()
                .map(|r| (r.chord, r.when))
                .collect::<Vec<_>>()
        };
        let t = Some("Terminal".to_string());
        let removed = remove(Some(own), "step", "f11", None, L).unwrap();
        assert_eq!(resolved(&removed), [("f11".to_string(), t.clone())]);
        let changed = set_when(Some(own), "step", "f11", None, Some("Editor"), L).unwrap();
        assert_eq!(
            resolved(&changed),
            [
                ("f11".to_string(), t.clone()),
                ("f11".to_string(), Some("Editor".to_string()))
            ]
        );
        let replaced = replace(Some(own), "step", "f11", "f12", None, L).unwrap();
        assert_eq!(
            resolved(&replaced),
            [("f11".to_string(), t), ("f12".to_string(), None)]
        );
    }

    #[test]
    fn a_when_set_over_a_conditioned_removal_still_binds() {
        let preset = r#"{"keymap": [{"key": "f11", "action": "step"}]}"#;
        let user = remove(None, "step", "f11", Some("Editor"), L).unwrap();
        let out = set_when(Some(&user), "step", "f11", None, Some("Editor"), L).unwrap();
        let mut k = Keymap::parse(preset).unwrap();
        k.merge(Keymap::parse(&out).unwrap());
        let r: Vec<Option<String>> = k.resolved(L).into_iter().map(|r| r.when).collect();
        assert_eq!(r, [Some("Editor".to_string())]);
    }

    #[test]
    fn text_that_does_not_parse_is_not_written() {
        assert!(add(Some("{ not json"), "copy", "ctrl-c", None, L).is_err());
        assert!(reset(Some("[1, 2]"), "copy").is_err());
    }
}
