//! The files a program asked to hear of (a language server's registered
//! watchers), looked at again on the workspace's disk poll: a `stat` each,
//! off the main thread. [`watch`](crate::watch)'s folders say which names
//! came and went where the file index walks; this says which files'
//! content another program changed, and what became of the files named
//! that the index leaves out (git-ignored ones, a build tool's output).
//!
//! Nothing outside what is asked for is read: the caller names the files,
//! and no folder but those it names is walked, each no further than
//! [`MAX_WALKED`] entries.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The most entries read in one of [`Followed::folders`]. A folder that
/// holds more is no build's small output: nothing in it is followed but the
/// files named themselves.
pub const MAX_WALKED: usize = 2000;

/// What is looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    /// Files whose coming and going somebody else tells (the file index):
    /// here only a change of their content is one.
    pub listed: Vec<PathBuf>,
    /// Files named one by one, there or not yet.
    pub named: BTreeSet<PathBuf>,
    /// Folders walked for the files in them that are wanted.
    pub folders: Vec<PathBuf>,
}

/// What happened to a file between two looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileChange {
    Created,
    Changed,
    Deleted,
}

/// A file's content as a `stat` shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    mtime: Option<SystemTime>,
    len: u64,
}

impl FileStamp {
    /// `file` now; `None` when there is none.
    pub fn read(file: &Path) -> Option<FileStamp> {
        let meta = std::fs::metadata(file).ok().filter(|m| m.is_file())?;
        Some(FileStamp {
            mtime: meta.modified().ok(),
            len: meta.len(),
        })
    }

    fn written_since(&self, since: SystemTime) -> bool {
        self.mtime.is_some_and(|m| m >= since)
    }
}

/// The files followed, each as it was at the last look.
#[derive(Clone, Debug, Default)]
pub struct FileStamps {
    listed: HashMap<PathBuf, Option<FileStamp>>,
    /// The files there of [`Followed::named`] and [`Followed::folders`].
    named: HashMap<PathBuf, FileStamp>,
    /// The names and folders those were found by.
    keys: HashSet<PathBuf>,
}

impl FileStamps {
    /// Looks at every file of `what` and gives what changed since the last
    /// look, sorted by path, with the file as it is now; `wanted` says which
    /// files of the folders walked count. A file looked at for the first
    /// time is a change only when it was written since the asker read it
    /// (`listed_since`, `named_since`): the time it was told of it, or asked.
    pub fn check(
        &mut self,
        what: &Followed,
        wanted: impl Fn(&Path) -> bool,
        listed_since: SystemTime,
        named_since: SystemTime,
    ) -> Vec<(PathBuf, FileChange, Option<FileStamp>)> {
        let mut changes = Vec::new();
        let mut listed = HashMap::with_capacity(what.listed.len());
        for file in &what.listed {
            let now = FileStamp::read(file);
            let changed = match self.listed.get(file) {
                Some(before) => now.is_some() && *before != now,
                None => now.is_some_and(|n| n.written_since(listed_since)),
            };
            if changed {
                changes.push((file.clone(), FileChange::Changed, now));
            }
            listed.insert(file.clone(), now);
        }

        // Each file with the name or the folder it was found by.
        let mut named: HashMap<PathBuf, (FileStamp, &Path)> = HashMap::new();
        for folder in &what.folders {
            for file in files_in(folder) {
                if !listed.contains_key(&file) && wanted(&file) {
                    if let Some(stamp) = FileStamp::read(&file) {
                        named.insert(file, (stamp, folder));
                    }
                }
            }
        }
        for file in &what.named {
            if let Some(stamp) = FileStamp::read(file).filter(|_| !listed.contains_key(file)) {
                named.insert(file.clone(), (stamp, file));
            }
        }
        for (file, (now, key)) in &named {
            let change = match self.named.get(file) {
                Some(before) if before == now => None,
                Some(_) => Some(FileChange::Changed),
                // Come since the last look at its place, or the first one.
                None if self.keys.contains(*key) => Some(FileChange::Created),
                None => now
                    .written_since(named_since)
                    .then_some(FileChange::Created),
            };
            if let Some(change) = change {
                changes.push((file.clone(), change, Some(*now)));
            }
        }
        let keys: HashSet<PathBuf> = what.named.iter().chain(&what.folders).cloned().collect();
        for file in self.named.keys().filter(|f| !named.contains_key(*f)) {
            // No longer asked for is no deletion.
            if !file.exists() {
                changes.push((file.clone(), FileChange::Deleted, None));
            }
        }
        self.listed = listed;
        self.named = named.into_iter().map(|(f, (s, _))| (f, s)).collect();
        self.keys = keys;
        changes.sort_by(|a, b| a.0.cmp(&b.0));
        changes
    }
}

/// The files below `folder`, no link followed; none when it holds more
/// than [`MAX_WALKED`] entries.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let (mut files, mut seen) = (Vec::new(), 0);
    let mut todo = vec![folder.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MAX_WALKED {
                return Vec::new();
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => todo.push(entry.path()),
                Ok(t) if t.is_file() => files.push(entry.path()),
                _ => {}
            }
        }
    }
    files
}

