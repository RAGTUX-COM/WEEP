//! Apply the matches listed by Text Search and the Search tool.

use super::{closing, Document, Workspace};
use crate::notifications::Level;
use gpui::Context;
use weep_search::{FileMatches, GrepQuery, Replacement};

impl Workspace {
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
        let check = closing::check_other_edits(cx.entity_id(), cx);
        check(&edit.path)?;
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
        let check = closing::check_other_edits(cx.entity_id(), cx);
        for file in files {
            let replaced =
                check(&file.path).and_then(|()| self.replace_in_file(file, query, replacement, cx));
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
        let mut message = format!(
            "Replaced {count} occurrence{} in {files_changed} file{}",
            if count == 1 { "" } else { "s" },
            if files_changed == 1 { "" } else { "s" }
        );
        let level = if skipped > 0 {
            let noun = if skipped == 1 { "file" } else { "files" };
            message.push_str(&format!(". Skipped {skipped} {noun}. {first_error}"));
            Level::Warning
        } else {
            Level::Info
        };
        self.notify(level, "Replace in Files", Some(message), cx);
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
