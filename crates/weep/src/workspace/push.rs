//! Resolve the actual destination before displaying a confirmation. Sync
//! can change the tip, so only ask after the pull has completed.

use super::*;
use weep_git::{BranchRow, PushPlan, Repo};

pub(super) enum Push {
    Current,
    Branch(BranchRow, String),
    AfterPull,
}

impl Push {
    fn prepare(self, repo: &Repo, branch: &str) -> anyhow::Result<(Option<String>, PushPlan)> {
        let plan = match self {
            Self::Current => repo.prepare_push_on(branch)?,
            Self::Branch(row, name) => repo.prepare_push_branch(&row, &name)?,
            Self::AfterPull => {
                let (report, plan) = repo.pull_for_push_on(branch)?;
                return Ok((Some(report), plan));
            }
        };
        Ok((None, plan))
    }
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

    pub(super) fn pull_on(&mut self, branch: String, cx: &mut Context<Self>) {
        self.run_git("Pull", move |repo| repo.pull_on(&branch), cx);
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
        let sync = matches!(source, Push::AfterPull);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { source.prepare(&repo, &branch) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_git_command(cx);
                match result {
                    Ok((pull, plan)) => {
                        if let Some(report) = pull {
                            this.report_git("Pull", Ok(report), cx);
                        }
                        this.offer_push(plan, cx);
                    }
                    Err(error) => {
                        let what = if sync { "Pull & Push" } else { "Push" };
                        this.report_git(what, Err(format!("{error:#}")), cx);
                    }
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