/// How long to wait before the next look when the last one took `took`: a
/// fiftieth of the time at most goes to looking, and never two looks in a
/// second (an estimate: 20,000 files take about 44 ms).
pub fn next_look(took: Duration) -> Duration {
    (took * 50).max(Duration::from_secs(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const LONG_AGO: SystemTime = SystemTime::UNIX_EPOCH;

    fn later() -> SystemTime {
        SystemTime::now() + Duration::from_secs(3600)
    }

    fn told(
        stamps: &mut FileStamps,
        what: &Followed,
        since: SystemTime,
    ) -> Vec<(String, FileChange)> {
        stamps
            .check(
                what,
                |p| p.extension().is_some_and(|e| e == "cs"),
                since,
                since,
            )
            .into_iter()
            .map(|(p, c, _)| (p.file_name().unwrap().to_string_lossy().into_owned(), c))
            .collect()
    }

    #[test]
    fn a_listed_files_content_is_followed_and_its_coming_and_going_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.cs");
        fs::write(&file, "1").unwrap();
        let what = Followed {
            listed: vec![file.clone()],
            ..Default::default()
        };
        let mut stamps = FileStamps::default();
        assert!(told(&mut stamps, &what, later()).is_empty());
        fs::write(&file, "12").unwrap();
        assert_eq!(
            told(&mut stamps, &what, later()),
            [("a.cs".into(), FileChange::Changed)]
        );
        assert!(told(&mut stamps, &what, later()).is_empty());
        fs::remove_file(&file).unwrap();
        assert!(told(&mut stamps, &what, later()).is_empty());
        // Back before the index noticed: another content, so a change.
        fs::write(&file, "123").unwrap();
        assert_eq!(
            told(&mut stamps, &what, later()),
            [("a.cs".into(), FileChange::Changed)]
        );
        // Looked at for the first time, written after the server read it.
        let mut stamps = FileStamps::default();
        assert_eq!(
            told(&mut stamps, &what, LONG_AGO),
            [("a.cs".into(), FileChange::Changed)]
        );
    }

    #[test]
    fn a_named_file_is_followed_before_it_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("obj/project.assets.json");
        let what = Followed {
            named: [file.clone()].into(),
            ..Default::default()
        };
        let mut stamps = FileStamps::default();
        assert!(told(&mut stamps, &what, later()).is_empty());
        fs::create_dir(dir.path().join("obj")).unwrap();
        // Another file of its folder is not named.
        fs::write(dir.path().join("obj/b.cs"), "").unwrap();
        assert!(told(&mut stamps, &what, later()).is_empty());
        let name = || "project.assets.json".to_string();
        for (text, change) in [("{}", FileChange::Created), ("{ }", FileChange::Changed)] {
            fs::write(&file, text).unwrap();
            assert_eq!(told(&mut stamps, &what, later()), [(name(), change)]);
        }
        fs::remove_dir_all(dir.path().join("obj")).unwrap();
        assert_eq!(
            told(&mut stamps, &what, later()),
            [(name(), FileChange::Deleted)]
        );
        // One no longer asked for is not told as gone.
        fs::create_dir(dir.path().join("obj")).unwrap();
        fs::write(&file, "{}").unwrap();
        assert_eq!(told(&mut stamps, &what, later()).len(), 1);
        assert!(told(&mut stamps, &Followed::default(), later()).is_empty());
    }

    #[test]
    fn a_folder_walked_gives_its_wanted_files_unless_it_is_large() {
        let dir = tempfile::tempdir().unwrap();
        let obj = dir.path().join("obj");
        fs::create_dir_all(obj.join("gen")).unwrap();
        fs::write(obj.join("gen/Old.cs"), "").unwrap();
        let what = Followed {
            folders: vec![obj.clone()],
            ..Default::default()
        };
        let mut stamps = FileStamps::default();
        // There before the server asked: nothing to say.
        assert!(told(&mut stamps, &what, later()).is_empty());
        fs::write(obj.join("gen/New.cs"), "").unwrap();
        fs::write(obj.join("gen/New.dll"), "").unwrap();
        fs::write(obj.join("gen/Old.cs"), "1").unwrap();
        assert_eq!(
            told(&mut stamps, &what, later()),
            [
                ("New.cs".into(), FileChange::Created),
                ("Old.cs".into(), FileChange::Changed)
            ]
        );
        fs::remove_file(obj.join("gen/New.cs")).unwrap();
        assert_eq!(
            told(&mut stamps, &what, later()),
            [("New.cs".into(), FileChange::Deleted)]
        );
        for n in 0..=MAX_WALKED {
            fs::write(obj.join(format!("{n}.cs")), "").unwrap();
        }
        // Too large now: not walked, and nothing said gone that is there.
        assert!(told(&mut stamps, &what, later()).is_empty());
    }

    #[test]
    fn the_wait_leaves_most_of_the_time_free() {
        assert_eq!(next_look(Duration::from_millis(2)), Duration::from_secs(1));
        assert_eq!(
            next_look(Duration::from_millis(100)),
            Duration::from_secs(5)
        );
    }
}
