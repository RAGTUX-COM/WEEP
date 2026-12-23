//! A user's pack installed from a folder or a `.zip`, and removed
//! (`docs/plugins.md`, step 4). The pack is checked with [`check_folder`]
//! before anything lands in `packs/`; a `.zip` is unpacked into a folder of
//! its own first, and an entry that would land outside it refuses the whole
//! archive. Nothing is enabled here: the Plugins page leaves a new pack off.
//! A pack installed over one of the same id updates it in place (the old
//! folder is replaced whole only once the new one passed its check); the
//! caller keeps it on or off as it was, unless the new version asks for
//! more ([`Installed::widens`]).

use crate::{check_folder, layout, valid_id, Checked, Manifest};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The most a `.zip` may unpack to (estimate: a pack is rows, queries and
/// at most a grammar and a component).
pub const MAX_UNPACKED: u64 = 256 << 20;

/// A pack installed: its id, and what `check_folder` noted about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub id: String,
    pub notes: Vec<String>,
    /// Its manifest.
    pub manifest: Manifest,
    /// The manifest of the version it replaced, for an update in place
    /// (`None`: a new pack, or an old folder with no readable manifest).
    pub replaced: Option<Manifest>,
    /// Whether a pack of that id was there before.
    pub updated: bool,
}

impl Installed {
    /// Whether this version asks for more than the one it replaced: then
    /// it stays off until the user enables it again.
    pub fn widens(&self) -> bool {
        self.replaced
            .as_ref()
            .is_some_and(|old| self.manifest.capabilities.widens(&old.capabilities))
    }
}

/// A `.zip` entry's name as a path inside the folder it unpacks into, or
/// `None` when it would land outside it: absolute, a `..`, a drive or
/// stream (`:`), a NUL. A backslash counts as a separator.
pub fn entry_path(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            p if p.contains(':') => return None,
            // Windows drops a name's trailing dots and spaces: `...` and
            // `.. ` are no names of their own there.
            p if cfg!(windows) && p.trim_end_matches(['.', ' ']).is_empty() => return None,
            p => out.push(p),
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Unpacks the `.zip` at `archive` into `into`, which should be empty. A
/// link, an entry outside the folder or more than [`MAX_UNPACKED`] bytes
/// stop it with the reason.
pub fn unzip(archive: &Path, into: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|e| format!("not a .zip WEEP can read: {e}"))?;
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?.to_string();
        let Some(rel) = entry_path(&name) else {
            if name.trim_matches(['/', '\\', '.']).is_empty() {
                continue;
            }
            return Err(format!(
                "the entry {name:?} would land outside the pack's folder"
            ));
        };
        if entry.is_symlink() {
            return Err(format!("the entry {name:?} is a link"));
        }
        let path = into.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let left = MAX_UNPACKED - total;
        let n = std::io::copy(&mut (&mut entry).take(left + 1), &mut out)
            .map_err(|e| format!("{name}: {e}"))?;
        total += n;
        if total > MAX_UNPACKED {
            return Err(format!("it unpacks to more than {} MB", MAX_UNPACKED >> 20));
        }
    }
    Ok(())
}

/// The folder holding the pack in what was unpacked: `dir` itself when it
/// has a `pack.toml`, else its one folder that has (a `.zip` made of the
/// pack's folder). macOS's `__MACOSX` and hidden entries are passed over.
pub fn pack_root(dir: &Path) -> Result<PathBuf, String> {
    if dir.join(layout::MANIFEST).is_file() {
        return Ok(dir.to_path_buf());
    }
    let entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && name != "__MACOSX"
        })
        .map(|e| e.path())
        .collect();
    match entries.as_slice() {
        [one] if one.is_dir() && one.join(layout::MANIFEST).is_file() => Ok(one.clone()),
        _ => Err(format!(
            "no {} at its top or in its one folder",
            layout::MANIFEST
        )),
    }
}

