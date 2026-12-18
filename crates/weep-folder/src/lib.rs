//! A workspace's own folder, free of gpui: WEEP's is `.weep`, beside
//! Fleet's `.fleet`, which WEEP reads and never writes.
//!
//! - **Per file**: a workspace file is read from `.weep/<name>` when that
//!   exists, else from `.fleet/<Fleet's name>`.
//! - **Writes** go to `.weep/<name>` alone, the folder made as needed. As
//!   WEEP edits what it read, the first write of a file read from `.fleet`
//!   carries it forward, and from then on `.weep`'s shadows it. Nothing in
//!   `.fleet` is created, changed, renamed or removed.
//! - **Names**: WEEP's own files drop the `weep.` Fleet's folder needed
//!   (`.weep/connections.json` over `.fleet/weep.connections.json`); Fleet's
//!   keep theirs, and the formats inside are unchanged.
//!
//! A file that is followed on disk is followed in both places
//! ([`FilePaths::stamp`]), so one written in `.fleet` by Fleet and one that
//! appears in `.weep` and starts shadowing are both noticed.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// WEEP's folder in a workspace.
pub const FOLDER: &str = ".weep";
/// Fleet's, read where WEEP's has no file.
pub const FLEET_FOLDER: &str = ".fleet";

/// A file of a workspace's own folder by its name in each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkspaceFile {
    /// Its name in `.weep`.
    pub name: &'static str,
    /// Its name in `.fleet`.
    pub fleet: &'static str,
}

/// The workspace's settings, Fleet's `settings.json`.
pub const SETTINGS: WorkspaceFile = WorkspaceFile::new("settings.json", "settings.json");
/// The run configurations, Fleet's `run.json`.
pub const RUN: WorkspaceFile = WorkspaceFile::new("run.json", "run.json");
/// The spellchecker's project dictionary, Fleet's `project-dictionary.txt`.
pub const PROJECT_DICTIONARY: WorkspaceFile =
    WorkspaceFile::new("project-dictionary.txt", "project-dictionary.txt");
/// WEEP's database connections, meant for version control.
pub const CONNECTIONS: WorkspaceFile =
    WorkspaceFile::new("connections.json", "weep.connections.json");
/// Their per-user twin.
pub const CONNECTIONS_LOCAL: WorkspaceFile =
    WorkspaceFile::new("connections.local.json", "weep.connections.local.json");

impl WorkspaceFile {
    pub const fn new(name: &'static str, fleet: &'static str) -> WorkspaceFile {
        WorkspaceFile { name, fleet }
    }

    /// Both places in the workspace at `root`.
    pub fn at(self, root: &Path) -> FilePaths {
        FilePaths {
            write: self.write_path(root),
            fallback: Some(self.fallback_path(root)),
        }
    }

    /// Where it is written: `.weep/<name>`.
    pub fn write_path(self, root: &Path) -> PathBuf {
        root.join(FOLDER).join(self.name)
    }

    /// Fleet's, read when `.weep` has none: `.fleet/<Fleet's name>`.
    pub fn fallback_path(self, root: &Path) -> PathBuf {
        root.join(FLEET_FOLDER).join(self.fleet)
    }

    /// Where it is read ([`FilePaths::read`]).
    pub fn read_path(self, root: &Path) -> PathBuf {
        self.at(root).read()
    }

    /// Both places, `.weep`'s first, for a watcher.
    pub fn watch_paths(self, root: &Path) -> [PathBuf; 2] {
        [self.write_path(root), self.fallback_path(root)]
    }
}

/// When each place of a file last changed and its length, `.weep`'s
/// first; `None` where there is no file.
pub type Stamp = [Option<(SystemTime, u64)>; 2];

/// A file's place to write and the place it falls back to for reading.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FilePaths {
    pub write: PathBuf,
    pub fallback: Option<PathBuf>,
}

impl FilePaths {
    /// A file with no fallback (one in WEEP's config folder).
    pub fn alone(path: PathBuf) -> FilePaths {
        FilePaths {
            write: path,
            fallback: None,
        }
    }

    /// Where it is read: the written file when there is one, else the
    /// fallback when there is one, else the written file's place.
    pub fn read(&self) -> PathBuf {
        match &self.fallback {
            Some(fallback) if !self.write.exists() && fallback.exists() => fallback.clone(),
            _ => self.write.clone(),
        }
    }

    /// Whether it is read from its fallback now.
    pub fn reads_fallback(&self) -> bool {
        self.read() != self.write
    }

