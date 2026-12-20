//! M10: the workspace's own settings, `.weep/settings.json` in the
//! workspace's folder, read over Fleet's `.fleet/settings.json` where it has
//! none and written alone (`weep_folder`; the Settings tool's workspace
//! scope; the forms probe saw Fleet's "Edit in settings.json" there open
//! Fleet's file). A key the
//! workspace's file sets overrides the user's (WEEP's file over Fleet's) for
//! that workspace, for every key, as Fleet's scopes do; the rest of the
//! user's settings still apply. `toolchains` reads its own way
//! (`crate::toolchains`): per kind, not per key.

use crate::{parse_object, Settings};
use anyhow::{Context, Result};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use weep_folder::{FilePaths, Stamp};

/// The workspace's settings file in both its places: `.weep`'s, written,
/// and Fleet's, read while `.weep` has none.
pub fn paths(root: &Path) -> FilePaths {
    weep_folder::SETTINGS.at(root)
}

/// The workspace's settings file as WEEP writes it, `.weep/settings.json`.
pub fn file(root: &Path) -> PathBuf {
    weep_folder::SETTINGS.write_path(root)
}

/// The workspace file's keys; none when it has no file. One that cannot be
/// read as settings is an error naming it.
pub fn read(root: &Path) -> Result<Map<String, Value>> {
    let path = weep_folder::SETTINGS.read_path(root);
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_object(&text).with_context(|| path.display().to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

/// `weep.packs.recommended` in a workspace's own settings (`read`'s
/// keys): the ids of packs the workspace suggests. Said to the user, never
/// enabled by it (`docs/plugins.md`: only the user's own settings enable a
/// pack). Items that are not strings are left out.
pub fn weep_packs_recommended(layer: &Map<String, Value>) -> Vec<String> {
    match layer.get("weep.packs.recommended") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// When the workspace file last changed, in both places: a write to
/// either, or `.weep`'s appearing over Fleet's, changes it.
pub fn stamp(root: &Path) -> Stamp {
    paths(root).stamp()
}

impl Settings {
    /// These settings with a workspace's keys over them: each key the
    /// layer sets wins, the others stay. What WEEP's own file sets (the
    /// Global scope's modified marks) is unchanged.
    pub fn with_workspace(&self, layer: &Map<String, Value>) -> Settings {
        let mut out = self.clone();
        for (k, v) in layer {
            out.values.insert(k.clone(), v.clone());
        }
        out
    }

    /// WEEP's file over Fleet's, then the workspace's over both.
    pub fn load_for_workspace(paths: &crate::Paths, root: &Path) -> Settings {
        let user = Settings::load(paths);
        match read(root) {
            Ok(layer) => user.with_workspace(&layer),
            Err(e) => {
                eprintln!("weep: {e:#}; ignored");
                user
            }
        }
    }
}

/// `map` with `key` set to `value`, or taken out for `None`.
pub fn with_key(
    mut map: Map<String, Value>,
    key: &str,
    value: Option<Value>,
) -> Map<String, Value> {
    match value {
        Some(v) => {
            map.insert(key.to_string(), v);
        }
        None => {
            map.remove(key);
        }
    }
    map
}

/// Writes `key` into the workspace's file (`None` takes it out), keeping
/// its other keys: into `.weep/settings.json`, from what was read (Fleet's
/// file carried forward on the first write). Nothing changed writes
/// nothing. A missing file is created with its folder; a file left with no
/// key is removed, unless Fleet's would then show again, when it stays as
/// `{}`; one that cannot be read as settings is left alone and named in the
/// error.
pub fn set_key(root: &Path, key: &str, value: Option<Value>) -> Result<()> {
    let old = read(root)?;
    let map = with_key(old.clone(), key, value);
    if map == old {
        return Ok(());
    }
    write_or_remove(&paths(root), &map)
}

/// `map` written to the file's `.weep` place; an empty one removes the
/// file there, unless a fallback would show again.
pub(crate) fn write_or_remove(paths: &FilePaths, map: &Map<String, Value>) -> Result<()> {
    if map.is_empty() && !paths.has_fallback() {
        if paths.write.exists() {
            let path = &paths.write;
            std::fs::remove_file(path).with_context(|| path.display().to_string())?;
        }
        return Ok(());
    }
    write_map(&paths.write, map).map(drop)
}

/// Where the caret goes for `key` in a settings file's text: just inside
/// its value's brackets, or at the start of any other value.
pub fn key_offset(text: &str, key: &str) -> Option<usize> {
    let at = text.find(&format!("\"{key}\""))?;
    let colon = at + text[at..].find(':')?;
    let rest = &text[colon + 1..];
    let start = colon + 1 + (rest.len() - rest.trim_start().len());
    let inside = matches!(text[start..].chars().next(), Some('[' | '{'));
    Some(text[..start].chars().count() + usize::from(inside))
}

/// "Edit in settings.json" in the workspace scope: the workspace's file
/// in `.weep` (Fleet's copied there first where only Fleet's is, so the
/// editor never opens Fleet's to change), made to hold `key` (with `empty` as its value when it had none; the rest
/// kept), its path and the caret's char offset (`None` for no key, or for a
/// file that could not be read as settings and was left alone).
pub fn prepare_edit(root: &Path, key: Option<(&str, Value)>) -> Result<(PathBuf, Option<usize>)> {
    let paths = paths(root);
    let path = paths.write.clone();
    paths
        .carry_forward()
        .with_context(|| path.display().to_string())?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| path.display().to_string()),
    };
    let Some((key, empty)) = key else {
        if text.is_none() {
            write_map(&path, &Map::new())?;
        }
        return Ok((path, None));
    };
    let map = match &text {
        Some(text) => match parse_object(text) {
            Ok(map) => map,
            Err(_) => return Ok((path, None)),
        },
        None => Map::new(),
    };
    if map.contains_key(key) {
        let text = text.unwrap_or_default();
        return Ok((path, key_offset(&text, key)));
    }
    let text = write_map(&path, &with_key(map, key, Some(empty)))?;
    Ok((path, key_offset(&text, key)))
}

pub(crate) fn write_map(path: &Path, map: &Map<String, Value>) -> Result<String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    }
    let text = serde_json::to_string_pretty(&Value::Object(map.clone()))? + "\n";
    std::fs::write(path, &text).with_context(|| path.display().to_string())?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "weep-settings-workspace-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_workspace_key_overrides_the_users_for_any_key() {
        let user = Settings::parse(r#"{"autoSave": "OnFocus", "editor.tabSize": 2}"#).unwrap();
        let layer = json!({"autoSave": "Off", "editor.formatOnSave": true});
        let both = user.with_workspace(layer.as_object().unwrap());
        assert_eq!(both.str("autoSave"), Some("Off"));
        assert_eq!(both.usize("editor.tabSize"), Some(2));
        assert!(both.editor_format_on_save());
        // The Global scope's modified marks are the user's file's alone.
        assert!(!both.is_own("editor.formatOnSave"));
        assert!(both.is_own("autoSave"));
        assert_eq!(user.str("autoSave"), Some("OnFocus"));
    }

    #[test]
    fn keys_are_written_and_taken_out_keeping_the_rest() {
        let root = scratch("set");
        set_key(&root, "autoSave", None).unwrap();
        assert!(!file(&root).exists(), "nothing to write makes no file");
        set_key(&root, "autoSave", Some(json!("Off"))).unwrap();
        set_key(&root, "editor.formatOnSave", Some(json!(true))).unwrap();
        let map = read(&root).unwrap();
        assert_eq!(map.get("autoSave"), Some(&json!("Off")));
        assert_eq!(map.get("editor.formatOnSave"), Some(&json!(true)));
        set_key(&root, "autoSave", None).unwrap();
        assert_eq!(read(&root).unwrap().len(), 1);
        set_key(&root, "editor.formatOnSave", None).unwrap();
        assert!(!file(&root).exists(), "an emptied file goes");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_unreadable_file_is_left_alone() {
        let root = scratch("bad");
        std::fs::create_dir_all(root.join(".weep")).unwrap();
        std::fs::write(file(&root), "{ not json").unwrap();
        assert!(set_key(&root, "autoSave", Some(json!("Off"))).is_err());
        assert_eq!(std::fs::read_to_string(file(&root)).unwrap(), "{ not json");
        assert_eq!(
            prepare_edit(&root, Some(("files.exclude", json!([]))))
                .unwrap()
                .1,
            None
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_caret_goes_inside_the_value() {
        let text = "{\n  \"files.exclude\": [],\n  \"autoSave\": \"Off\"\n}\n";
        let list = key_offset(text, "files.exclude").unwrap();
        assert_eq!(text.chars().nth(list - 1), Some('['));
        let word = key_offset(text, "autoSave").unwrap();
        assert_eq!(text.chars().nth(word), Some('"'));
        assert_eq!(key_offset(text, "missing"), None);
    }

    #[test]
    fn edit_in_settings_json_adds_the_key_once() {
        let root = scratch("edit");
        let (path, at) = prepare_edit(&root, Some(("files.exclude", json!([])))).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.chars().nth(at.unwrap() - 1), Some('['));
        set_key(&root, "autoSave", Some(json!("Off"))).unwrap();
        let (_, again) = prepare_edit(&root, Some(("files.exclude", json!([])))).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.chars().nth(again.unwrap() - 1), Some('['));
        assert_eq!(read(&root).unwrap().len(), 2);
        let (_, none) = prepare_edit(&root, None).unwrap();
        assert_eq!(none, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_workspace_with_no_file_gets_an_empty_one_to_edit() {
        let root = scratch("empty");
        let (path, at) = prepare_edit(&root, None).unwrap();
        assert_eq!(at, None);
        assert_eq!(read(&root).unwrap().len(), 0);
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fleets_file_is_read_and_carried_forward_never_written() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let fleet = root.join(".fleet/settings.json");
        std::fs::create_dir_all(fleet.parent().unwrap()).unwrap();
        let text = "{\"autoSave\": \"Off\", \"editor.tabSize\": 2}";
        std::fs::write(&fleet, text).unwrap();
        assert_eq!(read(root).unwrap().get("autoSave"), Some(&json!("Off")));
        // Taking out a key Fleet's file lacks changes nothing, writes nothing.
        set_key(root, "files.exclude", None).unwrap();
        assert!(!root.join(".weep").exists());
        // A write goes to `.weep`, with what Fleet's file had.
        set_key(root, "autoSave", Some(json!("OnFocus"))).unwrap();
        assert_eq!(std::fs::read_to_string(&fleet).unwrap(), text);
        let map = read(root).unwrap();
        assert_eq!(map.get("autoSave"), Some(&json!("OnFocus")));
        assert_eq!(map.get("editor.tabSize"), Some(&json!(2)));
        assert!(file(root).exists());
        // Emptied, `.weep`'s stays as `{}`: Fleet's keys do not come back.
        set_key(root, "autoSave", None).unwrap();
        set_key(root, "editor.tabSize", None).unwrap();
        assert_eq!(std::fs::read_to_string(file(root)).unwrap(), "{}\n");
        assert!(read(root).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(&fleet).unwrap(), text);
    }

    #[test]
    fn edit_in_settings_json_opens_weeps_copy_of_fleets_file() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let fleet = root.join(".fleet/settings.json");
        std::fs::create_dir_all(fleet.parent().unwrap()).unwrap();
        let text = "{\n  // Fleet's comment\n  \"autoSave\": \"Off\"\n}\n";
        std::fs::write(&fleet, text).unwrap();
        let (path, at) = prepare_edit(root, None).unwrap();
        assert_eq!(path, root.join(".weep/settings.json"));
        assert_eq!(at, None);
        // Copied whole, the comment kept.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(std::fs::read_to_string(&fleet).unwrap(), text);
        assert!(stamp(root)[0].is_some() && stamp(root)[1].is_some());
    }
}