/// Copies the folder `from` to `to` (which must not exist). A link inside
/// refuses the copy: a pack's folder is plain files.
pub fn copy_folder(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let entries = std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let target = to.join(entry.file_name());
        if kind.is_symlink() {
            return Err(format!("{} is a link", entry.path().display()));
        } else if kind.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)
                .map_err(|e| format!("{}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// The user's pack folders in `user_dir` by name, hidden ones (an install
/// under way) left out.
pub fn user_folders(user_dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(user_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    out.sort();
    out
}

/// Installs the pack in `source` (a folder, or a `.zip`) into
/// `user_dir/<id>/`: unpacked and copied into a hidden folder of
/// `user_dir` first, checked there, then moved into place. `Err` holds
/// every reason it was not; nothing is left behind either way. Checked as
/// a data pack ([`check_folder`] with no world spoken): the app passes its
/// own check to [`install_checked`], which compiles a component too.
pub fn install(source: &Path, user_dir: &Path) -> Result<Installed, Vec<String>> {
    install_checked(source, user_dir, &|folder| check_folder(folder, &[]))
}

/// [`install`] with `check` deciding whether the staged folder may go in
/// (the app's: the worlds its host speaks, the component compiled and
/// compared with the manifest's `parts`).
pub fn install_checked(
    source: &Path,
    user_dir: &Path,
    check: &dyn Fn(&Path) -> Checked,
) -> Result<Installed, Vec<String>> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = user_dir.join(format!(".installing-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&staging).map_err(|e| vec![format!("{}: {e}", staging.display())])?;
    let out = install_in(source, user_dir, &staging, check);
    let _ = std::fs::remove_dir_all(&staging);
    out
}

fn install_in(
    source: &Path,
    user_dir: &Path,
    staging: &Path,
    check: &dyn Fn(&Path) -> Checked,
) -> Result<Installed, Vec<String>> {
    let one = |s: String| vec![s];
    let root = if source.is_dir() {
        let user = user_dir.canonicalize().ok();
        let src = source.canonicalize().ok();
        if let (Some(user), Some(src)) = (user, src) {
            if src.starts_with(&user) {
                return Err(one("it is in WEEP's packs folder already".to_string()));
            }
        }
        source.to_path_buf()
    } else if source.is_file() && is_zip(source) {
        let unpacked = staging.join("unpacked");
        std::fs::create_dir_all(&unpacked).map_err(|e| one(e.to_string()))?;
        unzip(source, &unpacked).map_err(one)?;
        pack_root(&unpacked).map_err(one)?
    } else if source.exists() {
        return Err(one("not a folder or a .zip".to_string()));
    } else {
        return Err(one(format!("{} is not there", source.display())));
    };
    let text = std::fs::read_to_string(root.join(layout::MANIFEST))
        .map_err(|e| one(format!("no {} ({e})", layout::MANIFEST)))?;
    let manifest = Manifest::parse(&text)
        .map_err(|e| one(format!("{}: {}", layout::MANIFEST, e.trim_end())))?;
    let id = manifest.id.clone();
    if !valid_id(&id) {
        return Err(one(format!(
            "the id {id:?} is not ASCII letters, digits and `-`"
        )));
    }
    let target = user_dir.join(&id);
    let old = std::fs::symlink_metadata(&target).ok();
    if old.as_ref().is_some_and(|m| !m.is_dir()) {
        return Err(one(format!(
            "packs/{id} is a link or a file, not a folder WEEP installed; remove it first"
        )));
    }
    let replaced = old
        .is_some()
        .then(|| std::fs::read_to_string(target.join(layout::MANIFEST)).ok())
        .flatten()
        .and_then(|text| Manifest::parse(&text).ok());
    let staged = staging.join("pack").join(&id);
    copy_folder(&root, &staged).map_err(one)?;
    let checked = check(&staged);
    if !checked.problems.is_empty() {
        return Err(checked.problems);
    }
    if old.is_some() {
        // The old version goes aside first, into the staging folder that
        // is removed after, so a failed move leaves it where it was.
        let aside = staging.join("replaced");
        std::fs::rename(&target, &aside).map_err(|e| one(not_moved(&target, &e)))?;
        if let Err(e) = std::fs::rename(&staged, &target) {
            let _ = std::fs::rename(&aside, &target);
            return Err(one(not_moved(&target, &e)));
        }
    } else {
        std::fs::rename(&staged, &target).map_err(|e| one(not_moved(&target, &e)))?;
    }
    Ok(Installed {
        id,
        notes: checked.notes,
        manifest,
        replaced,
        updated: old.is_some(),
    })
}

/// Why the pack's folder could not be moved, in words. Windows refuses to
/// move a folder while a file in it is open (in an editor, a virus scanner,
/// any program, however it shares the file) or a program from it runs:
/// "Access is denied" or a sharing violation, which say nothing of what to
/// do.
fn not_moved(target: &Path, e: &std::io::Error) -> String {
    #[cfg(windows)]
    {
        // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        if matches!(e.raw_os_error(), Some(5 | 32 | 33)) {
            return format!(
                "{} is in use: a file in it is open in another program, or a program from it \
                 runs. Close it, then install again; the installed version is unchanged \
                 (Windows: {e})",
                target.display()
            );
        }
    }
    format!("{}: {e}", target.display())
}

/// Whether `path` names a `.zip`, by its extension.
pub fn is_zip(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// Removes the user's pack `id` from `user_dir`: its folder, or the link
/// that stands for it (never what the link points to).
pub fn remove(user_dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(format!("{id:?} is not a pack id"));
    }
    let path = user_dir.join(id);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let done = if meta.file_type().is_symlink() || meta.is_file() {
        std::fs::remove_file(&path)
    } else {
        std::fs::remove_dir_all(&path)
    };
    done.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const MANIFEST: &str = "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n";
    const ROWS: &str = "[[language]]\nid = \"zig\"\nname = \"Zig\"\nextensions = [\"zig\"]\n";

    fn write_pack(dir: &Path, manifest: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("languages.toml"), ROWS).unwrap();
    }

    fn zip_of(path: &Path, entries: &[(&str, &str)]) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, text) in entries {
            if name.ends_with('/') {
                zip.add_directory(*name, opts).unwrap();
            } else {
                zip.start_file(*name, opts).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    #[test]
    fn an_entry_outside_the_folder_has_no_path() {
        assert_eq!(
            entry_path("zig/pack.toml"),
            Some(PathBuf::from("zig/pack.toml"))
        );
        assert_eq!(entry_path("./a//b"), Some(PathBuf::from("a/b")));
        assert_eq!(entry_path("a\\b"), Some(PathBuf::from("a/b")));
        for bad in [
            "../x",
            "a/../../x",
            "/etc/passwd",
            "\\x",
            "C:/x",
            "c:x",
            "a/b:stream",
            "a\0b",
            "",
            "./",
        ] {
            assert_eq!(entry_path(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_folder_is_installed_checked_and_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("somewhere/zig-pack");
        write_pack(&src, MANIFEST);
        let user = tmp.path().join("config/packs");
        let done = install(&src, &user).unwrap();
        assert_eq!(done.id, "zig");
        assert!(user.join("zig/pack.toml").is_file());
        assert_eq!(
            user_folders(&user),
            vec!["zig".to_string()],
            "no staging left"
        );
        assert!(!done.updated && done.replaced.is_none() && !done.widens());
        remove(&user, "zig").unwrap();
        assert!(!user.join("zig").exists());
        assert!(remove(&user, "../x").is_err());
    }

    #[test]
    fn a_pack_installed_over_itself_is_updated_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("packs");
        let src = tmp.path().join("v1");
        write_pack(&src, MANIFEST);
        std::fs::write(src.join("old-only.txt"), "x").unwrap();
        install(&src, &user).unwrap();
        // The same capabilities: an update, nothing more asked for.
        let v2 = tmp.path().join("v2");
        write_pack(&v2, &MANIFEST.replace("0.2.0", "0.3.0"));
        let done = install(&v2, &user).unwrap();
        assert!(done.updated);
        assert_eq!(done.replaced.as_ref().unwrap().version, "0.2.0");
        assert_eq!(done.manifest.version, "0.3.0");
        assert!(!done.widens());
        let text = std::fs::read_to_string(user.join("zig/pack.toml")).unwrap();
        assert!(text.contains("0.3.0"));
        assert!(!user.join("zig/old-only.txt").exists(), "replaced whole");
        assert_eq!(user_folders(&user), vec!["zig".to_string()]);
        // One that asks for more widens.
        let v3 = tmp.path().join("v3");
        write_pack(
            &v3,
            &format!(
                "{}[capabilities]\nreadDocument = true\n",
                MANIFEST.replace("0.2.0", "0.4.0")
            ),
        );
        let done = install(&v3, &user).unwrap();
        assert!(done.updated && done.widens());
        // One that fails its check leaves the installed one as it was.
        let bad = tmp.path().join("bad");
        write_pack(&bad, "id = \"zig\"\nname = \"Zig\"\nversion = \"1\"\n");
        assert!(install(&bad, &user).is_err());
        let text = std::fs::read_to_string(user.join("zig/pack.toml")).unwrap();
        assert!(text.contains("0.4.0"), "{text}");
        assert_eq!(user_folders(&user), vec!["zig".to_string()]);
        // A link in its place is not replaced.
        #[cfg(unix)]
        {
            remove(&user, "zig").unwrap();
            std::os::unix::fs::symlink(&src, user.join("zig")).unwrap();
            let why = install(&v2, &user).unwrap_err();
            assert!(why[0].contains("link"), "{why:?}");
            assert!(src.join("old-only.txt").exists());
        }
    }

    /// Windows: an update in place while a file of the installed folder is
    /// open is refused in words, the old version kept; closed, it goes in.
    #[cfg(windows)]
    #[test]
    fn an_update_over_a_folder_in_use_says_so_and_keeps_the_old_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("packs");
        let v1 = tmp.path().join("v1");
        write_pack(&v1, MANIFEST);
        install(&v1, &user).unwrap();
        let v2 = tmp.path().join("v2");
        write_pack(&v2, &MANIFEST.replace("0.2.0", "0.3.0"));
        // FILE_SHARE_READ | FILE_SHARE_WRITE, no FILE_SHARE_DELETE.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(user.join("zig").join("languages.toml"))
            .unwrap();
        let why = install(&v2, &user).unwrap_err();
        assert!(
            why[0].contains("is in use") && why[0].contains("install again"),
            "{why:?}"
        );
        eprintln!("{}", why[0]);
        let text = std::fs::read_to_string(user.join("zig/pack.toml")).unwrap();
        assert!(text.contains("0.2.0"), "{text}");
        assert_eq!(user_folders(&user), vec!["zig".to_string()]);
        // Opened sharing its deletion (as Rust's own `File::open` does), it
        // is refused all the same: Windows moves no folder with a file in it
        // open.
        drop(held);
        let shared = std::fs::File::open(user.join("zig").join("languages.toml")).unwrap();
        assert!(install(&v2, &user).unwrap_err()[0].contains("is in use"));
        drop(shared);
        assert!(install(&v2, &user).unwrap().updated);
        let text = std::fs::read_to_string(user.join("zig/pack.toml")).unwrap();
        assert!(text.contains("0.3.0"), "{text}");
    }

    #[test]
    fn a_pack_that_fails_its_check_is_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("bad");
        write_pack(&src, "id = \"zig\"\nname = \"Zig\"\nversion = \"1\"\n");
        let user = tmp.path().join("packs");
        let why = install(&src, &user).unwrap_err();
        assert!(
            why.iter().any(|w| w.contains("major.minor.patch")),
            "{why:?}"
        );
        assert!(user_folders(&user).is_empty());
        let none = install(&tmp.path().join("nothing"), &user).unwrap_err();
        assert!(none[0].contains("not there"), "{none:?}");
    }

    #[test]
    fn a_zip_is_unpacked_from_its_folder_or_its_top() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("packs");
        let wrapped = tmp.path().join("wrapped.zip");
        zip_of(
            &wrapped,
            &[
                ("zig-0.2.0/", ""),
                ("zig-0.2.0/pack.toml", MANIFEST),
                ("zig-0.2.0/languages.toml", ROWS),
                ("__MACOSX/._pack.toml", "x"),
            ],
        );
        assert_eq!(install(&wrapped, &user).unwrap().id, "zig");
        remove(&user, "zig").unwrap();
        let flat = tmp.path().join("flat.ZIP");
        zip_of(&flat, &[("pack.toml", MANIFEST), ("languages.toml", ROWS)]);
        assert_eq!(install(&flat, &user).unwrap().id, "zig");
        assert_eq!(user_folders(&user), vec!["zig".to_string()]);
    }

    /// Windows: entries named with backslashes, a drive, a share or a name
    /// Windows would shorten to `..` refuse the archive.
    #[cfg(windows)]
    #[test]
    fn a_zip_with_windows_escapes_is_refused_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("packs");
        for (k, bad) in [
            "..\\escaped.txt",
            "sub\\..\\..\\escaped.txt",
            "C:\\escaped.txt",
            "C:escaped.txt",
            "\\\\server\\share\\escaped.txt",
            "\\escaped.txt",
            "sub\\...\\escaped.txt",
            "sub/.. /escaped.txt",
        ]
        .iter()
        .enumerate()
        {
            let evil = tmp.path().join(format!("evil{k}.zip"));
            zip_of(
                &evil,
                &[
                    ("pack.toml", MANIFEST),
                    ("languages.toml", ROWS),
                    (bad, "x"),
                ],
            );
            let why = install(&evil, &user).unwrap_err();
            assert!(why[0].contains("outside"), "{bad:?}: {why:?}");
            assert!(!tmp.path().join("escaped.txt").exists(), "{bad:?}");
            assert!(user_folders(&user).is_empty(), "{bad:?}");
        }
        // A backslash inside the folder is a separator, not an escape.
        let fine = tmp.path().join("fine.zip");
        zip_of(
            &fine,
            &[("zig\\pack.toml", MANIFEST), ("zig\\languages.toml", ROWS)],
        );
        assert_eq!(install(&fine, &user).unwrap().id, "zig");
        assert!(user.join("zig").join("languages.toml").is_file());
    }

    #[test]
    fn a_zip_reaching_outside_is_refused_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("packs");
        let evil = tmp.path().join("evil.zip");
        zip_of(
            &evil,
            &[
                ("pack.toml", MANIFEST),
                ("languages.toml", ROWS),
                ("../escaped.txt", "x"),
            ],
        );
        let why = install(&evil, &user).unwrap_err();
        assert!(why[0].contains("outside"), "{why:?}");
        assert!(!tmp.path().join("escaped.txt").exists());
        assert!(user_folders(&user).is_empty());
        let not_zip = tmp.path().join("pack.tar");
        std::fs::write(&not_zip, "x").unwrap();
        assert!(install(&not_zip, &user).unwrap_err()[0].contains(".zip"));
        let broken = tmp.path().join("broken.zip");
        std::fs::write(&broken, "not a zip").unwrap();
        assert!(install(&broken, &user).unwrap_err()[0].contains("not a .zip"));
    }
}
