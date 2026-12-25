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

    /// Unstage only changes the index. Add must not silently take a
    /// different version from disk than the one the user is editing.
    pub(crate) fn reads_file(&self, path: &std::path::Path) -> bool {
        let matches = |e: &StatusEntry| {
            e.path == path
                || (cfg!(windows)
                    && e.path.iter().count() == path.iter().count()
                    && e.path
                        .iter()
                        .zip(path)
                        .all(|(a, b)| a.eq_ignore_ascii_case(b)))
        };
        match self {
            Self::Files { entries, staged } => *staged && entries.iter().any(matches),
            Self::Hunk { entry, .. } => matches(entry),
        }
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
pub(super) struct GitWrites {
    pending: VecDeque<IndexEdit>,
    /// Commit, checkout, reset and sync all need a stable branch and index.
    exclusive: bool,
    /// A snapshot started before an edit cannot replace its result.
    pub(super) generation: u64,
}

impl GitWrites {
    pub(super) fn busy(&self) -> bool {
        self.exclusive || !self.pending.is_empty()
    }

    fn begin(&mut self) -> bool {
        if self.busy() {
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.exclusive = true;
        true
    }

    fn push(&mut self, edit: IndexEdit) -> bool {
        self.pending.push_back(edit);
        self.generation = self.generation.wrapping_add(1);
        self.pending.len() == 1
    }
}

impl GitTool {
    pub(crate) fn writing(&self) -> bool {
        self.writes.busy()
    }

    pub(crate) fn begin_exclusive(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.writes.begin() {
            return false;
        }
        cx.notify();
        true
    }

    pub(crate) fn end_exclusive(&mut self, cx: &mut Context<Self>) {
        self.writes.exclusive = false;
        cx.notify();
    }

    pub(crate) fn stage(&mut self, edit: IndexEdit, cx: &mut Context<Self>) {
        if self.writes.exclusive {
            self.report(
                Err("Wait for the current Git operation to finish.".into()),
                cx,
            );
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.writes.push(edit) {
            self.error = None;
            self.write_next(repo, cx);
            cx.notify();
        }
    }

    fn write_next(&mut self, repo: Repo, cx: &mut Context<Self>) {
        let Some(edit) = self.writes.pending.front().cloned() else {
            // A card can outlive the snapshot it displayed, including on
            // an error. Read the actual disk and index after the last edit.
            cx.emit(GitToolEvent::IndexChanged);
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
                this.writes.pending.pop_front();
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
    fn staging_checks_unsaved_edits_for_the_whole_selection_but_only_its_paths() {
        let files = vec![row("a", true, false), row("b", false, true)];
        let add = IndexEdit::toggle(files.clone());
        assert!(add.reads_file("a".as_ref()));
        assert!(add.reads_file("b".as_ref()));
        assert!(!add.reads_file("c".as_ref()));
        assert!(!IndexEdit::files(files, false).reads_file("a".as_ref()));
        assert_eq!(add.reads_file("A".as_ref()), cfg!(windows));
    }

    #[test]
    fn checkout_and_commit_do_not_race_index_edits_or_each_other() {
        let mut writes = GitWrites::default();
        writes.push(IndexEdit::toggle(vec![row("a", true, false)]));
        assert!(!writes.begin());
        writes.pending.pop_front();
        let before = writes.generation;
        assert!(writes.begin());
        assert_ne!(before, writes.generation);
        assert!(writes.busy());
        assert!(!writes.begin());
    }

    #[test]
    fn fast_clicks_preserve_file_order_and_the_checkbox_intent() {
        let mut edits = GitWrites::default();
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
