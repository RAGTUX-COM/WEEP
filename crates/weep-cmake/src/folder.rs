//! Where a CMake project is built: a decision WEEP makes by reading files,
//! never by running CMake (`docs/c-cpp.md`, "The build folder").
//!
//! 1. Where the source folder has presets (`CMakePresets.json`,
//!    `CMakeUserPresets.json`), the chosen configure preset's `binaryDir`,
//!    else the first visible preset's.
//! 2. Else a folder already configured for this source folder: one at
//!    most three levels below it whose `CMakeCache.txt` names it as
//!    `CMAKE_HOME_DIRECTORY`; `build` first, then the most recently
//!    configured.
//! 3. Else WEEP's own: `build` beside the top `CMakeLists.txt` (where
//!    `cmake -B build` puts it, VS Code's CMake Tools does too, and clangd
//!    looks for `compile_commands.json` by itself), or `build-weep` where
//!    a `build` folder exists that is not a CMake build folder.
//!
//! The top source folder of a file is the outermost folder between the
//! workspace's root and the file that holds a `CMakeLists.txt`.

use crate::presets::Presets;
use std::path::{Path, PathBuf};

/// WEEP's own build folder's name, and the one it takes where a `build`
/// folder holds something else.
pub const OWN: &str = "build";
pub const OWN_ELSE: &str = "build-weep";

/// The file that makes a folder a CMake project's.
pub const MANIFEST: &str = "CMakeLists.txt";

/// Where a build folder came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A configure preset's `binaryDir`.
    Preset(String),
    /// A folder found configured for the source folder.
    Configured,
    /// WEEP's own choice.
    Own,
}

/// A project's build folder and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildDir {
    pub path: PathBuf,
    pub origin: Origin,
}

impl BuildDir {
    /// The configure preset WEEP configures with, if any.
    pub fn preset(&self) -> Option<&str> {
        match &self.origin {
            Origin::Preset(p) => Some(p),
            _ => None,
        }
    }
}

/// The top source folder of `file` in the workspace at `root`: the
/// outermost folder from `root` down to the file's own that holds a
/// `CMakeLists.txt`. `None` where none does, or the file is outside
/// `root`.
pub fn top_source(root: &Path, file: &Path) -> Option<PathBuf> {
    let rel = file.strip_prefix(root).ok()?;
    let mut dir = root.to_path_buf();
    if dir.join(MANIFEST).is_file() {
        return Some(dir);
    }
    let mut parts: Vec<_> = rel.components().collect();
    // A file's own name is no folder (a folder is asked whole).
    if file.is_file() || file.extension().is_some() {
        parts.pop();
    }
    for part in parts {
        dir.push(part);
        if dir.join(MANIFEST).is_file() {
            return Some(dir);
        }
    }
    None
}

