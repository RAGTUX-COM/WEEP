use super::file_rename::{check_name, same_entry};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    File,
    Folder,
}

pub(super) fn create(dir: &Path, name: &str, kind: Kind, open: &[&Path]) -> io::Result<PathBuf> {
    let name = name.trim();
    let relative = Path::new(name);
    if relative.has_root()
        || relative.file_name().is_none()
        || matches!(kind, Kind::File) && name.ends_with(std::path::is_separator)
    {
        return Err(io::Error::other("Enter a name or relative path"));
    }
    for part in name.split(std::path::is_separator) {
        if !matches!(part, "" | "." | "..") {
            check_name(part).map_err(io::Error::other)?;
        }
    }
    if !dir.is_dir() {
        return Err(io::Error::other(
            "The selected folder is no longer available",
        ));
    }
    let path = dir.join(relative);
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    for doc in open {
        if path
            .ancestors()
            .take_while(|p| *p != dir)
            .any(|p| same_entry(doc, p))
            || matches!(kind, Kind::File) && doc.ancestors().skip(1).any(|p| same_entry(p, &path))
        {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("'{}' is open", doc.display()),
            ));
        }
    }
    if parent != dir {
        fs::create_dir_all(parent)?;
    }
    let result = match kind {
        Kind::File => fs::File::create_new(&path).map(drop),
        Kind::Folder => fs::create_dir(&path),
    };
    match result {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists || path.symlink_metadata().is_ok() => {
            Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("'{name}' already exists"),
            ))
        }
        Err(e) => Err(e),
    }
}

pub(super) fn scratch(dir: &Path, open: &[&Path]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut n = 0;
    loop {
        n += 1;
        let name = format!("scratch_{n}.txt");
        if dir.join(&name).symlink_metadata().is_ok() {
            continue;
        }
        match create(dir, &name, Kind::File, open) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::{File, Folder};

    #[test]
    fn a_file_needs_a_name_after_the_last_separator() {
        let dir = tempfile::tempdir().unwrap();
        assert!(create(dir.path(), "notes/draft/", File, &[]).is_err());
        assert!(!dir.path().join("notes").exists());
        assert!(create(dir.path(), "notes/draft/", Folder, &[]).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn invalid_components_leave_no_directories_behind() {
        let dir = tempfile::tempdir().unwrap();
        for path in [
            "a/b?.txt",
            r"b\bad.\c",
            "c/CON.txt",
            "d/LPT2/x",
            "e/ok/invalid|name",
        ] {
            assert!(create(dir.path(), path, File, &[]).is_err(), "{path}");
            assert!(dir.path().read_dir().unwrap().next().is_none(), "{path}");
        }
        assert!(create(dir.path(), "ok/COM20.txt", File, &[]).is_ok());
    }

    #[test]
    fn create_nested_entries_once_and_retry_under_a_new_name() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let notes = create(dir, "src/notes", File, &[]).unwrap();
        fs::write(&notes, "draft").unwrap();
        assert!(create(dir, "src/notes", File, &[]).is_err());
        assert!(create(dir, "src", Folder, &[]).is_err());
        assert_eq!(fs::read_to_string(notes).unwrap(), "draft");
        assert!(create(dir, "src/sub", Folder, &[]).unwrap().is_dir());
        assert!(create(dir, "src/new", File, &[]).unwrap().is_file());
    }

    #[test]
    fn creation_respects_missing_open_documents_and_the_selected_folder() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("project");
        fs::create_dir(&dir).unwrap();
        let buffer = dir.join("notes");
        assert!(create(&dir, "notes", File, &[&buffer]).is_err());
        assert!(create(&dir, "notes/sub", Folder, &[&buffer]).is_err());
        assert!(!buffer.exists());
        #[cfg(windows)]
        {
            let missing = dir.join("Missing/Notes.txt");
            assert!(create(&dir, "missing/notes.txt", File, &[&missing]).is_err());
            assert!(!dir.join("missing").exists());
        }
        let other = base.path().join("other");
        assert!(create(&dir, other.to_str().unwrap(), File, &[]).is_err());
        assert!(!other.exists());
        assert_eq!(
            create(&dir, "../other", File, &[])
                .unwrap()
                .canonicalize()
                .unwrap(),
            other.canonicalize().unwrap()
        );
    }

    #[test]
    fn scratch_skips_files_folders_and_unsaved_names() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("scratch_1.txt");
        fs::write(&notes, "draft").unwrap();
        fs::create_dir(dir.path().join("scratch_2.txt")).unwrap();
        let missing = dir.path().join("scratch_3.txt");
        let new = scratch(dir.path(), &[&missing]).unwrap();
        assert_eq!(new, dir.path().join("scratch_4.txt"));
        assert!(new.is_file() && !missing.exists());
        assert_eq!(fs::read_to_string(notes).unwrap(), "draft");
    }
}
