use super::{file_delete, file_rename, Workspace};
use crate::actions::{Copy, Cut, Paste};
use anyhow::{ensure, Context as _, Result};
use gpui::{App, AppContext, ClipboardEntry, ClipboardItem, Context, Focusable, Global, Window};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Operation {
    Cut,
    Copy,
}

#[derive(Default)]
pub(crate) struct FileClipboard {
    local: Option<(ClipboardItem, Operation, Vec<PathBuf>)>,
    #[cfg(windows)]
    sequence: u32,
}

impl Global for FileClipboard {}

fn next_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "weep-files-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

impl FileClipboard {
    fn cut_paths(&self) -> Option<&[PathBuf]> {
        match &self.local {
            Some((_, Operation::Cut, paths)) => Some(paths),
            _ => None,
        }
    }

    pub(crate) fn is_cut(&self, path: &Path) -> bool {
        self.cut_paths().is_some_and(|paths| {
            let end = paths.partition_point(|p| p.as_path() <= path);
            paths[..end].last().is_some_and(|p| path.starts_with(p))
        })
    }

    pub(crate) fn cancel_cut(&mut self) -> bool {
        if self.cut_paths().is_none() {
            return false;
        }
        self.local = None;
        true
    }

    fn write(&mut self, operation: Operation, paths: Vec<PathBuf>) -> ClipboardItem {
        let paths = file_delete::roots(paths);
        let text = paths
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        let item = ClipboardItem::new_string_with_metadata(text, next_id());
        self.local = Some((item.clone(), operation, paths));
        item
    }

    fn read<'a>(
        &'a mut self,
        item: Option<&'a ClipboardItem>,
    ) -> Option<(Operation, &'a [PathBuf])> {
        self.local = self
            .local
            .take()
            .filter(|(saved, _, _)| Some(saved) == item);
        if let Some((_, operation, paths)) = &self.local {
            return Some((*operation, paths));
        }
        item?.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(files) if !files.paths().is_empty() => {
                Some((Operation::Copy, files.paths()))
            }
            _ => None,
        })
    }

    fn paste(&mut self, item: Option<&ClipboardItem>) -> Option<(Operation, Vec<PathBuf>)> {
        let (operation, paths) = self.read(item)?;
        let paths = file_delete::roots(paths.to_vec());
        if operation == Operation::Cut {
            self.local = None;
        }
        Some((operation, paths))
    }
}

