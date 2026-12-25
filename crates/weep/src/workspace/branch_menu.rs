//! The branch tag's menu in Fleet's form (M10, the branch-menu lane;
//! `docs/fleet-probe.md`, "M10 forms: branch-menu"; the shots are the lane's
//! `fleet-shots/branch-menu/` and the git probe's `branch-02`):
//!
//! - "+ Create New Branch...", then the local branches in Fleet's order
//!   (the current one first with its blue dot, then the ones checked out
//!   most recently), each with its "↑n ↓m" in `text.secondary` and, on the
//!   hovered row, the "⋮" button; a row checks its branch out, with the
//!   tooltip "Checkout 'feature'" (not on the current branch, not over the
//!   "⋮");
//! - "Remote Branches ›": a filter submenu headed by Fleet's search row,
//!   "Fetch", then every remote branch, `origin/HEAD` included.
//! - A branch's "⋮": "New Branch from 'x'" (the branch prompt, made from
//!   that branch), "Compare with Current Branch" and "Show Diff with Working
//!   Tree", Push (a new remote
//!   branch asks its name first, Fleet's "Push to a New Remote Branch"),
//!   Fetch (grey without an upstream), Delete in red (no question; the
//!   toast's "Restore" brings the branch back).
//! - The current branch's "⋮": Push, Pull, Pull & Push, Fetch (the Git
//!   actions with their chords).

use super::*;
use crate::menu::{MenuEntry, MenuIcon, RowExtra};
use weep_git::{BranchRow, DeletedBranch, RemoteBranch, Repo};

fn default_remote(names: &[String], preferred: Option<&str>) -> Option<usize> {
    if preferred.is_none() && names.len() == 1 {
        return Some(0);
    }
    names
        .iter()
        .position(|name| name == preferred.unwrap_or("origin"))
}

pub(super) enum BranchMenu {
    ResolveConflicts,
    Branches {
        local: Vec<BranchRow>,
        remote: Vec<(RemoteBranch, String)>,
    },
    Failed(String),
}

impl BranchMenu {
    pub(super) fn load(repo: &Repo) -> Self {
        if repo.operation().is_some() {
            return Self::ResolveConflicts;
        }
        let local = match repo.branch_rows() {
            Ok(rows) => rows,
            Err(error) => return Self::Failed(format!("{error:#}")),
        };
        let remote = remote_counts(&local, repo.remote_branch_rows());
        Self::Branches { local, remote }
    }
}

/// The first local branch in menu order wins if several track the same
/// upstream. origin/HEAD shows the counts of the branch it points to.
fn remote_counts(local: &[BranchRow], remote: Vec<RemoteBranch>) -> Vec<(RemoteBranch, String)> {
    let mut tracking = std::collections::HashMap::new();
    for row in local {
        if let Some(name) = row.upstream.as_deref() {
            tracking.entry(name).or_insert(row);
        }
    }
    remote
        .into_iter()
        .map(|branch| {
            let counts = tracking
                .get(branch.resolved_name())
                .map(|row| row.counts_text())
                .unwrap_or_else(|| "↑0 ↓0".to_string());
            (branch, counts)
        })
        .collect()
}

#[derive(Clone)]
enum BranchTarget {
    Local(String),
    Remote(RemoteBranch),
}

