//! The line status of a text with unsaved edits (`editor.showLineStatus`).
//! Git's own diff is of the saved file, so the bars stood still while one
//! typed; with HEAD's text (read with the git status) the buffer is diffed
//! against it off the main thread after each edit, one diff at a time, a
//! moment after the last key. A saved text shows git's diff again.

use super::Document;
use gpui::{AppContext, Context, Task};
use std::sync::Arc;
use std::time::Duration;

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

impl LineStatus {
    /// Whether the buffer's own diff can be made.
    pub(super) fn follows(&self) -> bool {
        self.head.is_some()
    }
}

impl Document {
    /// HEAD's text of the file, read with the git status.
    pub fn set_head_text(&mut self, head: Option<Arc<str>>, cx: &mut Context<Self>) {
        if self.line_status.head != head {
            self.line_status.head = head;
            self.line_status.version = None;
            if self.is_dirty() {
                self.schedule_line_status(cx);
            }
        }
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
                doc.line_status.version = Some(version);
                // Also for a text undone back to the saved one: its last
                // diff was of the edits.
                if doc.hunks != hunks {
                    doc.hunks = hunks;
                    cx.emit(super::DocumentEvent::StatusChanged);
                    cx.notify();
                }
                doc.schedule_line_status(cx);
            })
            .ok();
        }));
    }
}
