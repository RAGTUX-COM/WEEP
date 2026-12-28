//! Fleet's `lsp.clangd.compilation.databases`: "List of paths to
//! compile_commands.json files that should be used to configure clangd"
//! (`tools/fleet-probe/out/documentation.yaml.md`, the clangd plugin's).
//! What a relative path is read against Fleet does not say: here the
//! workspace's root.
//!
//! clangd reads one folder's `compile_commands.json`
//! (`--compile-commands-dir`). One file of that name is handed to it as
//! its folder; several, or one of another name, are first joined into one
//! file in a folder of WEEP's cache ([`merge`]). Where two list the same
//! source, clangd takes the first, so the list's order decides.
//!
//! A compilation database is data clangd parses: it names compilers, but
//! clangd runs none unless the user's own `--query-driver` allows it. So a
//! workspace's settings may set the key, for files inside the workspace
//! alone ([`chosen`]): a cloned repository does not make WEEP read a file
//! elsewhere on the machine or on a network share.

use serde_json::{Map, Value};
use std::path::{Component, Path, PathBuf};

/// Fleet's key.
pub const KEY: &str = "lsp.clangd.compilation.databases";

/// The name clangd looks for.
pub const FILE: &str = "compile_commands.json";

fn listed(settings: &Map<String, Value>) -> Option<Vec<&str>> {
    let list = settings.get(KEY)?.as_array()?;
    // One entry that is no path makes the list unreadable, as with the
    // server's arguments.
    list.iter().map(Value::as_str).collect()
}

/// `path` with its `.` and `..` resolved by name.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The files the key names for the workspace at `root`, in order, each
/// once: `effective` is the workspace's settings over the user's, `user`
/// the user's alone. A list the user did not write gives only files inside
/// the workspace. Reads nothing.
pub fn chosen(
    user: &Map<String, Value>,
    effective: &Map<String, Value>,
    root: &Path,
) -> Vec<PathBuf> {
    let Some(list) = listed(effective) else {
        return Vec::new();
    };
    let users_own = listed(user).as_ref() == Some(&list);
    let root = plain(root);
    let mut out: Vec<PathBuf> = Vec::new();
    for path in list.into_iter().filter(|p| !p.trim().is_empty()) {
        let path = plain(&root.join(path));
        if (users_own || path.starts_with(&root)) && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// What clangd needs of the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Need {
    /// None of them is there: clangd goes on as without the key.
    Nothing,
    /// The folder of the one file.
    Folder(PathBuf),
    /// These joined ([`merge`]).
    Merge(Vec<PathBuf>),
}

/// What clangd needs of `files`, those not there left out. Looks at the
/// disk, reads no file.
pub fn need(files: &[PathBuf]) -> Need {
    let there: Vec<PathBuf> = files.iter().filter(|f| f.is_file()).cloned().collect();
    match there.as_slice() {
        [] => Need::Nothing,
        [one] if one.file_name().is_some_and(|n| n == FILE) => match one.parent() {
            Some(folder) => Need::Folder(folder.to_path_buf()),
            None => Need::Nothing,
        },
        _ => Need::Merge(there),
    }
}

/// The folder in WEEP's cache the joined database of the workspace part at
/// `root` goes to.
pub fn merged_folder(cache: &Path, root: &Path) -> PathBuf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    cache
        .join("compile-commands")
        .join(format!("{:016x}", hasher.finish()))
}