/// Whether `build`'s `CMakeCache.txt` was made for the source folder
/// `source`.
pub fn configured_for(build: &Path, source: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(build.join("CMakeCache.txt")) else {
        return false;
    };
    let home = text.lines().find_map(|l| {
        l.strip_prefix("CMAKE_HOME_DIRECTORY:INTERNAL=")
            .map(|v| PathBuf::from(v.trim()))
    });
    home.is_some_and(|home| same_dir(&home, source))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// How deep below a source folder a configured build folder is looked
/// for (`out/build/<preset>`, Visual Studio's habit, is three), and how
/// many folders are looked at in all (estimates).
const DEPTH: usize = 3;
const LOOKED_AT: usize = 2000;

/// The folders up to [`DEPTH`] levels below `source` configured for it,
/// `build` first, then by their cache's age, newest first.
pub fn configured(source: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(bool, std::time::SystemTime, PathBuf)> = Vec::new();
    let mut look = |dir: &Path| {
        if configured_for(dir, source) {
            let time = std::fs::metadata(dir.join("CMakeCache.txt"))
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            found.push((
                dir.file_name().is_some_and(|n| n == OWN),
                time,
                dir.to_path_buf(),
            ));
        }
    };
    // Breadth first, a bounded number of folders: a source tree may be
    // wide, and a build folder sits near the top.
    let mut level = vec![source.to_path_buf()];
    let mut visited = 0;
    for _ in 0..DEPTH {
        let mut next = Vec::new();
        for dir in &level {
            for child in subfolders(dir) {
                visited += 1;
                if visited > LOOKED_AT {
                    break;
                }
                look(&child);
                next.push(child);
            }
        }
        level = next;
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    found.into_iter().map(|(_, _, p)| p).collect()
}

/// A folder's subfolders, but hidden ones (version control's),
/// `node_modules` and a coverage run's instrumented build.
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.')
                && name != "node_modules"
                // WEEP's own, of a coverage run.
                && !crate::cover::is_folder(Path::new(&*name))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// WEEP's own build folder for `source` ([`OWN`], else [`OWN_ELSE`]).
pub fn own(source: &Path) -> PathBuf {
    let build = source.join(OWN);
    let free = match std::fs::read_dir(&build) {
        Err(_) => true,
        Ok(mut entries) => entries.next().is_none() || configured_for(&build, source),
    };
    if free {
        build
    } else {
        source.join(OWN_ELSE)
    }
}

/// The build folder of the project in `source`, with the configure preset
/// `chosen` where it names a visible one.
pub fn decide(source: &Path, presets: &Presets, chosen: Option<&str>) -> BuildDir {
    let visible = presets.visible_configure(source);
    let preset = chosen
        .and_then(|c| visible.iter().find(|p| p.name == c))
        .or_else(|| visible.first());
    if let Some(p) = preset {
        if let Some(path) = presets.binary_dir(&p.name, source) {
            return BuildDir {
                path,
                origin: Origin::Preset(p.name.clone()),
            };
        }
    }
    if let Some(path) = configured(source).into_iter().next() {
        return BuildDir {
            path,
            origin: Origin::Configured,
        };
    }
    BuildDir {
        path: own(source),
        origin: Origin::Own,
    }
}

/// [`decide`] with the presets read from the folder (an unreadable presets
/// file counts as none).
pub fn decide_at(source: &Path, chosen: Option<&str>) -> BuildDir {
    let presets = Presets::read(source).unwrap_or_default();
    decide(source, &presets, chosen)
}

/// The folder clangd is to be told of for the project in `source`: its
/// build folder when that holds a `compile_commands.json` clangd would
/// not find by itself (clangd looks in each folder above a file and in
/// its `build` child). `None` where clangd finds it, or there is none.
pub fn compile_commands_dir(source: &Path) -> Option<PathBuf> {
    let build = decide_at(source, None).path;
    if !build.join("compile_commands.json").is_file() {
        return None;
    }
    let found_by_clangd = source.join("compile_commands.json").is_file()
        || same_dir(&build, &source.join(OWN))
        || same_dir(&build, source);
    (!found_by_clangd).then_some(build)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache_for(build: &Path, source: &Path) {
        std::fs::create_dir_all(build).unwrap();
        std::fs::write(
            build.join("CMakeCache.txt"),
            format!(
                "# This is the CMakeCache file.\nCMAKE_BUILD_TYPE:STRING=Debug\nCMAKE_HOME_DIRECTORY:INTERNAL={}\n",
                source.display()
            ),
        )
        .unwrap();
    }

    #[test]
    fn the_top_source_folder_is_the_outermost_with_a_cmakelists() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("app/src/inner")).unwrap();
        std::fs::write(root.join("app/CMakeLists.txt"), "").unwrap();
        std::fs::write(root.join("app/src/CMakeLists.txt"), "").unwrap();
        std::fs::write(root.join("app/src/inner/main.cpp"), "").unwrap();
        let file = root.join("app/src/inner/main.cpp");
        assert_eq!(top_source(root, &file), Some(root.join("app")));
        assert_eq!(top_source(root, Path::new("/elsewhere/a.c")), None);
        std::fs::write(root.join("CMakeLists.txt"), "").unwrap();
        assert_eq!(top_source(root, &file), Some(root.to_path_buf()));
        let other = tempfile::tempdir().unwrap();
        assert_eq!(top_source(other.path(), &other.path().join("x.c")), None);
    }

    #[test]
    fn a_preset_then_a_configured_folder_then_weeps_own() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        std::fs::write(src.join("CMakeLists.txt"), "").unwrap();
        // Nothing yet: WEEP's own `build`.
        let none = Presets::default();
        assert_eq!(
            decide(src, &none, None),
            BuildDir {
                path: src.join("build"),
                origin: Origin::Own
            }
        );
        // A `build` folder holding something else: `build-weep`.
        std::fs::create_dir(src.join("build")).unwrap();
        assert_eq!(own(src), src.join("build"), "an empty one is taken");
        std::fs::write(src.join("build/notes.txt"), "").unwrap();
        assert_eq!(own(src), src.join("build-weep"));
        // A `build` copied from another source folder is no more WEEP's.
        std::fs::remove_file(src.join("build/notes.txt")).unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        cache_for(&src.join("build"), elsewhere.path());
        assert_eq!(own(src), src.join("build-weep"));
        std::fs::remove_file(src.join("build/CMakeCache.txt")).unwrap();
        std::fs::write(src.join("build/notes.txt"), "").unwrap();
        // A folder configured for another source folder is passed over;
        // one for this one is taken, `build` before others.
        let other = tempfile::tempdir().unwrap();
        cache_for(&src.join("out/elsewhere"), other.path());
        assert_eq!(decide(src, &none, None).origin, Origin::Own);
        cache_for(&src.join("out/build/x64-debug"), src);
        assert_eq!(
            decide(src, &none, None),
            BuildDir {
                path: src.join("out/build/x64-debug"),
                origin: Origin::Configured
            }
        );
        std::fs::remove_file(src.join("build/notes.txt")).unwrap();
        cache_for(&src.join("build"), src);
        assert_eq!(
            configured(src),
            [src.join("build"), src.join("out/build/x64-debug")]
        );
        assert_eq!(own(src), src.join("build"), "a CMake build folder is taken");
        // Presets win, the chosen one first.
        std::fs::write(
            src.join("CMakePresets.json"),
            r#"{"version": 3, "configurePresets": [
                {"name": "a", "binaryDir": "${sourceDir}/out/a"},
                {"name": "b", "binaryDir": "${sourceDir}/out/b"},
                {"name": "nodir"}]}"#,
        )
        .unwrap();
        let presets = Presets::read(src).unwrap();
        let at = |chosen| decide(src, &presets, chosen);
        assert_eq!(at(None).path, src.join("out/a"));
        assert_eq!(at(None).preset(), Some("a"));
        assert_eq!(at(Some("b")).path, src.join("out/b"));
        assert_eq!(at(Some("gone")).preset(), Some("a"));
        // A preset with no folder of its own: the configured one.
        assert_eq!(at(Some("nodir")).origin, Origin::Configured);
        assert_eq!(decide_at(src, Some("b")).path, src.join("out/b"));
    }

    #[test]
    fn clangd_is_told_only_of_a_folder_it_would_not_find() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path();
        assert_eq!(compile_commands_dir(src), None);
        cache_for(&src.join("build"), src);
        std::fs::write(src.join("build/compile_commands.json"), "[]").unwrap();
        // `build/` is where clangd looks itself.
        assert_eq!(compile_commands_dir(src), None);
        std::fs::write(
            src.join("CMakePresets.json"),
            r#"{"version": 3, "configurePresets": [{"name": "a", "binaryDir": "out/a"}]}"#,
        )
        .unwrap();
        assert_eq!(compile_commands_dir(src), None, "not configured yet");
        std::fs::create_dir_all(src.join("out/a")).unwrap();
        std::fs::write(src.join("out/a/compile_commands.json"), "[]").unwrap();
        assert_eq!(compile_commands_dir(src), Some(src.join("out/a")));
        // A database in the source folder itself wins in clangd's search.
        std::fs::write(src.join("compile_commands.json"), "[]").unwrap();
        assert_eq!(compile_commands_dir(src), None);
    }
}
