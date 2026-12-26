use super::*;
use crate::diff_view::RevisionTitle;
use crate::git_tool::{CommitAction, CommitKey, GitEdit};
use crate::menu::MenuEntry;
use std::sync::Arc;
use weep_git::{ResetMode, RevisionDiff};

fn comparison_title(from: &BranchStart, diff: &RevisionDiff) -> String {
    let short = |id: &str| id.chars().take(7).collect::<String>();
    let left = match (&from, diff.source_id.as_deref()) {
        (BranchStart::Commit { short_id, .. }, _) => short_id.clone(),
        (_, Some(id)) => format!("{} ({})", from.label(), short(id)),
        _ => from.label().to_string(),
    };
    let right = diff
        .target_id
        .as_deref()
        .map(short)
        .unwrap_or_else(|| "Working Tree".into());
    format!("{left} ↔ {right}")
}

struct Preview {
    root: PathBuf,
    key: CommitKey,
    path: Option<PathBuf>,
    pin: bool,
    history: bool,
}

fn preview_source(pin: bool, history: bool) -> Option<Tool> {
    (!pin).then_some(if history { Tool::History } else { Tool::Git })
}

fn initial_commit_path(path: Option<PathBuf>, diff: &RevisionDiff) -> Option<PathBuf> {
    path.or_else(|| match diff.entries.as_slice() {
        [file] => Some(file.path.clone()),
        _ => None,
    })
}

/// Holding Down in a large history should not start a git process per row.
/// There is one read in flight. Its answer can serve another click on the
/// same commit, including a different file or a double click to pin it.
#[derive(Default)]
pub(super) struct PreviewQueue {
    running: bool,
    latest: Option<Preview>,
}

impl PreviewQueue {
    fn request(&mut self, preview: Preview) -> bool {
        self.latest = Some(preview);
        !std::mem::replace(&mut self.running, true)
    }

    fn cancel(&mut self) {
        self.latest = None;
    }

    fn finish(&mut self) -> Option<Preview> {
        self.running = false;
        self.latest.take()
    }
}

impl Workspace {
    pub(super) fn commit_action(
        &mut self,
        action: &CommitAction,
        history: bool,
        cx: &mut Context<Self>,
    ) {
        match action {
            CommitAction::Open { key, path, pin } => {
                self.open_revision(key.clone(), path.clone(), *pin, history, cx);
            }
            CommitAction::Menu { key, at } => self.commit_menu(key, *at, cx),
            CommitAction::Group(at) => {
                if self.history_tool.read(cx).grouped(cx).is_none() {
                    return;
                }
                let menu = cx.new(|cx| {
                    ContextMenu::options(
                        &self.history_tool,
                        *at,
                        None,
                        |tool, cx| {
                            let Some(on) = tool.read(cx).grouped(cx) else {
                                return Vec::new();
                            };
                            let row = Self::git_option("Directory", on, cx, move |cx| {
                                tool.update(cx, |t, cx| t.set_grouped(!on, cx))
                            });
                            vec![MenuEntry::disabled("Group by"), row]
                        },
                        cx,
                    )
                });
                self.show_menu(menu, cx);
            }
            CommitAction::Edit(edit) => self.edit_git_file(edit.clone(), cx),
        }
    }

