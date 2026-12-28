//! Apply the matches listed by Text Search and the Search tool.

use super::{closing, Document, Workspace};
use crate::goto::GotoMode;
use crate::notifications::Level;
use gpui::Context;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use weep_search::watch::FileId;
use weep_search::{FileMatches, GrepQuery, Replacement};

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
struct OpenFiles(HashMap<FileKey, OpenFile>);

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

    fn check(&self, path: &Path) -> anyhow::Result<()> {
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
    fn open_files(&self, cx: &Context<Self>) -> OpenFiles {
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

    fn replacement_text(doc: &Document) -> anyhow::Result<String> {
        anyhow::ensure!(
            !doc.is_read_only() && doc.too_big().is_none(),
            "File is read-only"
        );
        anyhow::ensure!(
            !doc.conflict && !doc.disk_changed() && !doc.is_gone(),
            "File changed on disk"
        );
        Ok(doc.buffer.text())
    }

    pub(super) fn apply_replace_one(
        &mut self,
        edit: &Replacement,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        self.open_files(cx).check(&edit.path)?;
        self.open_path(edit.path.clone(), false, cx);
        let Some(editor) = self.editor_for_path(&edit.path, cx) else {
            anyhow::bail!("Cannot open the file for editing");
        };
        let text = Self::replacement_text(editor.read(cx).document.read(cx))?;
        let Some(range) = edit.range_in(&text) else {
            anyhow::bail!("Search results have changed");
        };
        if !edit.changes_text() {
            return Ok(());
        }
        let before = editor.read(cx).version(cx);
        editor.update(cx, |e, cx| e.replace_range(range, &edit.with, cx));
        anyhow::ensure!(
            editor.read(cx).version(cx) != before,
            "Could not edit this document"
        );
        Ok(())
    }

    /// `replace-in-path`: open documents are edited (one undo step each),
    /// the rest rewritten on disk.
    pub(super) fn apply_replace_all(
        &mut self,
        query: &GrepQuery,
        replacement: &str,
        files: &[FileMatches],
        cx: &mut Context<Self>,
    ) {
        let mut files_changed = 0;
        let mut count = 0;
        let mut skipped = 0;
        let mut first_error = String::new();
        let open = self.open_files(cx);
        for file in files {
            let replaced = open
                .check(&file.path)
                .and_then(|()| self.replace_in_file(file, query, replacement, cx));
            match replaced {
                Ok(0) => {}
                Ok(n) => {
                    count += n;
                    files_changed += 1;
                }
                Err(reason) => {
                    if skipped == 0 {
                        let name = file.path.strip_prefix(&self.root).unwrap_or(&file.path);
                        first_error = format!("{}: {reason}", name.display());
                    }
                    skipped += 1;
                }
            }
        }
        self.files_changed(cx);
        let (level, message) = replacement_summary(count, files_changed, skipped, &first_error);
        self.report_replacement(level, "Replace in Files", message, cx);
    }

    /// The popup covers the notification corner. Keep its result in the
    /// search itself as well as in the bell's history.
    pub(super) fn report_replacement(
        &mut self,
        level: Level,
        title: &'static str,
        message: String,
        cx: &mut Context<Self>,
    ) {
        let popup = self
            .goto
            .as_ref()
            .filter(|g| g.read(cx).mode() == GotoMode::TextSearch);
        if let Some(goto) = popup {
            goto.update(cx, |panel, cx| {
                panel.show_replacement(&message, level == Level::Warning, cx)
            });
        }
        self.notifications.update(cx, |notes, cx| {
            let id = notes.push(level, title, Some(message), cx);
            if popup.is_some() {
                notes.dismiss_toast(id, cx);
            }
        });
    }

    fn replace_in_file(
        &mut self,
        file: &FileMatches,
        query: &GrepQuery,
        replacement: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<usize> {
        let path = &file.path;
        let editor = self.editor_for_path(path, cx);
        let document = editor
            .as_ref()
            .map(|e| e.read(cx).document.clone())
            .or_else(|| self.open_document_for(path, cx));
        let Some(document) = document else {
            return Ok(query.replace_on_disk(file, replacement)?);
        };
        let text = Self::replacement_text(document.read(cx))?;
        let Some(changes) = query.checked_edits(file, &text, replacement) else {
            anyhow::bail!("Search results have changed");
        };
        let count = changes.count();
        if count == 0 {
            return Ok(0);
        }
        if let Some(editor) = editor {
            let edits = changes.into_char_ranges();
            let before = editor.read(cx).version(cx);
            editor.update(cx, |e, cx| e.replace_ranges(edits, cx));
            anyhow::ensure!(
                editor.read(cx).version(cx) != before,
                "Could not edit this document"
            );
        } else {
            let changed = changes.into_text();
            document.update(cx, |d, cx| d.edit(cx, |buffer| buffer.set_text(&changed)));
        }
        Ok(count)
    }
}

fn replacement_summary(count: usize, files: usize, skipped: usize, error: &str) -> (Level, String) {
    if count == 0 && skipped == 0 {
        return (Level::Info, "No changes needed".into());
    }
    let replaced = format!(
        "{count} replacement{} in {files} file{}",
        if count == 1 { "" } else { "s" },
        if files == 1 { "" } else { "s" }
    );
    if skipped == 0 {
        return (Level::Info, replaced);
    }
    let noun = if skipped == 1 { "file" } else { "files" };
    let skipped = format!("Skipped {skipped} {noun}.");
    let message = if count == 0 {
        format!("{skipped} {error}")
    } else {
        format!("{skipped} {replaced}. {error}")
    };
    (Level::Warning, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_files_are_visible_even_when_the_path_does_not_fit() {
        let reason = "src/file: File changed on disk";
        assert_eq!(
            replacement_summary(0, 0, 1, reason),
            (Level::Warning, format!("Skipped 1 file. {reason}"))
        );
        assert_eq!(
            replacement_summary(1, 1, 2, reason),
            (
                Level::Warning,
                format!("Skipped 2 files. 1 replacement in 1 file. {reason}")
            )
        );
        assert_eq!(
            replacement_summary(7, 3, 0, ""),
            (Level::Info, "7 replacements in 3 files".into())
        );
        assert_eq!(
            replacement_summary(0, 0, 0, ""),
            (Level::Info, "No changes needed".into())
        );
    }

    #[test]
    fn replacement_respects_other_views_of_the_same_file() {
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
