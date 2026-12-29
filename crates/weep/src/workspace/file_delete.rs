use std::path::{Path, PathBuf};
use std::time::SystemTime;

// A selection can contain a folder and one or more of its children.
pub(super) fn roots(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths.dedup_by(|path, parent| path.starts_with(parent));
    paths
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target<Id> {
    pub path: PathBuf,
    pub folder: bool,
    pub unsaved: Vec<(Id, u64)>,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    link: bool,
}

impl<Id: Copy + Eq> Target<Id> {
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let entry = path.symlink_metadata().map_err(|e| e.to_string())?;
        Ok(Self {
            path: path.to_owned(),
            folder: entry.is_dir() || path.is_dir(),
            unsaved: Vec::new(),
            created: entry.created().ok(),
            modified: entry.modified().ok(),
            link: entry.is_symlink(),
        })
    }

    pub(super) fn check_open<'a>(
        &mut self,
        local: impl Iterator<Item = (&'a Path, Option<(Id, u64)>)>,
        elsewhere: impl Iterator<Item = &'a Path>,
    ) -> Result<(), String> {
        let alias = |path: &Path| {
            path.ancestors()
                .any(|entry| super::file_rename::same_entry(entry, &self.path))
        };
        for (path, edit) in local {
            if path.starts_with(&self.path) {
                self.unsaved.extend(edit);
            } else if alias(path) {
                return Err(format!("Close '{}' before deleting", path.display()));
            }
        }
        for path in elsewhere {
            if path.starts_with(&self.path) || alias(path) {
                return Err(format!("'{}' is open in another window", path.display()));
            }
        }
        Ok(())
    }

    pub(super) fn asks(&self) -> bool {
        self.folder || !self.unsaved.is_empty()
    }

    pub(super) fn delete(
        &self,
        current: Result<Self, String>,
        trash: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<Vec<Id>, String> {
        if self != &current? {
            return Err("The selection changed. Review it and try again.".into());
        }
        trash(&self.path)?;
        Ok(self.unsaved.iter().map(|&(id, _)| id).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Target<u8> {
        Target {
            path: "src/main.rs".into(),
            folder: false,
            unsaved: Vec::new(),
            created: None,
            modified: None,
            link: false,
        }
    }

    #[test]
    fn only_a_clean_file_skips_the_question() {
        let mut target = file();
        assert!(!target.asks());
        target.unsaved.push((1, 2));
        assert!(target.asks());
        target.unsaved.clear();
        target.folder = true;
        assert!(target.asks());
    }

    #[test]
    fn only_success_releases_edits_including_those_without_a_tab() {
        let mut folder = file();
        folder.path = "src".into();
        folder.folder = true;
        let documents = [
            (Path::new("src/main.rs"), Some((3, 5))),
            (Path::new("src/ui/lib.rs"), Some((4, 6))),
            (Path::new("src2/main.rs"), Some((7, 9))),
        ];
        folder
            .check_open(documents.into_iter(), std::iter::empty())
            .unwrap();
        let busy = folder.delete(Ok(folder.clone()), |_| Err("busy".into()));
        assert_eq!(busy, Err("busy".into()));
        let removed = folder.delete(Ok(folder.clone()), |path| {
            assert_eq!(path, Path::new("src"));
            Ok(())
        });
        assert_eq!(removed.unwrap(), [3, 4]);
    }

    #[test]
    fn a_parent_covers_selected_children_but_not_siblings() {
        let selected = ["src/ui", "src2", "src", "src/main.rs", "src/ui/lib.rs"];
        assert_eq!(
            roots(selected.into_iter().map(PathBuf::from).collect()),
            [Path::new("src"), Path::new("src2")]
        );
        let mut folder = file();
        folder.path = "src".into();
        folder.folder = true;
        let other = std::iter::once(Path::new("src/sub/main.rs"));
        assert!(folder.check_open(std::iter::empty(), other).is_err());
    }

    #[test]
    fn a_stale_answer_never_trashes_anything() {
        let mut target = file();
        target.unsaved.push((3, 5));
        let mut edited = target.clone();
        edited.unsaved[0].1 += 1;
        let mut replaced = target.clone();
        replaced.created = Some(SystemTime::UNIX_EPOCH);
        for now in [Ok(edited), Ok(replaced), Err("gone".into())] {
            assert!(target
                .delete(now, |_| panic!("unexpected deletion"))
                .is_err());
        }
    }
}
