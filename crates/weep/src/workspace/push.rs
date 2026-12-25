//! Resolve the actual destination before displaying a confirmation. Sync
//! can change the tip, so only ask after the pull has completed.

use super::*;
use weep_git::{BranchRow, PullTarget, PushPlan};

pub(super) enum Push {
    Current,
    Branch(BranchRow, String),
}

fn question(branch: &str, id: &str, remote: &str, dest: &str, commits: Option<usize>) -> String {
    let target = format!("'{remote}/{dest}'");
    let source = format!("'{branch}' ({id:.7})");
    match commits {
        Some(1) => format!("Do you want to push 1 commit from {source} to {target}?"),
        Some(n) if n > 1 => format!("Do you want to push {n} commits from {source} to {target}?"),
        _ => format!("Do you want to push {source} to {target}?"),
    }
}

impl Workspace {
    pub(super) fn sync_branch(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let branch = self.git_tool.read(cx).sync_branch();
        if branch.is_none() && self.repo.is_some() {
            self.notify_error("Git", "Wait for the current branch to load.".into(), cx);
        }
        branch
    }

    pub(super) fn pull_current(&mut self, sync: bool, cx: &mut Context<Self>) {
        let target = self.git_tool.read(cx).pull_target();
        if target.branch.is_empty() {
            self.notify_error("Git", "Wait for the current branch to load.".into(), cx);
            return;
        }
        self.fetch_then_apply(target, sync, cx);
    }

    pub(super) fn fetch_then_apply(
        &mut self,
        target: PullTarget,
        sync: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let what = if sync { "Pull & Push" } else { "Pull" };
        if self.has_unsaved_git_edits(what, cx) || !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_spawn(async move {
                    let push = sync
                        .then(|| repo.prepare_push_on(&target.branch))
                        .transpose()?;
                    repo.fetch_selected(&target).map(|pull| (pull, push))
                })
                .await;
            let result = match fetched {
                Err(error) => Err(error),
                Ok((pull, push)) => {
                    // The network round trip may outlive edits in an open tab.
                    let ready = this.update(cx, |this, cx| {
                        if this.has_unsaved_git_edits(what, cx) {
                            this.end_git_command(cx);
                            this.files_changed(cx);
                            return false;
                        }
                        true
                    });
                    if !matches!(ready, Ok(true)) {
                        return;
                    }
                    cx.background_spawn(async move {
                        match push {
                            Some(before) => pull
                                .apply_for_push(before)
                                .map(|(report, plan)| (report, Some(plan))),
                            None => pull.apply().map(|report| (report, None)),
                        }
                    })
                    .await
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match result {
                    Ok((report, push)) => {
                        this.report_git("Pull", Ok(report), cx);
                        if let Some(plan) = push {
                            this.offer_push(plan, cx);
                        }
                    }
                    Err(error) => this.report_git(what, Err(format!("{error:#}")), cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn start_push(&mut self, source: Push, cx: &mut Context<Self>) {
        let branch = match &source {
            Push::Branch(row, _) => row.name.clone(),
            _ => {
                let Some(branch) = self.sync_branch(cx) else {
                    return;
                };
                branch
            }
        };
        self.start_push_on(source, branch, cx);
    }

    pub(super) fn start_push_on(&mut self, source: Push, branch: String, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if !self.begin_git_command(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let plan = cx
                .background_spawn(async move {
                    match source {
                        Push::Current => repo.prepare_push_on(&branch),
                        Push::Branch(row, name) => repo.prepare_push_branch(&row, &name),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match plan {
                    Ok(plan) => this.offer_push(plan, cx),
                    Err(error) => this.report_git("Push", Err(format!("{error:#}")), cx),
                }
            });
        })
        .detach();
    }

    fn offer_push(&mut self, plan: PushPlan, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            self.notify(
                Level::Info,
                "Push cancelled",
                Some("Another dialog is open.".into()),
                cx,
            );
            return;
        }
        if !Self::settings(cx).git_push_confirm() {
            self.run_git("Push", move |repo| repo.push_prepared(&plan), cx);
            return;
        }
        let message = question(
            &plan.branch,
            &plan.id,
            &plan.remote,
            &plan.destination,
            plan.commits,
        );
        self.confirm_checked(
            "Git Push".into(),
            Some(message.into()),
            vec![
                DialogButton::dangerous("Push"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            move |this, choice, never_ask, cx| {
                if choice == 0 {
                    if never_ask {
                        crate::settings::set_value("git.push.confirm", false.into(), cx);
                    }
                    this.run_git("Push", move |repo| repo.push_prepared(&plan), cx);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::question;

    #[test]
    fn prompt_names_the_actual_remote_and_the_exact_local_tip() {
        let ask = |n| question("feat/a", "1234567890", "fork", "publish/a", n);
        assert_eq!(
            ask(Some(1)),
            "Do you want to push 1 commit from 'feat/a' (1234567) to 'fork/publish/a'?"
        );
        assert!(ask(Some(2)).contains("2 commits"));
        assert_eq!(
            ask(None),
            "Do you want to push 'feat/a' (1234567) to 'fork/publish/a'?"
        );
        assert_eq!(ask(Some(0)), ask(None));
    }
}
