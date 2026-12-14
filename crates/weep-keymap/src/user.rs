//! Edits to the user's keymap file, as the Keymap tab makes them: the file
//! is read as JSON (with the `//` comments and trailing commas Fleet's
//! files allow), its `keymap` array changed, and written back whole, every
//! other key and entry kept as it was. Text that does not parse is never
//! overwritten.

use crate::{same_chord, Platform};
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

/// `chord` added to `action`: a removal entry of it dropped, else an entry `{"key": chord, "action": action}`
/// at the end, unless the file binds it so already on `platform`.
pub fn add(text: Option<&str>, action: &str, chord: &str, platform: Platform) -> Result<String> {
    let mut map = read(text)?;
    let list = entries(&mut map)?;
    let unbound = format!("-{action}");
    let before = list.len();
    // The chord removed from the preset before: given back.
    list.retain(|e| {
        !(action_of(e) == Some(unbound.as_str())
            && chord_of(e, platform).is_some_and(|c| same_chord(c, chord, platform)))
    });
    if list.len() != before {
        return Ok(write(map));
    }
    let there = list.iter().any(|e| {
        action_of(e) == Some(action)
            && chord_of(e, platform).is_some_and(|c| same_chord(c, chord, platform))
    });
    if !there {
        list.push(json!({ "key": chord, "action": action }));
    }
    Ok(write(map))
}

/// The file's own entries binding `action` to `chord` on `platform`
/// taken out. True in the second value when there was one.
pub fn remove_own(
    text: Option<&str>,
    action: &str,
    chord: &str,
    platform: Platform,
) -> Result<(String, bool)> {
    let mut map = read(text)?;
    let list = entries(&mut map)?;
    let before = list.len();
    list.retain(|e| {
        !(action_of(e) == Some(action)
            && chord_of(e, platform).is_some_and(|c| same_chord(c, chord, platform)))
    });
    let removed = list.len() != before;
    Ok((write(map), removed))
}

/// A chord the keymap gives `action` (not the file) taken away from it:
/// Fleet's removal entry, `{"key": "f11", "action": "-debug/step-into"}`.
pub fn unbind(text: Option<&str>, action: &str, chord: &str) -> Result<String> {
    let mut map = read(text)?;
    entries(&mut map)?.push(json!({ "key": chord, "action": format!("-{action}") }));
    Ok(write(map))
}

/// `chord` of `action` replaced by `new` (Fleet's "Replace ... Shortcut"):
/// the old one removed as [`remove`] does, the new one added.
pub fn replace(
    text: Option<&str>,
    action: &str,
    chord: &str,
    new: &str,
    platform: Platform,
) -> Result<String> {
    let out = remove(text, action, chord, platform)?;
    add(Some(&out), action, new, platform)
}

/// `chord` taken from `action`: the file's own entry deleted when it has
/// one, else a removal entry written (Fleet's "Remove <chord>").
pub fn remove(text: Option<&str>, action: &str, chord: &str, platform: Platform) -> Result<String> {
    let (out, own) = remove_own(text, action, chord, platform)?;
    if own {
        Ok(out)
    } else {
        unbind(Some(&out), action, chord)
    }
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
        let out = add(Some(text), "close-tab", "ctrl-shift-w", L).unwrap();
        let k = Keymap::parse(&out).unwrap();
        assert_eq!(k.bindings.len(), 2);
        assert_eq!(k.bindings[1].action, "close-tab");
        assert_eq!(k.bindings[1].key.as_deref(), Some("ctrl-shift-w"));
        assert!(out.contains("\"meta\": 1"));
        // Again: no second entry (`shift-ctrl-w` is the same chord).
        let again = add(Some(&out), "close-tab", "shift-ctrl-w", L).unwrap();
        assert_eq!(Keymap::parse(&again).unwrap().bindings.len(), 2);
        // No file yet.
        let fresh = add(None, "copy", "ctrl-c", L).unwrap();
        assert_eq!(Keymap::parse(&fresh).unwrap().bindings.len(), 1);
    }

    #[test]
    fn removing_takes_out_only_the_files_own_chord() {
        let text = r#"{"keymap": [
            {"key": "ctrl-k", "action": "copy"},
            {"linux": "ctrl-j", "key": "ctrl-l", "action": "copy"},
            {"key": "ctrl-k", "action": "cut"}
        ]}"#;
        let (out, removed) = remove_own(Some(text), "copy", "ctrl-j", L).unwrap();
        assert!(removed);
        let k = Keymap::parse(&out).unwrap();
        assert_eq!(k.bindings.len(), 2);
        let (_, removed) = remove_own(Some(text), "copy", "ctrl-l", L).unwrap();
        assert!(!removed, "ctrl-l is the Mac's and Windows' chord there");
    }

    #[test]
    fn removing_a_presets_chord_writes_fleets_removal_and_adding_gives_it_back() {
        let preset = r#"{"keymap": [{"key": "f11", "action": "debug/step-into"},
            {"key": "ctrl-semicolon", "action": "debug/step-into"}]}"#;
        let user = remove(None, "debug/step-into", "f11", L).unwrap();
        assert!(user.contains("\"-debug/step-into\""), "{user}");
        let mut k = Keymap::parse(preset).unwrap();
        k.merge(Keymap::parse(&user).unwrap());
        let chords: Vec<String> = k.resolved(L).into_iter().map(|r| r.chord).collect();
        assert_eq!(chords, ["ctrl-semicolon"]);
        assert!(touches(Some(&user), "debug/step-into"));
        // Added again: the removal goes, nothing else is written.
        let back = add(Some(&user), "debug/step-into", "f11", L).unwrap();
        assert!(Keymap::parse(&back).unwrap().bindings.is_empty());
        // Replace: a removal and an addition.
        let r = replace(None, "debug/step-into", "f11", "ctrl-shift-alt-i", L).unwrap();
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
    fn text_that_does_not_parse_is_not_written() {
        assert!(add(Some("{ not json"), "copy", "ctrl-c", L).is_err());
        assert!(reset(Some("[1, 2]"), "copy").is_err());
    }
}
