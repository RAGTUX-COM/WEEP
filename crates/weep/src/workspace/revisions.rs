//! Open and compare a commit without ever giving its cards index actions.

use super::*;
use crate::diff_view::RevisionTitle;
use crate::git_tool::{CommitAction, CommitKey};
use crate::menu::MenuEntry;
use std::sync::Arc;
use weep_git::{ResetMode, RevisionDiff};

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
                let Some(on) = self.history_tool.read(cx).grouped(cx) else {
                    return;
                };
                let tool = self.history_tool.clone();
                let row = Self::git_option("Directory", on, cx, move |cx| {
                    tool.update(cx, |t, cx| t.set_grouped(!on, cx))
                });
                self.open_menu(vec![MenuEntry::disabled("Group by"), row], *at, None, cx)
            }
            CommitAction::Edit(path) => self.edit_git_file(path.clone(), cx),
        }
    }

    /// The file on disk may have disappeared or become a link since the
    /// commit was selected. Check both keyboard and pencil requests here.
    pub(super) fn edit_git_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let request = self.begin_revision();
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { data.revision_edit_path(&path) })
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
        let request = self.begin_revision();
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
                self.activate_diff(p, ix, &view, !pin, cx);
                return;
            }
        }
        let id = key.id.clone();
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { data.commit_diff(&id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.current_revision(request, &repo)
                    || (history && !this.history_tool.read(cx).is_selected(&key.id, cx))
                {
                    return;
                }
                match result {
                    Ok(diff) => {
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
                        this.show_diff_tab(view, !pin, cx);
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
        if history {
            self.history_tool.update(cx, |t, cx| {
                t.show_details(&key.id, diff, path.as_deref(), cx)
            });
        }
        if let Some(path) = path {
            view.update(cx, |v, cx| v.reveal_revision(&path, cx));
        }
    }

    /// A later selection or tab activation supersedes a pending Git read.
    fn begin_revision(&mut self) -> u64 {
        self.revision_request = self.revision_request.wrapping_add(1);
        self.revision_request
    }

    fn current_revision(&self, request: u64, repo: &weep_git::Repo) -> bool {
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
        let request = self.begin_revision();
        let to = if working { "Working Tree" } else { "HEAD" };
        let title = format!("{} ↔ {to}", from.label());
        let data = repo.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    match from {
                        BranchStart::Commit { id, .. } => data.compare_commit(&id, working),
                        BranchStart::Branch(name) | BranchStart::Current(name) => {
                            data.compare_branch(&format!("refs/heads/{name}"), working)
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.current_revision(request, &repo) {
                    return;
                }
                match result {
                    Ok(diff) if diff.entries.is_empty() => {
                        this.notify(Level::Info, title, Some("No differences".into()), cx)
                    }
                    Ok(diff) => {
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
            ("Soft", ResetMode::Soft),
            ("Mixed", ResetMode::Mixed),
            ("Keep", ResetMode::Keep),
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
        let request = self.begin_revision();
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
                };
                this.confirm(
                    format!("Reset '{}' to {}?", head.branch, key.short_id),
                    Some(format!("{mode:?} reset moves the branch from {}. {effect}", head.id.get(..7).unwrap_or(&head.id)).into()),
                    vec![DialogButton::dangerous("Reset"), DialogButton::secondary("Cancel")],
                    cx, move |this, choice, cx| {
                        if choice != 0 || this.repo.as_ref().is_none_or(|r| r.root != root)
                            || this.has_unsaved_git_edits("Cannot reset branch", cx) {
                            return;
                        }
                        this.run_git("Reset", move |repo| repo.reset_branch(&head, &key.id, mode), cx);
                    },
                );
            });
        }).detach();
    }
}