    /// Whether the fallback holds a file: one written in its place cannot
    /// be taken away without the fallback's showing again, so a file that
    /// is to say nothing is written empty instead.
    pub fn has_fallback(&self) -> bool {
        self.fallback.as_ref().is_some_and(|f| f.exists())
    }

    /// Both places, the written one first, for a watcher.
    pub fn watch(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.write.as_path()).chain(self.fallback.as_deref())
    }

    /// Both places' stamps: any write to either, a file appearing in
    /// `.weep` and starting to shadow, or one going, changes it.
    pub fn stamp(&self) -> Stamp {
        let one = |path: &Path| {
            let meta = std::fs::metadata(path).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        };
        [one(&self.write), self.fallback.as_deref().and_then(one)]
    }

    /// The text read, `None` where neither place has a file.
    pub fn read_to_string(&self) -> std::io::Result<Option<String>> {
        match std::fs::read_to_string(self.read()) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Writes `text` in the written place, its folder made as needed.
    pub fn write(&self, text: &str) -> std::io::Result<()> {
        if let Some(dir) = self.write.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.write, text)
    }

    /// Before the file is opened for editing: where only the fallback has
    /// it, its bytes are copied to the written place (comments and layout
    /// kept), so the editor opens the file that would be written and the
    /// fallback is never edited in place. True when it copied.
    pub fn carry_forward(&self) -> std::io::Result<bool> {
        if self.write.exists() || !self.has_fallback() {
            return Ok(false);
        }
        let bytes = std::fs::read(self.fallback.as_ref().expect("has a fallback"))?;
        if let Some(dir) = self.write.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.write, bytes)?;
        Ok(true)
    }
}

/// Whether a folder's name is a workspace's own folder's, WEEP's or Fleet's.
pub fn is_folder_name(name: &OsStr) -> bool {
    name == FOLDER || name == FLEET_FOLDER
}

/// Whether `path` is in the own folder (WEEP's or Fleet's) of the
/// workspace at `root`, not of a folder below it.
pub fn in_own_folder(root: &Path, path: &Path) -> bool {
    path.starts_with(root.join(FOLDER)) || path.starts_with(root.join(FLEET_FOLDER))
}

