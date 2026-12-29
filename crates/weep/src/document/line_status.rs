//! The line status of a text with unsaved edits (`editor.showLineStatus`).
//! Git's own diff is of the saved file, so the bars stood still while one
//! typed; with HEAD's text (read with the git status) the buffer is diffed
//! against it off the main thread after each edit, one diff at a time, a
//! moment after the last key. A saved text shows git's diff again.

use super::{Document, DocumentEvent};
use gpui::{AppContext, Context, Task};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;
use weep_git::Hunk;

/// How long after an edit the buffer is diffed (an estimate: past a burst
/// of typing, before the eye waits for it).
const AFTER_EDIT: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(super) struct LineStatus {
    /// HEAD's text of the file; none for a file HEAD has not, or with the
    /// line status off.
    head: Option<Arc<str>>,
    task: Option<Task<()>>,
    /// The buffer version the hunks were last made for.
    version: Option<u64>,
}

impl Document {
    pub(super) fn reset_line_status(&mut self, head: Option<Arc<str>>) {
        self.line_status = LineStatus {
            head,
            ..Default::default()
        };
        self.hunks = Arc::default();
    }

    /// HEAD's text of the file, read with the git status.
    pub fn set_head_text(&mut self, head: Option<Arc<str>>, cx: &mut Context<Self>) {
        if self.line_status.head == head {
            return;
        }
        let had_hunks = !self.hunks.is_empty();
        self.reset_line_status(head);
        if had_hunks {
            cx.emit(DocumentEvent::StatusChanged);
            cx.notify();
        }
        if self.is_dirty() {
            self.schedule_line_status(cx);
        }
    }

    /// Git's diff of the saved file. Unsaved edits use the buffer's own diff.
    pub fn set_hunks(&mut self, hunks: Vec<Hunk>, cx: &mut Context<Self>) {
        if self.is_dirty() && self.line_status.head.is_some() {
            self.schedule_line_status(cx);
            return;
        }
        self.line_status.task = None;
        self.show_hunks(self.buffer.version(), hunks, cx);
    }

    fn show_hunks(&mut self, version: u64, hunks: Vec<Hunk>, cx: &mut Context<Self>) {
        if version != self.buffer.version() {
            return;
        }
        let current = self.line_status.version.replace(version) == Some(version);
        if *self.hunks != hunks || (!current && !hunks.is_empty()) {
            self.hunks = hunks.into();
            cx.emit(DocumentEvent::StatusChanged);
            cx.notify();
        }
    }

    pub fn current_hunk(&self, ix: usize) -> Option<&Hunk> {
        self.hunks
            .get(ix)
            .filter(|_| self.line_status.version == Some(self.buffer.version()))
    }

    pub fn unsaved_diff(&self) -> Option<(String, String)> {
        if !self.is_dirty() {
            return None;
        }
        let head = self.line_status.head.as_deref()?;
        Some((
            weep_text::normalise_endings(head).into_owned(),
            self.buffer.text(),
        ))
    }

    pub fn can_revert_hunk(&self, ix: usize) -> bool {
        self.line_status.head.is_some() && self.too_big.is_none() && self.current_hunk(ix).is_some()
    }

    /// One replacement for the view's cursor, which records the undo step.
    pub fn hunk_edit(&self, ix: usize) -> Option<(Range<usize>, String)> {
        if !self.can_revert_hunk(ix) {
            return None;
        }
        let hunk = &self.hunks[ix];
        // Git counts only LF. Rope rows also break on a bare CR and Unicode separators.
        let breaks = self
            .buffer
            .rope()
            .chars()
            .enumerate()
            .filter_map(|(i, c)| (c == '\n').then_some(i + 1));
        let mut starts = std::iter::once(0).chain(breaks);
        let start = starts.nth(hunk.row)?;
        let len = self.buffer.len_chars();
        let end = match hunk.rows {
            0 => start,
            n => starts.chain(std::iter::once(len)).nth(n - 1)?,
        };
        let mut old = hunk.old.join("\n");
        if !hunk.old.is_empty() && (end < len || self.line_status.head.as_ref()?.ends_with('\n')) {
            old.push('\n');
        }
        Some((start..end, old))
    }

