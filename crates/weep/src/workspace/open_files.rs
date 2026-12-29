//! Keep edits to a file in its open buffer, even if it has another name.

use super::{closing, Document, Workspace};
use anyhow::{ensure, Result};
use gpui::Context;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use weep_search::watch::FileId;

#[derive(Hash, Eq, PartialEq)]
enum FileKey {
    Number(u64, u64),
    Path(PathBuf),
}

impl FileKey {
    fn of(path: &Path) -> Self {
        match FileId::read(path).and_then(FileId::number) {
            Some((volume, index)) => FileKey::Number(volume, index),
            None => FileKey::Path(closing::canonical(path)),
        }
    }
}

enum OpenFile {
    Local(PathBuf),
    Aliased,
    EditedElsewhere,
}

/// A second name for an open file must not turn a buffer edit into a disk write.
#[derive(Default)]
pub(super) struct OpenFiles(HashMap<FileKey, OpenFile>);

impl OpenFiles {
    fn local(&mut self, path: &Path) {
        self.0
            .entry(FileKey::of(path))
            .and_modify(|access| *access = OpenFile::Aliased)
            .or_insert_with(|| OpenFile::Local(path.to_owned()));
    }

    fn protect(&mut self, path: &Path) {
        self.0.insert(FileKey::of(path), OpenFile::EditedElsewhere);
    }

    pub(super) fn check(&self, path: &Path) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        match self.0.get(&FileKey::of(path)) {
            None => Ok(()),
            Some(OpenFile::Local(name)) if name == path => Ok(()),
            Some(OpenFile::EditedElsewhere) => anyhow::bail!("Unsaved edits in another window"),
            _ => anyhow::bail!("File is open under another name"),
        }
    }
}

impl Workspace {
    pub(super) fn open_files(&self, cx: &Context<Self>) -> OpenFiles {
        let mut files = OpenFiles::default();
        for doc in &self.documents {
            if let Some(path) = &doc.read(cx).path {
                files.local(path);
            }
        }
        for doc in closing::documents_elsewhere(cx.entity_id(), cx).filter(|doc| doc.is_dirty()) {
            if let Some(path) = &doc.path {
                files.protect(path);
            }
        }
        files
    }

    pub(super) fn editable_text(doc: &Document) -> Result<String> {
        ensure!(
            !doc.is_read_only() && doc.too_big().is_none(),
            "File is read-only"
        );
        ensure!(
            !doc.conflict && !doc.disk_changed() && !doc.is_gone(),
            "File changed on disk"
        );
        Ok(doc.buffer.text())
    }
}

pub(super) fn entry_type(path: &Path) -> Result<fs::FileType> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protect_aliases_and_edits_in_other_windows() {
        let dir = tempfile::tempdir().unwrap();
        let name = dir.path().join("file");
        let alias = dir.path().join("alias");
        let other = dir.path().join("other");
        std::fs::write(&name, "price").unwrap();
        std::fs::write(&other, "price").unwrap();
        std::fs::hard_link(&name, &alias).unwrap();

        let mut files = OpenFiles::default();
        files.local(&name);
        assert!(files.check(&name).is_ok());
        assert!(files.check(&alias).is_err());
        assert!(files.check(&other).is_ok());

        files.local(&alias);
        assert!(files.check(&name).is_err());
        assert!(files.check(&alias).is_err());

        let mut files = OpenFiles::default();
        files.local(&name);
        files.protect(&alias);
        assert!(files.check(&name).is_err());
        assert!(files.check(&alias).is_err());
        assert!(files.check(&other).is_ok());
    }
}