#[cfg(windows)]
fn clipboard_sequence() -> u32 {
    // SAFETY: this reads a counter and takes no handles or pointers.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

#[cfg(windows)]
pub(super) fn can_paste(cx: &mut App) -> bool {
    use windows_sys::Win32::System::{DataExchange::IsClipboardFormatAvailable, Ole::CF_HDROP};

    // Opening the menu shouldn't decode a clipboard image.
    FileClipboard::refresh(cx);
    if cx
        .try_global::<FileClipboard>()
        .is_some_and(|files| files.local.is_some())
    {
        return true;
    }
    // SAFETY: CF_HDROP is a predefined format. No data is acquired here.
    unsafe { IsClipboardFormatAvailable(CF_HDROP.into()) != 0 }
}

#[cfg(not(windows))]
pub(super) fn can_paste(cx: &mut App) -> bool {
    let item = cx.read_from_clipboard();
    cx.default_global::<FileClipboard>()
        .read(item.as_ref())
        .is_some()
}

impl FileClipboard {
    pub(crate) fn refresh(cx: &mut App) {
        let Some(files) = cx.try_global::<Self>() else {
            return;
        };
        #[cfg(windows)]
        if files.local.is_some() && files.sequence != clipboard_sequence() {
            cx.global_mut::<Self>().local = None;
        }
        #[cfg(not(windows))]
        if files.cut_paths().is_some() {
            can_paste(cx);
        }
    }
}

impl Workspace {
    pub(super) fn cut_files(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.put_files(Operation::Cut, window, cx);
    }

    pub(super) fn copy_files(&mut self, _: &Copy, window: &mut Window, cx: &mut Context<Self>) {
        self.put_files(Operation::Copy, window, cx);
    }

    fn put_files(&mut self, operation: Operation, window: &Window, cx: &mut Context<Self>) {
        if !self.file_tree.read(cx).focus_handle(cx).is_focused(window) {
            cx.propagate();
            return;
        }
        let paths = self.target_files(window, cx);
        if paths.is_empty() {
            return;
        }
        let item = cx.default_global::<FileClipboard>().write(operation, paths);
        cx.write_to_clipboard(item);
        #[cfg(windows)]
        {
            cx.global_mut::<FileClipboard>().sequence = clipboard_sequence();
        }
    }

    pub(super) fn paste_files(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let tree = self.file_tree.read(cx);
        if !tree.focus_handle(cx).is_focused(window) {
            cx.propagate();
            return;
        }
        let folder = tree
            .selected_dir()
            .unwrap_or_else(|| tree.root_path().to_owned());
        #[cfg(windows)]
        if !can_paste(cx) {
            return;
        }
        let item = cx.read_from_clipboard();
        let Some((operation, paths)) = cx.default_global::<FileClipboard>().paste(item.as_ref())
        else {
            return;
        };
        if operation == Operation::Cut {
            for path in paths.iter().chain([&folder]) {
                if let Err(error) = checked_path(path) {
                    self.notify_error("Cannot move", format!("{}: {error:#}", path.display()), cx);
                    return;
                }
            }
            self.move_files(&paths, &folder, cx);
            return;
        }
        let mut occupied: Vec<_> = self
            .document_paths(cx)
            .into_iter()
            .map(Path::to_owned)
            .collect();
        let task = cx.background_spawn(async move {
            let results: Vec<_> = paths
                .iter()
                .map(|source| {
                    stage_copy(source, &folder, &mut occupied)
                        .with_context(|| source.display().to_string())
                })
                .collect();
            (folder, results)
        });
        cx.spawn(async move |this, cx| {
            let (folder, results) = task.await;
            let _ = this.update(cx, |this, cx| {
                let mut copied = Vec::new();
                for result in results {
                    match result.and_then(|copy| copy.publish(&folder, this.document_paths(cx))) {
                        Ok(path) => copied.push(path),
                        Err(error) => this.notify_error("Cannot copy", format!("{error:#}"), cx),
                    }
                }
                if !copied.is_empty() {
                    this.files_changed(cx);
                    this.file_tree
                        .update(cx, |tree, cx| tree.finish_move(&folder, &copied, cx));
                }
            });
        })
        .detach();
    }
}

fn entry_type(path: &Path) -> Result<fs::FileType> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        ensure!(
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "Unsupported link: {}",
            path.display()
        );
    }
    ensure!(
        meta.is_file() || meta.is_dir(),
        "Unsupported link or special file: {}",
        path.display()
    );
    Ok(meta.file_type())
}

fn checked_path(path: &Path) -> Result<fs::FileType> {
    ensure!(path.is_absolute(), "Expected an absolute path");
    let mut prefix = PathBuf::new();
    for part in path.components() {
        ensure!(part != Component::ParentDir, "Invalid path");
        #[cfg(windows)]
        if let Component::Normal(name) = part {
            ensure!(
                !name.as_encoded_bytes().contains(&b':'),
                "Unsupported file stream"
            );
        }
        prefix.push(part);
        if prefix.file_name().is_some() && prefix != path {
            entry_type(&prefix)?;
        }
    }
    entry_type(path)
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let mut pending = vec![(from.to_owned(), to.to_owned())];
    while let Some((from, to)) = pending.pop() {
        if entry_type(&from)?.is_dir() {
            fs::create_dir(&to)?;
            for entry in from.read_dir()? {
                let entry = entry?;
                pending.push((entry.path(), to.join(entry.file_name())));
            }
            continue;
        }
        let mut source = fs::File::open(from)?;
        let mut options = fs::File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            options.mode(source.metadata()?.permissions().mode() & 0o777);
        }
        let mut target = options.write(true).create_new(true).open(to)?;
        io::copy(&mut source, &mut target)?;
    }
    Ok(())
}

