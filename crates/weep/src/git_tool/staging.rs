//! Both Git panels and the diff editor write to the same index. Serialize
//! the user's requests off the UI thread, without spawning a Git process
//! for every background refresh while several files are being checked.

use super::*;
use std::collections::VecDeque;
use std::sync::Arc;
use weep_git::{Change, IndexDiff};

#[derive(Clone, Debug)]
pub(crate) enum IndexEdit {
    Files {
        entries: Arc<[StatusEntry]>,
        staged: bool,
    },
    Hunk {
        entry: StatusEntry,
        change: Change,
        shown: Arc<IndexDiff>,
        untracked_text: Option<Arc<str>>,
    },
}

impl IndexEdit {
    pub(super) fn files(entries: Vec<StatusEntry>, staged: bool) -> Self {
        Self::Files {
            entries: entries.into(),
            staged,
        }
    }

    pub(crate) fn toggle(entries: Vec<StatusEntry>) -> Self {
        let staged = !entries.iter().all(StatusEntry::fully_staged);
        Self::files(entries, staged)
    }

    fn run(&self, repo: &Repo) -> anyhow::Result<()> {
        match self {
            Self::Files { entries, staged } => {
                let rows = entries.iter().collect::<Vec<_>>();
                repo.set_staging(&rows, *staged)
            }
            Self::Hunk {
                entry,
                change,
                shown,
                untracked_text,
            } => repo.toggle_hunk(entry, change, shown, untracked_text.as_deref()),
        }
    }
}

#[derive(Default)]
pub(super) struct IndexEdits {
    pending: VecDeque<IndexEdit>,
    /// A snapshot started before an edit cannot replace its result.
    pub(super) generation: u64,
}

impl IndexEdits {
    pub(super) fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn push(&mut self, edit: IndexEdit) -> bool {
        self.pending.push_back(edit);
        self.generation = self.generation.wrapping_add(1);
        self.pending.len() == 1
    }
}

impl GitTool {
    pub(crate) fn writing(&self) -> bool {
        self.commit_busy || self.index_edits.busy()
    }

    pub(crate) fn stage(&mut self, edit: IndexEdit, cx: &mut Context<Self>) {
        if self.commit_busy {
            self.report(
                Err("Wait for the current Git operation to finish.".into()),
                cx,
            );
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.index_edits.push(edit) {
            self.error = None;
            self.write_next(repo, cx);
            cx.notify();
        }
    }

    fn write_next(&mut self, repo: Repo, cx: &mut Context<Self>) {
        let Some(edit) = self.index_edits.pending.front().cloned() else {
            // A card can outlive the snapshot it displayed, including on
            // an error. Read the actual disk and index after the last edit.
            cx.emit(GitToolEvent::Changed);
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let (repo, result) = cx
                .background_spawn(async move {
                    let result = edit.run(&repo);
                    (repo, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.index_edits.pending.pop_front();
                if let Err(e) = result {
                    this.fail(e, cx);
                }
                this.write_next(repo, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, staged: bool, unstaged: bool) -> StatusEntry {
        StatusEntry {
            path: path.into(),
            old_path: None,
            staged,
            unstaged,
            status: Status::Modified,
        }
    }

    #[test]
    fn fast_clicks_preserve_file_order_and_the_checkbox_intent() {
        let mut edits = IndexEdits::default();
        let initial = edits.generation;
        assert!(edits.push(IndexEdit::toggle(vec![row("add", true, true)])));
        assert!(!edits.push(IndexEdit::toggle(vec![row("remove", true, false)])));
        assert_ne!(edits.generation, initial);
        for (path, stage) in [("add", true), ("remove", false)] {
            let IndexEdit::Files { entries, staged } = edits.pending.pop_front().unwrap() else {
                panic!()
            };
            assert_eq!(entries[0].path, PathBuf::from(path));
            assert_eq!(staged, stage);
        }
        assert!(!edits.busy());
    }

    #[test]
    fn the_panel_and_diff_share_the_same_relative_order_with_conflicts_first() {
        let mut entries = ["root/src/A", "root/Docs/Z", "root/notes/B", "root/z"]
            .map(|path| row(path, false, true));
        entries[3].status = Status::Conflict;
        sort_changes(&mut entries, std::path::Path::new("root"));
        assert_eq!(
            entries.map(|e| e.path),
            ["root/z", "root/Docs/Z", "root/notes/B", "root/src/A"].map(PathBuf::from)
        );
    }
}
