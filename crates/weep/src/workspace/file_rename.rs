use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

pub(super) enum Destination<'a> {
    Name(&'a str),
    Folder(&'a Path),
}

pub(super) fn rename<'a>(
    from: &Path,
    destination: Destination<'_>,
    local: impl IntoIterator<Item = &'a Path>,
    elsewhere: impl IntoIterator<Item = &'a Path>,
) -> Result<PathBuf, String> {
    let to = match destination {
        Destination::Name(name) => {
            if name.trim().is_empty()
                || matches!(name, "." | "..")
                || name.contains(['/', '\\', '\0'])
                || cfg!(windows) && (name.contains(':') || name.ends_with(['.', ' ']))
            {
                return Err("Enter a file or folder name, without a path".into());
            }
            from.with_file_name(name)
        }
        Destination::Folder(folder) => {
            if folder.starts_with(from) {
                return Err("Cannot move a folder into itself".into());
            }
            let to = folder.join(from.file_name().ok_or("Cannot move the root folder")?);
            if same_entry(from, &to) {
                return Ok(from.to_owned());
            }
            to
        }
    };
    if to == from {
        return Ok(to);
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    // Only this workspace's exact paths follow the move.
    let unchanged = local.into_iter().filter(|path| !path.starts_with(from));
    for path in unchanged.chain(elsewhere) {
        if path.ancestors().any(|entry| same_entry(entry, &to)) {
            return Err(format!("An open file uses '{name}'"));
        }
        if path.ancestors().any(|entry| same_entry(entry, from)) {
            return Err(format!("Close '{}' first", path.display()));
        }
    }
    rename_exclusive(from, &to).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => format!("'{name}' already exists"),
        _ => error.to_string(),
    })?;
    Ok(to)
}

fn same_name(a: &OsStr, b: &OsStr) -> bool {
    a == b
        || cfg!(any(windows, target_os = "macos"))
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

pub(super) fn same_entry(a: &Path, b: &Path) -> bool {
    // An open path can have missing parents too. Compare their names up
    // to the first folder whose aliases the filesystem can resolve.
    for (a, b) in a.ancestors().zip(b.ancestors()) {
        let (Some(left), Some(right)) = (a.file_name(), b.file_name()) else {
            return false;
        };
        if !same_name(left, right) {
            return false;
        }
        let (Some(a), Some(b)) = (a.parent(), b.parent()) else {
            return false;
        };
        if a == b {
            return true;
        }
        match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => return a == b,
            (Err(_), Err(_)) => continue,
            _ => return false,
        }
    }
    false
}