    /// The file on disk may have disappeared or become a link since the
    /// commit was selected. Check both keyboard and pencil requests here.
    pub(super) fn edit_git_file(&mut self, edit: GitEdit, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let request = self.begin_revision(cx);
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { edit.checked_path(&data) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.current_revision(request, &repo) {
                    return;
                }
                match result {
                    Ok(path) => {
                        this.open_path(path, false, cx);
                        this.focus_active_editor(cx);
                    }
                    Err(e) => this.notify_error(
                        "Cannot open file in the working tree",
                        format!("{e:#}"),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    fn open_revision(
        &mut self,
        key: CommitKey,
        path: Option<PathBuf>,
        pin: bool,
        history: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.begin_revision(cx);
        if history {
            // Keep the list at its page height while Git reads the files.
            self.history_tool
                .update(cx, |t, cx| t.show_commit(&key.id, cx));
        }
        if let Some((id, view, diff)) = self.docked.iter().find_map(|(_, tab)| {
            let TabView::Diff(view) = &tab.view else {
                return None;
            };
            let diff = view.read(cx).commit_revision(&repo.root, &key.id)?.clone();
            Some((tab.id(), view.clone(), diff))
        }) {
            self.reveal_revision(&view, &key, diff, path, history, cx);
            self.show_docked(id, preview_source(pin, history), cx);
            return;
        }
        for (p, pane) in self.panes.iter().enumerate() {
            for (ix, tab) in pane.tabs.iter().enumerate() {
                let TabView::Diff(view) = &tab.view else {
                    continue;
                };
                let Some(diff) = view.read(cx).commit_revision(&repo.root, &key.id).cloned() else {
                    continue;
                };
                let view = view.clone();
                self.reveal_revision(&view, &key, diff, path, history, cx);
                self.activate_diff(p, ix, &view, preview_source(pin, history), cx);
                return;
            }
        }
        let id = key.id.clone();
        if !self.revision_previews.request(Preview {
            root: repo.root.clone(),
            key,
            path,
            pin,
            history,
        }) {
            return;
        }
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let (id, result) = cx
                .background_spawn(async move {
                    let result = data.commit_diff(&id);
                    (id, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(Preview {
                    root,
                    key,
                    path,
                    pin,
                    history,
                }) = this.revision_previews.finish()
                else {
                    return;
                };
                if this.repo.as_ref().is_none_or(|r| r.root != root)
                    || (history && !this.history_tool.read(cx).is_selected(&key.id, cx))
                {
                    return;
                }
                if repo.root != root || key.id != id {
                    this.open_revision(key, path, pin, history, cx);
                    return;
                }
                match result {
                    Ok(diff) => {
                        let path = initial_commit_path(path, &diff);
                        let diff = Arc::new(diff);
                        let view = cx.new(|cx| {
                            DiffView::revision(
                                repo,
                                diff.clone(),
                                RevisionTitle::Commit(key.short_id.clone()),
                                cx,
                            )
                        });
                        this.reveal_revision(&view, &key, diff, path, history, cx);
                        if this.can_show_diff(
                            preview_source(pin, history),
                            this.panes[this.active_pane].id,
                        ) {
                            this.show_diff_tab(view, !pin, cx);
                        }
                    }
                    Err(e) => this.notify_error("Cannot show commit", format!("{e:#}"), cx),
                }
            });
        })
        .detach();
    }

    fn reveal_revision(
        &self,
        view: &Entity<DiffView>,
        key: &CommitKey,
        diff: Arc<RevisionDiff>,
        path: Option<PathBuf>,
        history: bool,
        cx: &mut Context<Self>,
    ) {
        let path = path.as_deref().map(|p| diff.path_after_rename(p));
        if history {
            self.history_tool.update(cx, |t, cx| {
                if let Some((then, now)) = t.history_file(&key.id, &diff) {
                    view.update(cx, |v, cx| v.bind_history_file(then, now, cx));
                }
                t.show_commit_files(&key.id, diff.clone(), path, cx)
            });
        }
        if let Some(path) = path {
            view.update(cx, |v, cx| v.reveal_revision(path, cx));
        }
    }

    pub(super) fn begin_revision(&mut self, cx: &mut Context<Self>) -> u64 {
        self.git_tool.update(cx, |tool, _| tool.cancel_head_check());
        self.revision_previews.cancel();
        self.revision_request = self.revision_request.wrapping_add(1);
        self.revision_request
    }

    pub(super) fn current_revision(&self, request: u64, repo: &weep_git::Repo) -> bool {
        self.revision_request == request && self.repo.as_ref().is_some_and(|r| r.root == repo.root)
    }

    pub(super) fn comparison_rows(from: BranchStart, cx: &mut Context<Self>) -> [MenuEntry; 2] {
        [
            ("Compare with Current Branch", false),
            ("Show Diff with Working Tree", true),
        ]
        .map(|(label, working)| {
            let from = from.clone();
            let weak = cx.weak_entity();
            MenuEntry::custom(label, move |_, cx| {
                let _ = weak.update(cx, |this, cx| this.compare_with(from.clone(), working, cx));
            })
        })
    }

    fn compare_with(&mut self, from: BranchStart, working: bool, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let request = self.begin_revision(cx);
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let diff = match &from {
                        BranchStart::Commit { id, .. } => data.compare_commit(id, working),
                        BranchStart::Branch(name) | BranchStart::Current(name) => {
                            data.compare_branch(&format!("refs/heads/{name}"), working)
                        }
                    }?;
                    Ok::<_, anyhow::Error>((comparison_title(&from, &diff), diff))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.current_revision(request, &repo) {
                    return;
                }
                match result {
                    Ok((title, diff)) if diff.entries.is_empty() => {
                        this.notify(Level::Info, title, Some("No differences".into()), cx)
                    }
                    Ok((title, diff)) => {
                        let view = cx.new(|cx| {
                            DiffView::revision(
                                repo,
                                Arc::new(diff),
                                RevisionTitle::Comparison(title),
                                cx,
                            )
                        });
                        this.open_diff_tab(view, cx);
                    }
                    Err(e) => this.notify_error("Cannot compare revisions", format!("{e:#}"), cx),
                }
            });
        })
        .detach();
    }

    fn commit_menu(&mut self, key: &CommitKey, at: Point<Pixels>, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let checkout = key.clone();
        let mut rows = vec![MenuEntry::custom(
            format!("Checkout {}", key.short_id),
            move |_, cx| {
                let id = checkout.id.clone();
                let _ = weak.update(cx, |this, cx| {
                    if !this.has_unsaved_git_edits("Cannot check out commit", cx) {
                        this.run_git("Checkout", move |repo| repo.checkout_commit(&id), cx);
                    }
                });
            },
        )];
        let weak = cx.weak_entity();
        let source = BranchStart::Commit {
            id: key.id.clone(),
            short_id: key.short_id.clone(),
        };
        let from = source.clone();
        rows.push(MenuEntry::custom(
            "New Branch from Here",
            move |window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.open_prompt(
                        PromptKind::NewBranch { from: from.clone() },
                        "",
                        Vec::new(),
                        window,
                        cx,
                    )
                });
            },
        ));
        let id = key.id.clone();
        rows.push(MenuEntry::custom("Copy Revision Number", move |_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(id.clone()));
        }));
        rows.push(MenuEntry::Separator);
        rows.extend(Self::comparison_rows(source, cx));
        rows.push(MenuEntry::Separator);
        let reset = [
            ("Mixed – Keep All Changes", ResetMode::Mixed),
            ("Keep – Keep Only Uncommitted Changes", ResetMode::Keep),
            ("Hard – Discard Tracked Changes", ResetMode::Hard),
            ("Soft – Keep the Index", ResetMode::Soft),
        ]
        .into_iter()
        .map(|(label, mode)| {
            let key = key.clone();
            let weak = cx.weak_entity();
            MenuEntry::custom(label, move |_, cx| {
                let _ = weak.update(cx, |this, cx| this.ask_reset(key.clone(), mode, cx));
            })
        })
        .collect();
        rows.push(MenuEntry::submenu("Reset Current Branch To Here", reset));
        self.open_menu(rows, at, None, cx);
    }

    pub(super) fn has_unsaved_git_edits(
        &mut self,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(repo) = &self.repo else { return true };
        let dirty = self.documents.iter().any(|d| {
            let document = d.read(cx);
            document.is_dirty()
                && document
                    .path
                    .as_ref()
                    .is_some_and(|p| p.starts_with(&repo.root))
        });
        if dirty {
            self.notify_error(
                title,
                "Save your edits in this repository first.".to_owned(),
                cx,
            );
        }
        dirty
    }

    fn ask_reset(&mut self, key: CommitKey, mode: ResetMode, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let request = self.begin_revision(cx);
        let root = repo.root.clone();
        cx.spawn(async move |this, cx| {
            let head = cx.background_spawn(async move { repo.current_branch_head() }).await;
            let _ = this.update(cx, |this, cx| {
                if this.revision_request != request || this.repo.as_ref().is_none_or(|r| r.root != root) {
                    return;
                }
                let head = match head {
                    Ok(head) => head,
                    Err(e) => return this.notify_error("Cannot reset branch", format!("{e:#}"), cx),
                };
                let effect = match mode {
                    ResetMode::Soft => "Keep all staged and unstaged changes.",
                    ResetMode::Mixed => "Unstage changes and keep files on disk.",
                    ResetMode::Keep => "Update files and reset the index. Stop if local changes would be overwritten.",
                    ResetMode::Hard => "Replace tracked files and the index. Local tracked changes will be saved in a Git stash first.",
                };
                this.confirm(
                    format!("Reset '{}' to {}?", head.branch, key.short_id),
                    Some(format!("{mode:?} reset moves the branch from {}. {effect}", &head.id[..7]).into()),
                    vec![DialogButton::dangerous("Reset"), DialogButton::secondary("Cancel")],
                    cx, move |this, choice, cx| {
                        if choice != 0 || this.repo.as_ref().is_none_or(|r| r.root != root)
                            || this.has_unsaved_git_edits("Cannot reset branch", cx) {
                            return;
                        }
                        this.run_git("Reset", move |repo| repo.reset_branch(&head, &key.id, mode), cx);
                    },
                );
                if let Some(dialog) = &this.dialog {
                    dialog.update(cx, |d, cx| d.focus_button(1, cx));
                }
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_file_commit_opens_a_diff_without_a_path() {
        let change = |name: &str| weep_git::StatusEntry {
            path: name.into(),
            old_path: None,
            status: weep_git::Status::Modified,
            staged: false,
            unstaged: false,
        };
        let mut diff = RevisionDiff {
            source_id: None,
            target_id: Some("commit".into()),
            entries: vec![],
        };
        assert_eq!(initial_commit_path(None, &diff), None);
        diff.entries.push(change("a"));
        assert_eq!(initial_commit_path(None, &diff), Some("a".into()));
        diff.entries.push(change("b"));
        assert_eq!(initial_commit_path(None, &diff), None);
        assert_eq!(
            initial_commit_path(Some("b".into()), &diff),
            Some("b".into())
        );
    }

    #[test]
    fn comparison_names_the_snapshots_that_were_read() {
        let mut diff = RevisionDiff {
            source_id: Some("fa1234567".into()),
            target_id: Some("aa1122334".into()),
            entries: vec![],
        };
        let branch = BranchStart::Branch("feature".into());
        assert_eq!(
            comparison_title(&branch, &diff),
            "feature (fa12345) ↔ aa11223"
        );
        diff.target_id = None;
        let commit = BranchStart::Commit {
            id: "fa1234567".into(),
            short_id: "fa123456".into(),
        };
        assert_eq!(comparison_title(&commit, &diff), "fa123456 ↔ Working Tree");
    }

    fn select(id: &str, path: &str, pin: bool) -> Preview {
        Preview {
            root: PathBuf::from("root"),
            key: CommitKey {
                id: id.into(),
                short_id: id.into(),
            },
            path: Some(path.into()),
            pin,
            history: false,
        }
    }

    #[test]
    fn double_click_and_file_selection_share_a_running_commit_read() {
        let mut reads = PreviewQueue::default();
        assert!(reads.request(select("a", "first", false)));
        assert!(!reads.request(select("a", "second", true)));
        let last = reads.finish().unwrap();
        assert!(last.pin);
        assert_eq!(last.path, Some("second".into()));
    }

    #[test]
    fn cancelling_a_commit_read_keeps_a_newer_preview_request() {
        let mut reads = PreviewQueue::default();
        assert!(reads.request(select("a", "one", false)));
        reads.cancel();
        assert!(reads.finish().is_none());
        assert!(reads.request(select("b", "two", false)));
        reads.cancel();
        assert!(!reads.request(select("c", "three", false)));
        assert!(!reads.request(select("d", "four", false)));
        assert_eq!(reads.finish().unwrap().key.id, "d");
        assert!(reads.request(select("e", "five", false)));
    }
}