/// Whether `path` is `file` in either own folder of some workspace (its
/// name and its folder's name), as a file's view decides without a root.
pub fn is_file(path: &Path, file: WorkspaceFile) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    match path.parent().and_then(Path::file_name) {
        Some(dir) if dir == FOLDER => name == file.name,
        Some(dir) if dir == FLEET_FOLDER => name == file.fleet,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_file_is_read_from_weep_else_fleet_else_where_it_would_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = CONNECTIONS.at(root);
        assert_eq!(file.write, root.join(".weep/connections.json"));
        assert_eq!(
            file.fallback.as_deref(),
            Some(root.join(".fleet/weep.connections.json").as_path())
        );
        // Neither: the place it would be written.
        assert_eq!(file.read(), file.write);
        assert!(!file.reads_fallback() && !file.has_fallback());
        assert_eq!(file.read_to_string().unwrap(), None);
        // Fleet's alone.
        put(&root.join(".fleet/weep.connections.json"), "fleet");
        assert_eq!(file.read(), root.join(".fleet/weep.connections.json"));
        assert!(file.reads_fallback() && file.has_fallback());
        assert_eq!(file.read_to_string().unwrap().as_deref(), Some("fleet"));
        // WEEP's shadows it.
        put(&file.write, "weep");
        assert_eq!(file.read(), file.write);
        assert!(!file.reads_fallback() && file.has_fallback());
        assert_eq!(file.read_to_string().unwrap().as_deref(), Some("weep"));
        assert_eq!(CONNECTIONS.read_path(root), file.write);
    }

    #[test]
    fn each_file_falls_back_on_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(&root.join(".weep/settings.json"), "{}");
        put(&root.join(".fleet/run.json"), "{}");
        assert_eq!(SETTINGS.read_path(root), root.join(".weep/settings.json"));
        assert_eq!(RUN.read_path(root), root.join(".fleet/run.json"));
        assert_eq!(
            PROJECT_DICTIONARY.read_path(root),
            root.join(".weep/project-dictionary.txt")
        );
        assert_eq!(
            CONNECTIONS_LOCAL.fallback_path(root),
            root.join(".fleet/weep.connections.local.json")
        );
    }

    #[test]
    fn a_write_goes_to_weep_and_leaves_fleet_alone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let fleet = root.join(".fleet/settings.json");
        put(&fleet, "{\"a\": 1}");
        let before = std::fs::metadata(&fleet).unwrap().modified().unwrap();
        let file = SETTINGS.at(root);
        file.write("{\"a\": 2}").unwrap();
        assert_eq!(
            std::fs::read_to_string(root.join(".weep/settings.json")).unwrap(),
            "{\"a\": 2}"
        );
        assert_eq!(std::fs::read_to_string(&fleet).unwrap(), "{\"a\": 1}");
        assert_eq!(
            std::fs::metadata(&fleet).unwrap().modified().unwrap(),
            before
        );
        assert_eq!(
            file.read_to_string().unwrap().as_deref(),
            Some("{\"a\": 2}")
        );
    }

    #[test]
    fn carrying_forward_copies_fleets_bytes_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = RUN.at(root);
        // Nothing to carry.
        assert!(!file.carry_forward().unwrap());
        assert!(!root.join(".weep").exists());
        let text = "// Fleet's comment\n{\"configurations\": []}\n";
        put(&root.join(".fleet/run.json"), text);
        assert!(file.carry_forward().unwrap());
        assert_eq!(std::fs::read_to_string(&file.write).unwrap(), text);
        // Once there, it is WEEP's own: never copied over again.
        std::fs::write(&file.write, "mine").unwrap();
        assert!(!file.carry_forward().unwrap());
        assert_eq!(std::fs::read_to_string(&file.write).unwrap(), "mine");
        assert_eq!(
            std::fs::read_to_string(root.join(".fleet/run.json")).unwrap(),
            text
        );
    }

    #[test]
    fn the_stamp_follows_both_places_and_the_moment_weep_shadows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = SETTINGS.at(root);
        assert_eq!(file.stamp(), [None, None]);
        put(&root.join(".fleet/settings.json"), "{}");
        let fleet_only = file.stamp();
        assert!(fleet_only[0].is_none() && fleet_only[1].is_some());
        put(&file.write, "{}");
        let both = file.stamp();
        assert_ne!(both, fleet_only, "a file appearing in .weep is a change");
        assert!(both[0].is_some());
        // A write to Fleet's (a different length) is seen too.
        put(&root.join(".fleet/settings.json"), "{\"a\": 1}");
        assert_ne!(file.stamp(), both);
        let watched: Vec<&Path> = file.watch().collect();
        assert_eq!(
            watched,
            [
                root.join(".weep/settings.json").as_path(),
                root.join(".fleet/settings.json").as_path()
            ]
        );
        assert_eq!(
            SETTINGS.watch_paths(root),
            [file.write.clone(), root.join(".fleet/settings.json")]
        );
    }

    #[test]
    fn a_file_alone_has_no_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let file = FilePaths::alone(dir.path().join("connections.json"));
        assert_eq!(file.read(), file.write);
        assert!(!file.has_fallback());
        assert_eq!(file.watch().count(), 1);
        assert_eq!(file.stamp(), [None, None]);
        assert!(!file.carry_forward().unwrap());
    }

    #[test]
    fn the_own_folders_are_the_roots_alone() {
        let root = Path::new("/w");
        for (path, own) in [
            ("/w/.weep/run.json", true),
            ("/w/.fleet/run.json", true),
            ("/w/.weepish/a.json", false),
            ("/w/sub/.weep/run.json", false),
            ("/w/src/main.rs", false),
        ] {
            assert_eq!(in_own_folder(root, Path::new(path)), own, "{path}");
        }
        assert!(is_folder_name(OsStr::new(".weep")) && is_folder_name(OsStr::new(".fleet")));
        assert!(!is_folder_name(OsStr::new("weep")));
    }

    #[test]
    fn a_file_is_known_by_its_name_in_either_folder() {
        assert!(is_file(Path::new("/w/.weep/run.json"), RUN));
        assert!(is_file(Path::new("/w/.fleet/run.json"), RUN));
        assert!(!is_file(Path::new("/w/run.json"), RUN));
        assert!(!is_file(Path::new("/w/.vscode/run.json"), RUN));
        assert!(is_file(Path::new("/w/.weep/connections.json"), CONNECTIONS));
        assert!(is_file(
            Path::new("/w/.fleet/weep.connections.json"),
            CONNECTIONS
        ));
        assert!(!is_file(
            Path::new("/w/.fleet/connections.json"),
            CONNECTIONS
        ));
        assert!(!is_file(
            Path::new("/w/.weep/weep.connections.json"),
            CONNECTIONS
        ));
    }
}