#[cfg(windows)]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }

    fn wide(path: &Path) -> io::Result<Vec<u16>> {
        const MAX_PATH: usize = 260;
        let extended;
        let path = if path.as_os_str().encode_wide().count() >= MAX_PATH {
            // Ask Windows for a verbatim path without following the last link.
            let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
            extended = parent.canonicalize()?.join(name);
            extended.as_path()
        } else {
            path
        };
        Ok(path.as_os_str().encode_wide().chain([0]).collect())
    }

    // Even without REPLACE_EXISTING, Windows merges two hard links to the same file.
    if let Ok(target) = to.symlink_metadata() {
        if !same_entry(from, to) || target.is_file() && from.canonicalize()? != to.canonicalize()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
    }
    let (from, to) = (wide(from)?, wide(to)?);
    // SAFETY: both UTF-16 paths are terminated and live through the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::{c_char, CString};
    use std::os::unix::ffi::OsStrExt;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    #[cfg(target_os = "linux")]
    let result = {
        unsafe extern "C" {
            fn renameat2(
                old: i32,
                from: *const c_char,
                new: i32,
                to: *const c_char,
                flags: u32,
            ) -> i32;
        }
        const AT_FDCWD: i32 = -100;
        const RENAME_NOREPLACE: u32 = 1;
        // SAFETY: the C strings own the terminated paths until the call returns.
        unsafe {
            renameat2(
                AT_FDCWD,
                from.as_ptr(),
                AT_FDCWD,
                to.as_ptr(),
                RENAME_NOREPLACE,
            )
        }
    };
    #[cfg(target_os = "macos")]
    let result = {
        unsafe extern "C" {
            fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
        }
        const RENAME_EXCL: u32 = 4;
        // SAFETY: the C strings own the terminated paths until the call returns.
        unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) }
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn rename_exclusive(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use Destination::{Folder, Name};

    #[test]
    fn drop_never_replaces_a_file_or_an_open_buffer() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("notes");
        let folder = dir.path().join("folder");
        let to = folder.join("notes");
        fs::create_dir(&folder).unwrap();
        fs::write(&from, "source").unwrap();
        assert!(rename(&from, Folder(&folder), [to.as_path()], []).is_err());
        assert!(rename(&from, Folder(&folder), [], [to.as_path()]).is_err());
        assert!(!to.exists());
        fs::write(&to, "neighbor").unwrap();
        assert!(rename(&from, Folder(&folder), [], []).is_err());
        assert_eq!(fs::read_to_string(&to).unwrap(), "neighbor");
        assert_eq!(fs::read_to_string(&from).unwrap(), "source");
    }

    #[test]
    fn drop_moves_an_open_folder_only_when_its_documents_can_follow() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("src");
        let folder = dir.path().join("folder");
        let nested = from.join("nested");
        let file = nested.join("notes");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(&file, "draft").unwrap();
        assert!(rename(&from, Folder(&nested), [], []).is_err());
        assert!(rename(&from, Folder(&folder), [], [file.as_path()]).is_err());
        let to = rename(&from, Folder(&folder), [file.as_path()], []).unwrap();
        assert_eq!(to, folder.join("src"));
        assert_eq!(
            fs::read_to_string(to.join("nested/notes")).unwrap(),
            "draft"
        );
        assert!(!from.exists());
    }

    #[test]
    fn rename_keeps_both_files_and_existing_links() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.txt");
        let other = dir.path().join("b.txt");
        fs::write(&from, "source").unwrap();
        fs::write(&other, "neighbor").unwrap();
        assert!(rename(&from, Name("b.txt"), [], []).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "neighbor");
        fs::hard_link(&from, dir.path().join("alias")).unwrap();
        assert!(rename(&from, Name("alias"), [], []).is_err());
        assert_eq!(fs::read_to_string(from).unwrap(), "source");
    }

    #[test]
    fn rename_keeps_an_empty_destination_folder_and_can_retry() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        let other = dir.path().join("other");
        fs::create_dir(&from).unwrap();
        fs::create_dir(&other).unwrap();
        fs::write(from.join("file"), "text").unwrap();
        assert!(rename(&from, Name("other"), [], []).is_err());
        assert!(other.read_dir().unwrap().next().is_none());
        let to = rename(&from, Name("free"), [], []).unwrap();
        assert_eq!(fs::read_to_string(to.join("file")).unwrap(), "text");
        assert!(!from.exists());
    }

    #[test]
    fn rename_respects_an_open_document_missing_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("source");
        let open = dir.path().join("destination");
        fs::create_dir(&from).unwrap();
        let nested = open.join("unsaved.txt");
        for path in [&open, &nested] {
            assert!(rename(&from, Name("destination"), [path.as_path()], []).is_err());
            assert!(rename(&from, Name("destination"), [], [path.as_path()]).is_err());
        }
        #[cfg(windows)]
        assert!(rename(&from, Name("Destination"), [nested.as_path()], []).is_err());
        assert!(from.is_dir());
        assert!(!open.exists());
    }

    #[test]
    fn rename_leaves_other_windows_open_paths_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("folder");
        fs::create_dir(&from).unwrap();
        let file = from.join("a");
        fs::write(&file, "draft").unwrap();
        assert!(rename(&from, Name("new"), [], [file.as_path()]).is_err());
        assert_eq!(fs::read_to_string(file).unwrap(), "draft");
    }

    #[test]
    fn rename_takes_a_name_not_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("source");
        fs::write(&from, "contents").unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        for name in ["", " ", ".", "..", "sub/file", r"sub\file", "x\0y"] {
            assert!(rename(&from, Name(name), [], []).is_err(), "{name:?}");
        }
        #[cfg(windows)]
        for name in ["a:stream", "b.", "b "] {
            assert!(rename(&from, Name(name), [], []).is_err(), "{name:?}");
        }
        assert_eq!(fs::read_to_string(from).unwrap(), "contents");
    }

    #[test]
    fn rename_allows_an_open_folder_to_change_case() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("папка");
        fs::create_dir(&from).unwrap();
        let file = from.join("a");
        fs::write(&file, "contents").unwrap();
        let to = rename(&from, Name("Папка"), [file.as_path()], []).unwrap();
        assert_eq!(fs::read_to_string(to.join("a")).unwrap(), "contents");
        let entry = dir.path().read_dir().unwrap().next().unwrap().unwrap();
        assert_eq!(entry.file_name(), "Папка");
    }

    #[cfg(windows)]
    #[test]
    fn rename_beyond_the_win32_path_limit() {
        let dir = tempfile::tempdir().unwrap();
        let long = dir.path().join("a".repeat(130)).join("b".repeat(130));
        fs::create_dir_all(&long).unwrap();
        let from = long.join("a");
        fs::write(&from, "contents").unwrap();
        let to = rename(&from, Name("b"), [], []).unwrap();
        assert_eq!(fs::read_to_string(to).unwrap(), "contents");
    }

    #[cfg(unix)]
    #[test]
    fn rename_never_replaces_a_dangling_link() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("source");
        let link = dir.path().join("link");
        fs::write(&from, "source").unwrap();
        std::os::unix::fs::symlink("missing", &link).unwrap();
        assert!(rename(&from, Name("link"), [], []).is_err());
        assert!(link.is_symlink() && from.is_file());
    }
}