impl Workspace {
    pub(super) fn branch_tag_rows(
        &self,
        rows: &[BranchRow],
        remotes: Vec<(RemoteBranch, String)>,
        cx: &mut Context<Self>,
    ) -> Vec<MenuEntry> {
        let theme = cx.global::<Theme>().clone();
        let mut entries: Vec<MenuEntry> =
            MenuEntry::labelled("Create New Branch...", "git/new-branch", cx)
                .into_iter()
                .collect();
        if let Some(MenuEntry::Item(item)) = entries.first_mut() {
            // A preview can replace the menu's old focus target. Like
            // "New Branch from…", open the prompt in this workspace directly.
            let current = rows
                .iter()
                .find(|row| row.current)
                .map(|row| row.name.clone())
                .or_else(|| self.branch.as_ref().map(ToString::to_string))
                .unwrap_or_else(|| "HEAD".to_string());
            item.on_select = Some(Rc::new(
                self.branch_prompt(BranchStart::Current(current), cx),
            ));
            item.icon = Some(MenuIcon {
                path: "expui/general/add".into(),
                color: theme.icon_primary,
                glyph: "+",
            });
        }
        for row in rows {
            let target = BranchTarget::Local(row.name.clone());
            let mut entry = MenuEntry::custom(row.name.clone(), self.checkout_fn(target, cx));
            if let Some(extra) = entry.extra_mut() {
                *extra = RowExtra {
                    detail: Some(row.counts_text().into()),
                    dot: row.current.then_some(theme.icon_blue),
                    icon_room: true,
                    more: Some(Rc::new(self.branch_more_rows(row, cx))),
                    tooltip: (!row.current).then(|| format!("Checkout '{}'", row.name).into()),
                    ..RowExtra::default()
                };
            }
            entries.push(entry);
        }
        // "Remote Branches ›": Fetch, then each remote branch with the
        // counts of the local branch tracking it (estimate: Fleet's "↑0
        // ↓0" there were all zero).
        let mut remote: Vec<MenuEntry> = Vec::new();
        let weak = cx.weak_entity();
        let mut fetch = MenuEntry::custom("Fetch", move |_, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.run_git("Fetch", |repo| repo.fetch_report(), cx)
            });
        });
        if let Some(extra) = fetch.extra_mut() {
            extra.hide_on_search = true;
        }
        remote.push(fetch);
        if !remotes.is_empty() {
            remote.push(MenuEntry::Separator);
        }
        for (branch, counts) in remotes {
            let mut entry = MenuEntry::custom(
                branch.name.clone(),
                self.checkout_fn(BranchTarget::Remote(branch), cx),
            );
            if let Some(extra) = entry.extra_mut() {
                extra.detail = Some(counts.into());
            }
            remote.push(entry);
        }
        entries.push(MenuEntry::filtered_submenu(
            "Remote Branches",
            "Search",
            remote,
        ));
        entries
    }

    fn checkout_fn(
        &self,
        target: BranchTarget,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let weak = cx.weak_entity();
        move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.checkout_branch(target.clone(), cx));
        }
    }

    fn checkout_branch(&mut self, target: BranchTarget, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.has_unsaved_git_edits("Cannot check out branch", cx) || !self.begin_git_command(cx)
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            let (name, result) = cx
                .background_spawn(async move {
                    match target {
                        BranchTarget::Local(name) => {
                            let result = repo.checkout_local(&name);
                            (name, result)
                        }
                        BranchTarget::Remote(branch) => (
                            branch.local_name().to_owned(),
                            repo.checkout_remote(&branch),
                        ),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                this.report_checkout(&name, result.map_err(|e| format!("{e:#}")), cx)
            });
        })
        .detach();
    }

    fn branch_prompt(
        &self,
        from: BranchStart,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let weak = cx.weak_entity();
        move |window, cx| {
            let _ = weak.update(cx, |this, cx| {
                let kind = PromptKind::NewBranch { from: from.clone() };
                this.open_prompt(kind, "", Vec::new(), window, cx)
            });
        }
    }

    /// A branch's "⋮" rows (more-03, more-07, more-10).
    fn branch_more_rows(&self, row: &BranchRow, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let theme = cx.global::<Theme>().clone();
        if row.current {
            let action =
                |label: &str,
                 id: &str,
                 enabled: bool,
                 run: fn(&mut Self, BranchRow, &mut Context<Self>)| {
                    let mut entry = MenuEntry::labelled(label.to_string(), id, cx)?;
                    if let MenuEntry::Item(item) = &mut entry {
                        item.enabled = enabled;
                        let workspace = cx.weak_entity();
                        let branch = row.clone();
                        item.on_select = Some(Rc::new(move |_, cx| {
                            let _ = workspace.update(cx, |this, cx| run(this, branch.clone(), cx));
                        }));
                    }
                    Some(entry)
                };
            return [
                action("Push", "git/push", row.can_push(), Self::push_branch_row),
                action("Pull", "git/pull", true, |ws, row, cx| {
                    ws.fetch_then_apply(row.pull_target(), false, cx)
                }),
                action("Pull & Push", "git/pull-and-push", true, |ws, row, cx| {
                    ws.fetch_then_apply(row.pull_target(), true, cx)
                }),
                action("Fetch", "git/fetch", true, |ws, _, cx| {
                    ws.run_git("Fetch", |repo| repo.fetch_report(), cx)
                }),
            ]
            .into_iter()
            .flatten()
            .collect();
        }
        let mut rows = vec![MenuEntry::custom(
            format!("New Branch from '{}'", row.name),
            self.branch_prompt(BranchStart::Branch(row.name.clone()), cx),
        )];
        rows.extend(Self::comparison_rows(
            BranchStart::Branch(row.name.clone()),
            cx,
        ));
        rows.push(MenuEntry::Separator);
        let weak = cx.weak_entity();
        let pushed = row.clone();
        let mut push = MenuEntry::custom("Push", move |_, cx| {
            let row = pushed.clone();
            let _ = weak.update(cx, |this, cx| this.push_branch_row(row, cx));
        });
        if let MenuEntry::Item(item) = &mut push {
            item.enabled = row.can_push();
        }
        rows.push(push);
        let weak = cx.weak_entity();
        let fetched = row.clone();
        let mut fetch = MenuEntry::custom("Fetch", move |_, cx| {
            let row = fetched.clone();
            let _ = weak.update(cx, |this, cx| {
                this.run_git("Fetch", move |repo| repo.fetch_branch(&row), cx)
            });
        });
        if let MenuEntry::Item(item) = &mut fetch {
            item.enabled = row.can_fetch();
        }
        rows.push(fetch);
        rows.push(MenuEntry::Separator);
        let weak = cx.weak_entity();
        let name = row.name.clone();
        let mut delete = MenuEntry::custom("Delete", move |_, cx| {
            let name = name.clone();
            let _ = weak.update(cx, |this, cx| this.delete_branch(name, cx));
        });
        if let Some(extra) = delete.extra_mut() {
            // more-03: `#D73251`, `button.dangerous.background.default`'s
            // value (the key is an estimate: Fleet's theme has no menu key
            // for it).
            extra.color = Some(theme.button_dangerous_bg);
        }
        rows.push(delete);
        rows
    }

    /// Fleet asks for the remote branch name when there is no upstream.
    pub(super) fn select_upstream(&mut self, local: String, cx: &mut Context<Self>) {
        use crate::selector_popup::{Choice, Entry, SelectorEvent, SelectorPopup};
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let root = repo.root.clone();
        let popup = cx.new(|cx| {
            SelectorPopup::new(
                "GIT: SELECT REMOTE BRANCH",
                "Search remote branches",
                Vec::new(),
                None,
                "Loading branches…",
                cx,
            )
        });
        let focus = self.git_tool.read(cx).focus_handle(cx);
        let branches = std::rc::Rc::new(std::cell::OnceCell::<Vec<RemoteBranch>>::new());
        let choices = branches.clone();
        self.show_selector(popup.clone(), Some(focus), cx, move |this, event, cx| {
            let SelectorEvent::Choose(key) = event else {
                return;
            };
            let Some(branch) = choices
                .get()
                .and_then(|rows| rows.iter().find(|row| row.name == *key))
            else {
                return;
            };
            let branch = branch.clone();
            let local = local.clone();
            let root = root.clone();
            this.run_git(
                "Set upstream",
                move |repo| {
                    anyhow::ensure!(repo.root == root, "The repository changed");
                    repo.track_remote_branch(&local, &branch)
                },
                cx,
            );
        });
        cx.spawn(async move |this, cx| {
            let (rows, entries) = cx
                .background_spawn(async move {
                    let mut rows = repo.remote_branch_rows();
                    rows.sort_by_key(|r| std::cmp::Reverse(r.time));
                    let entries = rows
                        .iter()
                        .map(|r| {
                            Entry::Choice(Choice {
                                key: r.name.clone(),
                                name: r.name.clone(),
                            })
                        })
                        .collect();
                    (rows, entries)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.selector.as_ref() != Some(&popup) {
                    return;
                }
                let empty = if rows.is_empty() {
                    "No remote branches. Fetch first."
                } else {
                    "No matching branches"
                };
                let _ = branches.set(rows);
                popup.update(cx, |popup, cx| popup.set_entries(entries, empty, cx));
            });
        })
        .detach();
    }

    pub(super) fn push_branch_row(&mut self, row: BranchRow, cx: &mut Context<Self>) {
        use super::push::Push;
        if row.remote.is_some() || row.upstream.is_some() {
            self.start_push(Push::Branch(row), cx);
            return;
        }
        let remotes = self.git_tool.read(cx).remotes().to_vec();
        if remotes.is_empty() {
            self.notify_error(
                "Git Push",
                "Add a remote before publishing this branch.".into(),
                cx,
            );
            return;
        }
        let selected = default_remote(&remotes, row.push_remote.as_deref());
        let action = if Self::settings(cx).git_push_confirm() {
            "Next"
        } else {
            "Push"
        };
        let Some(dialog) = self.field_dialog(
            "Push to a New Remote Branch".into(),
            "Branch name".into(),
            &row.name,
            vec![
                DialogButton::primary(action),
                DialogButton::secondary("Cancel"),
            ],
            cx,
        ) else {
            return;
        };
        dialog.update(cx, |d, cx| {
            d.set_field_choices(remotes, selected, "Select remote", cx)
        });
        self.dialog_callback = Some(Box::new(move |this, ix, cx| {
            if ix != 0 {
                return;
            }
            let d = dialog.read(cx);
            let Some(remote) = d.field_choice().map(str::to_owned) else {
                return;
            };
            let destination = d.field_text(cx).trim().to_owned();
            if !destination.is_empty() {
                this.start_push(
                    Push::Publish {
                        row,
                        remote,
                        destination,
                    },
                    cx,
                );
            }
        }));
    }

    /// `confirm` with a labelled field holding `text`, focused: `on` gets
    /// the button pressed and the field's text.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn confirm_with_field(
        &mut self,
        title: String,
        label: SharedString,
        text: &str,
        buttons: Vec<DialogButton>,
        cx: &mut Context<Self>,
        on: impl FnOnce(&mut Workspace, usize, String, &mut Context<Workspace>) + 'static,
    ) {
        let Some(dialog) = self.field_dialog(title, label, text, buttons, cx) else {
            return;
        };
        self.dialog_callback = Some(Box::new(move |this, ix, cx| {
            let text = dialog.read(cx).field_text(cx);
            on(this, ix, text, cx)
        }));
    }

    fn field_dialog(
        &mut self,
        title: String,
        label: SharedString,
        text: &str,
        buttons: Vec<DialogButton>,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ConfirmDialog>> {
        self.confirm(title, None, buttons, cx, |_, _, _| {});
        let dialog = self.dialog.clone()?;
        dialog.update(cx, |d, cx| d.set_field(label, text, cx));
        if let Some(handle) = dialog.read(cx).field_focus(cx) {
            self.focus_later(handle, cx);
        }
        Some(dialog)
    }

    /// A branch's Delete: `git branch -D`, no question (more-04), and the
    /// toast "Deleted branch 'x'" with "Restore" (more-11, more-12).
    fn delete_branch(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let source = repo.clone();
            let result = cx
                .background_spawn(async move {
                    source.delete_branch(&name).map_err(|e| format!("{e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match result {
                    Ok(deleted) => this.notify_deleted_branch(repo, deleted, cx),
                    Err(e) => this.notify_error("Cannot delete branch", e, cx),
                }
                this.refresh_git(cx);
            });
        })
        .detach();
    }

    fn notify_deleted_branch(
        &mut self,
        repo: Repo,
        deleted: DeletedBranch,
        cx: &mut Context<Self>,
    ) {
        let title = format!("Deleted branch '{}'", deleted.name);
        let weak = cx.weak_entity();
        let restore: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.restore_deleted_branch(repo.clone(), deleted.clone(), cx)
            });
        });
        self.notifications.update(cx, |n, cx| {
            n.push_with_link(Level::Success, title, ("Restore".into(), restore), cx)
        });
    }

    fn restore_deleted_branch(
        &mut self,
        repo: Repo,
        deleted: DeletedBranch,
        cx: &mut Context<Self>,
    ) {
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { repo.restore_branch(&deleted) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match result {
                    Ok(None) => {}
                    Ok(Some(warning)) => this.notify(
                        Level::Warning,
                        "Branch restored without upstream",
                        Some(warning),
                        cx,
                    ),
                    Err(e) => this.notify_error("Cannot restore branch", format!("{e:#}"), cx),
                }
                this.refresh_git(cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_defaults_to_git_and_requires_a_choice_if_ambiguous() {
        let names = ["first".into(), "origin".into(), "work".into()];
        assert_eq!(default_remote(&names, Some("work")), Some(2));
        assert_eq!(default_remote(&names, None), Some(1));
        assert_eq!(default_remote(&names, Some("gone")), None);
        assert_eq!(default_remote(&names[..1], None), Some(0));
        assert_eq!(default_remote(&["first".into(), "work".into()], None), None);
    }

    #[test]
    fn remote_head_and_its_target_use_the_first_tracking_branch() {
        let local = |name: &str, ahead| BranchRow {
            name: name.into(),
            current: name == "main",
            upstream: Some("origin/main".into()),
            remote: None,
            push_remote: None,
            counts: Some(weep_git::AheadBehind { ahead, behind: 1 }),
            push_elsewhere: false,
            time: 0,
        };
        let remote = |name: &str| RemoteBranch {
            name: name.into(),
            target: (name == "origin/HEAD").then(|| "origin/main".into()),
            time: 0,
        };
        let rows = remote_counts(
            &[local("main", 2), local("other", 5)],
            vec![
                remote("origin/HEAD"),
                remote("origin/main"),
                remote("origin/dev"),
            ],
        );
        assert_eq!(rows[0].1, "↑2 ↓1");
        assert_eq!(rows[1].1, "↑2 ↓1");
        assert_eq!(rows[2].1, "↑0 ↓0");
    }
}