struct StagedCopy {
    temp: PathBuf,
    entry: PathBuf,
}

impl StagedCopy {
    fn publish<'a>(
        self,
        folder: &Path,
        open: impl IntoIterator<Item = &'a Path>,
    ) -> Result<PathBuf> {
        file_rename::rename(
            &self.entry,
            file_rename::Destination::Folder(folder),
            open,
            [],
        )
        .map_err(anyhow::Error::msg)
    }
}

impl Drop for StagedCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp);
    }
}

fn stage_copy(from: &Path, folder: &Path, occupied: &mut Vec<PathBuf>) -> Result<StagedCopy> {
    let name = from.file_name().context("Cannot copy the root folder")?;
    let directory = checked_path(from)?.is_dir();
    ensure!(checked_path(folder)?.is_dir(), "Select a folder");
    if directory {
        ensure!(
            !folder.canonicalize()?.starts_with(from.canonicalize()?),
            "Cannot copy a folder into itself"
        );
    }
    let mut to = folder.join(name);
    let mut n = 0;
    while to.symlink_metadata().is_ok()
        || occupied
            .iter()
            .any(|doc| doc.ancestors().any(|p| file_rename::same_entry(p, &to)))
    {
        n += 1;
        let mut next = if directory {
            name
        } else {
            from.file_stem().unwrap_or(name)
        }
        .to_owned();
        next.push(" copy");
        if n > 1 {
            next.push(format!(" {n}"));
        }
        if let Some(ext) = from.extension().filter(|_| !directory) {
            next.push(".");
            next.push(ext);
        }
        to = folder.join(next);
    }
    let temp = folder.join(format!(".{}", next_id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&temp)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&temp)?;
    let staged = StagedCopy {
        entry: temp.join(to.file_name().unwrap()),
        temp,
    };
    copy_tree(from, &staged.entry)?;
    occupied.push(to);
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> tempfile::TempDir {
        tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap()
    }

    fn copy_into(from: &Path, folder: &Path, open: &[PathBuf]) -> Result<PathBuf> {
        stage_copy(from, folder, &mut open.to_vec())?
            .publish(folder, open.iter().map(PathBuf::as_path))
    }

    #[test]
    fn only_a_matching_local_cut_can_move_once() {
        let mut files = FileClipboard::default();
        let path = PathBuf::from("src");
        let item = files.write(Operation::Cut, vec![path.join("main.rs"), path.clone()]);
        assert_eq!(FileClipboard::default().paste(Some(&item)), None);
        assert_eq!(
            files.read(Some(&item)),
            Some((Operation::Cut, std::slice::from_ref(&path)))
        );
        assert_eq!(
            files.paste(Some(&item)),
            Some((Operation::Cut, vec![path.clone()]))
        );
        assert_eq!(files.paste(Some(&item)), None);

        let cut = files.write(Operation::Cut, vec![path.clone()]);
        let text = ClipboardItem::new_string(cut.text().unwrap());
        assert_eq!(files.paste(Some(&text)), None);
        assert_eq!(files.paste(Some(&cut)), None);
        let cut = files.write(Operation::Cut, vec![path.clone()]);
        let forged = ClipboardItem::new_string_with_metadata(
            "other".into(),
            cut.metadata().unwrap().clone(),
        );
        assert_eq!(files.paste(Some(&forged)), None);
        let copy = files.write(Operation::Copy, vec![path.clone()]);
        for _ in 0..2 {
            assert_eq!(
                files.paste(Some(&copy)),
                Some((Operation::Copy, vec![path.clone()]))
            );
        }
    }

    #[test]
    fn a_cancelled_cut_cannot_move_files_and_does_not_cancel_copy() {
        let mut files = FileClipboard::default();
        let paths = vec![PathBuf::from("src/item"), PathBuf::from("tests")];
        let cut = files.write(Operation::Cut, paths.clone());
        assert!(files.is_cut(Path::new("src/item")));
        assert!(files.is_cut(Path::new("tests/sub/item")));
        assert!(!files.is_cut(Path::new("src")));
        assert!(!files.is_cut(Path::new("tests2")));
        assert!(files.cancel_cut());
        assert_eq!(files.paste(Some(&cut)), None);
        assert!(!files.cancel_cut());
        let copy = files.write(Operation::Copy, paths.clone());
        assert!(!files.is_cut(Path::new("tests")));
        assert!(!files.cancel_cut());
        assert_eq!(files.paste(Some(&copy)), Some((Operation::Copy, paths)));
    }

    #[test]
    fn an_external_file_list_can_only_copy() {
        let mut files = FileClipboard::default();
        let path = std::env::temp_dir().join("notes");
        let mut item = files.write(Operation::Cut, vec![path.clone()]);
        item.entries
            .push(gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                vec![path.clone()].into(),
            )));
        assert_eq!(
            files.paste(Some(&item)),
            Some((Operation::Copy, vec![path]))
        );
        item.entries.pop();
        assert_eq!(files.paste(Some(&item)), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_named_stream_is_not_a_file_selection() {
        let dir = tempdir();
        let file = dir.path().join("notes");
        fs::write(&file, "keep").unwrap();
        assert!(checked_path(&dir.path().join("notes::$DATA")).is_err());
    }

    #[test]
    fn duplicate_keeps_the_extension_and_avoids_existing_and_unsaved_files() {
        let dir = tempdir();
        let source = dir.path().join("notes.txt");
        fs::write(&source, [0, 255]).unwrap();
        let first = copy_into(&source, dir.path(), &[]).unwrap();
        assert_eq!(first, dir.path().join("notes copy.txt"));
        fs::write(&first, "keep").unwrap();
        let open = dir.path().join("notes copy 2.txt");
        let next = copy_into(&source, dir.path(), std::slice::from_ref(&open)).unwrap();
        assert_eq!(next, dir.path().join("notes copy 3.txt"));
        assert_eq!(fs::read(next).unwrap(), [0, 255]);
        assert!(!open.exists());
        assert_eq!(fs::read_to_string(first).unwrap(), "keep");
        assert_eq!(fs::read(source).unwrap(), [0, 255]);
    }

    #[test]
    fn folder_copies_keep_hidden_and_empty_entries_and_avoid_open_descendants() {
        let dir = tempdir();
        let source = dir.path().join("src.v1");
        let nested = source.join("empty");
        let folder = dir.path().join("other");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(source.join(".config"), "value").unwrap();
        assert!(copy_into(&source, &source, &[]).is_err());
        assert!(copy_into(&source, &nested, &[]).is_err());
        assert_eq!(nested.read_dir().unwrap().count(), 0);
        let open = folder.join("src.v1/draft");
        let copy = copy_into(&source, &folder, &[open]).unwrap();
        assert_eq!(copy, folder.join("src.v1 copy"));
        assert!(!folder.join("src.v1").exists());
        assert!(copy.join("empty").is_dir());
        assert_eq!(fs::read_to_string(copy.join(".config")).unwrap(), "value");
        assert!(source.join(".config").is_file());
    }

    #[test]
    fn copying_between_folders_keeps_the_name_and_never_merges() {
        let dir = tempdir();
        let source = dir.path().join("src");
        let folder = dir.path().join("other");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(source.join("a"), "one").unwrap();
        let first = copy_into(&source, &folder, &[]).unwrap();
        assert_eq!(first, folder.join("src"));
        fs::write(source.join("a"), "two").unwrap();
        let second = copy_into(&source, &folder, &[]).unwrap();
        assert_eq!(second, folder.join("src copy"));
        assert_eq!(fs::read_to_string(first.join("a")).unwrap(), "one");
        assert_eq!(fs::read_to_string(second.join("a")).unwrap(), "two");
    }

    #[test]
    fn a_document_opened_while_copying_keeps_its_unsaved_path() {
        let dir = tempdir();
        let source = dir.path().join("source");
        let folder = dir.path().join("other");
        fs::create_dir(&folder).unwrap();
        fs::write(&source, "old").unwrap();
        let staged = stage_copy(&source, &folder, &mut Vec::new()).unwrap();
        let draft = folder.join("source");
        assert!(staged.publish(&folder, [draft.as_path()]).is_err());
        assert_eq!(folder.read_dir().unwrap().count(), 0);
        assert_eq!(fs::read_to_string(&source).unwrap(), "old");
    }

    #[test]
    fn a_batch_reserves_unique_names_and_leaves_late_arrivals_alone() {
        let dir = tempdir();
        let source = dir.path().join("source");
        let folder = dir.path().join("other");
        fs::create_dir(&folder).unwrap();
        fs::write(&source, "old").unwrap();
        let mut occupied = Vec::new();
        let first = stage_copy(&source, &folder, &mut occupied).unwrap();
        let second = stage_copy(&source, &folder, &mut occupied).unwrap();
        let late = folder.join("source");
        fs::write(&late, "new").unwrap();
        assert!(first.publish(&folder, []).is_err());
        let copy = second.publish(&folder, []).unwrap();
        assert_eq!(copy, folder.join("source copy"));
        assert_eq!(fs::read_to_string(copy).unwrap(), "old");
        assert_eq!(fs::read_to_string(late).unwrap(), "new");
        assert_eq!(folder.read_dir().unwrap().count(), 2);
    }

    #[test]
    fn a_link_never_reads_or_writes_outside_the_selected_folders() {
        let dir = tempdir();
        let source = dir.path().join("src");
        let link = source.join("link");
        let other = dir.path().join("other");
        let target = dir.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        fs::create_dir_all(other.join("nested")).unwrap();
        fs::write(other.join("file"), "keep").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, &link).unwrap();
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_dir(&other, &link) {
            if error.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{error}");
        }
        assert!(copy_into(&source, &target, &[]).is_err());
        assert!(copy_into(&link, &target, &[]).is_err());
        assert!(copy_into(&link.join("file"), &target, &[]).is_err());
        assert!(copy_into(&other.join("file"), &link.join("nested"), &[]).is_err());
        assert_eq!(target.read_dir().unwrap().count(), 0);
        assert_eq!(other.join("nested").read_dir().unwrap().count(), 0);
        assert_eq!(fs::read_to_string(other.join("file")).unwrap(), "keep");
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_aborts_a_folder_copy_without_leaving_partial_files() {
        let dir = tempdir();
        let source = dir.path().join("src");
        fs::create_dir(&source).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(source.join("sock")).unwrap();
        assert!(copy_into(&source, dir.path(), &[]).is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }

    #[test]
    fn a_cut_pasted_in_place_keeps_the_file() {
        let dir = tempdir();
        let source = dir.path().join("source");
        fs::write(&source, "keep").unwrap();
        let mut files = FileClipboard::default();
        let item = files.write(Operation::Cut, vec![source.clone()]);
        assert_eq!(fs::read_to_string(&source).unwrap(), "keep");
        let Some((Operation::Cut, paths)) = files.paste(Some(&item)) else {
            panic!()
        };
        use super::super::file_rename::{rename, Destination};
        assert_eq!(
            rename(&paths[0], Destination::Folder(dir.path()), [], []).unwrap(),
            source
        );
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        assert_eq!(fs::read_to_string(source).unwrap(), "keep");
    }
}