    /// Diffs the buffer against HEAD's text soon, unless a diff is on its
    /// way (it asks again when it lands on an older text).
    pub(super) fn schedule_line_status(&mut self, cx: &mut Context<Self>) {
        let Some(head) = self.line_status.head.clone() else {
            return;
        };
        if self.line_status.task.is_some()
            || self.too_big.is_some()
            || self.line_status.version == Some(self.buffer.version())
        {
            return;
        }
        self.line_status.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_EDIT).await;
            let Ok((rope, version)) = this.update(cx, |doc, _| {
                (doc.buffer.rope().clone(), doc.buffer.version())
            }) else {
                return;
            };
            let hunks = cx
                .background_spawn(async move { weep_git::line_hunks(&head, &rope.to_string()) })
                .await;
            this.update(cx, |doc, cx| {
                doc.line_status.task = None;
                doc.show_hunks(version, hunks, cx);
                doc.schedule_line_status(cx);
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_settings::Settings;
    use weep_text::{normalise_endings, Cursor};

    fn diff(doc: &mut Document, head: &str) {
        doc.reset_line_status(Some(Arc::from(head)));
        doc.line_status.version = Some(doc.buffer.version());
        doc.hunks = weep_git::line_hunks(head, &doc.buffer.text()).into();
    }

    #[test]
    fn revert_expires_when_head_changes_without_an_edit() {
        let mut doc = Document::new(None, "new\nsame\nother\n", &Settings::parse("{}").unwrap());
        diff(&mut doc, "old\nsame\nlast");
        assert_eq!(doc.hunk_edit(1), Some((9..15, "last".into())));
        assert!(doc.hunk_edit(2).is_none());
        doc.reset_line_status(Some(Arc::from("new base")));
        assert!(!doc.can_revert_hunk(1));
        assert!(doc.hunk_edit(1).is_none());
    }

    #[test]
    fn revert_restores_the_final_line_and_its_terminator() {
        let settings = Settings::parse("{}").unwrap();
        for (old, new) in [
            ("", "a\n"),
            ("\n", ""),
            ("a", "a\n"),
            ("a\n", "a"),
            ("a", "a\nb"),
            ("a\nb", "a"),
            ("a\r\n", "a\r\nb"),
            ("a\r\nb", "a\r\n"),
            ("a\n\n", "a\n"),
            ("a\n", "a\n\n"),
            ("a\rb\nc", "a\rb\nd"),
        ] {
            let mut doc = Document::new(None, new, &settings);
            diff(&mut doc, old);
            let edit = doc.hunk_edit(0).unwrap();
            Cursor::new(&doc.buffer).replace_ranges_in_place(&mut doc.buffer, vec![edit]);
            assert_eq!(
                doc.buffer.text(),
                normalise_endings(old),
                "{old:?} -> {new:?}"
            );
            assert_eq!(doc.buffer.uses_crlf(), new.contains("\r\n"));
        }
    }

    #[test]
    fn revert_leaves_other_typing_and_undo_steps_alone() {
        let mut doc = Document::new(
            None,
            "я\r\nnew\r\nsame\r\nend",
            &Settings::parse("{}").unwrap(),
        );
        assert!(doc.unsaved_diff().is_none());
        let head = "я\r\n-- old\r\nsame\r\nend";
        diff(&mut doc, head);
        assert!(doc.can_revert_hunk(0));
        let mut cursor = Cursor::new(&doc.buffer);
        cursor.set_cursor(&doc.buffer, doc.buffer.len_chars());
        cursor.insert(&mut doc.buffer, "!");
        assert_eq!(
            doc.unsaved_diff(),
            Some(("я\n-- old\nsame\nend".into(), "я\nnew\nsame\nend!".into()))
        );
        assert!(doc.current_hunk(0).is_none());
        assert!(!doc.can_revert_hunk(0));
        assert!(doc.hunk_edit(0).is_none());
        diff(&mut doc, head);
        let edit = doc.hunk_edit(0).unwrap();
        assert_eq!(edit, (2..6, "-- old\n".into()));
        cursor.replace_ranges_in_place(&mut doc.buffer, vec![edit]);
        assert_eq!(doc.buffer.text_for_file(), "я\r\n-- old\r\nsame\r\nend!");
        assert_eq!(cursor.cursor(), doc.buffer.len_chars());
        cursor.insert(&mut doc.buffer, "?");
        cursor.undo(&mut doc.buffer);
        assert_eq!(doc.buffer.text(), "я\n-- old\nsame\nend!");
        cursor.undo(&mut doc.buffer);
        assert_eq!(doc.buffer.text(), "я\nnew\nsame\nend!");
        assert_eq!(cursor.cursor(), doc.buffer.len_chars());
        cursor.undo(&mut doc.buffer);
        assert_eq!(doc.buffer.text(), "я\nnew\nsame\nend");
    }
}