/// Joins `files` into `into`'s `compile_commands.json`, in order, each
/// entry's `directory` made absolute against its own file's folder.
/// Blocking: a large project's file is large.
pub fn merge(files: &[PathBuf], into: &Path) -> Result<(), String> {
    let mut entries: Vec<Value> = Vec::new();
    for file in files {
        let said = |e: &dyn std::fmt::Display| format!("{}: {e}", file.display());
        let text = std::fs::read(file).map_err(|e| said(&e))?;
        let list: Vec<Value> = serde_json::from_slice(&text).map_err(|e| said(&e))?;
        let folder = file.parent().unwrap_or(Path::new(""));
        for mut entry in list {
            if let Some(object) = entry.as_object_mut() {
                let directory = object
                    .get("directory")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !Path::new(directory).is_absolute() {
                    let directory = plain(&folder.join(directory)).display().to_string();
                    object.insert("directory".into(), Value::String(directory));
                }
                entries.push(entry);
            }
        }
    }
    let text = serde_json::to_vec(&entries).map_err(|e| e.to_string())?;
    let target = into.join(FILE);
    let said = |e: std::io::Error| format!("{}: {e}", target.display());
    std::fs::create_dir_all(into).map_err(said)?;
    // Whole or not at all: another window's clangd may be reading it.
    let part = into.join(format!("{FILE}.{}", std::process::id()));
    std::fs::write(&part, text).map_err(said)?;
    std::fs::rename(&part, &target).map_err(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(value: Value) -> Map<String, Value> {
        Map::from_iter([(KEY.to_string(), value)])
    }

    #[test]
    fn a_workspaces_own_list_stays_inside_it() {
        let root = std::env::temp_dir().join("w");
        let elsewhere = std::env::temp_dir().join("other").join(FILE);
        let list = settings(json!([
            "out/a/compile_commands.json",
            "./out/a/compile_commands.json",
            elsewhere.display().to_string(),
            "../other/compile_commands.json",
            "sub/../../other/compile_commands.json",
            ""
        ]));
        let inside = root.join("out/a").join(FILE);
        // From a cloned repository: only what is inside.
        assert_eq!(
            chosen(&Map::new(), &list, &root),
            std::slice::from_ref(&inside)
        );
        let mine = settings(json!(["b/compile_commands.json"]));
        assert_eq!(chosen(&mine, &list, &root), std::slice::from_ref(&inside));
        // The user's own: anywhere, each once.
        assert_eq!(chosen(&list, &list, &root), [inside, elsewhere]);
        // Not a list of paths, or not set.
        for value in [json!("a.json"), json!([1]), json!(["a", 1]), json!(null)] {
            let s = settings(value);
            assert!(chosen(&s, &s, &root).is_empty());
        }
        assert!(chosen(&mine, &Map::new(), &root).is_empty());
    }

    #[test]
    fn one_file_is_its_folder_and_several_are_joined() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = |name: &str, text: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            path
        };
        let absolute = root.join("a").display().to_string();
        let a = file(
            "a/compile_commands.json",
            &json!([{"directory": absolute, "file": "x.c", "command": "cc x.c"}]).to_string(),
        );
        let b = file(
            "b/debug.json",
            r#"[{"directory": "obj", "file": "y.c", "arguments": ["cc", "y.c"]}, 3]"#,
        );
        let gone = root.join("c").join(FILE);
        assert_eq!(need(&[]), Need::Nothing);
        assert_eq!(need(std::slice::from_ref(&gone)), Need::Nothing);
        assert_eq!(
            need(&[gone.clone(), a.clone()]),
            Need::Folder(root.join("a"))
        );
        // A file of another name is one clangd would not find in its folder.
        assert_eq!(need(std::slice::from_ref(&b)), Need::Merge(vec![b.clone()]));
        let both = vec![a.clone(), b.clone()];
        assert_eq!(need(&[a, gone, b]), Need::Merge(both.clone()));

        let into = merged_folder(&root.join("cache"), root);
        assert_ne!(into, merged_folder(&root.join("cache"), &root.join("a")));
        merge(&both, &into).unwrap();
        let text = std::fs::read_to_string(into.join(FILE)).unwrap();
        let v: Vec<Value> = serde_json::from_str(&text).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0]["directory"], absolute);
        assert_eq!(
            v[1]["directory"],
            root.join("b").join("obj").display().to_string()
        );
        // Joined again over the last one; a broken file is named.
        merge(&both, &into).unwrap();
        assert_eq!(std::fs::read_dir(&into).unwrap().count(), 1);
        let bad = file("bad.json", "{");
        let e = merge(std::slice::from_ref(&bad), &into).unwrap_err();
        assert!(e.contains("bad.json"), "{e}");
    }
}
