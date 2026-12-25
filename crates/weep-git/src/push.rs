//! Resolve a single push before asking the user. A confirmation belongs to
//! this worktree, branch, exact commit and destination, never to "whatever
//! HEAD means when the dialog closes".

use crate::{git, git_command, git_report, BranchRow, PendingPull, Repo};
use anyhow::Result;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq)]
struct BranchPush {
    row: BranchRow,
    destination: String,
    remote: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct PushPlan {
    /// Local and remote branch names, without refs/heads/.
    pub branch: String,
    pub id: String,
    pub remote: String,
    pub destination: String,
    /// Ahead of the last local observation of the destination, if known.
    pub commits: Option<usize>,
    root: PathBuf,
    selection: Option<BranchPush>,
    endpoint: Vec<u8>,
    tracking_ref: String,
    tracking_tip: Option<String>,
    set_upstream: bool,
}

// The resolved push URL may contain credentials.
impl std::fmt::Debug for PushPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushPlan")
            .field("branch", &self.branch)
            .field("id", &self.id)
            .field("remote", &self.remote)
            .field("destination", &self.destination)
            .field("commits", &self.commits)
            .finish_non_exhaustive()
    }
}

impl PushPlan {
    fn same_route(&self, other: &Self) -> bool {
        self.branch == other.branch
            && self.remote == other.remote
            && self.destination == other.destination
            && self.endpoint == other.endpoint
    }

    fn report(&self, output: &std::process::Output, new_branch: bool) -> Result<String> {
        // Only the matching porcelain row describes our ref. The preamble can
        // contain a private URL. Hooks and advice go to a different stream.
        let stdout = String::from_utf8_lossy(&output.stdout);
        let target = format!("refs/heads/{}", self.destination);
        let status = stdout.lines().find_map(|line| {
            let (flag, rest) = line.split_once('\t')?;
            let (refs, reason) = rest.split_once('\t')?;
            (refs.split_once(':')?.1 == target).then_some((flag, reason))
        });
        let name = format!("{}/{}", self.remote, self.destination);
        // A create-only lease rejects a different tip but succeeds at an equal one.
        if new_branch && matches!(status, Some(("=", _) | ("!", "[rejected] (stale info)"))) {
            anyhow::bail!(
                "Branch '{name}' already exists. Choose another name or fetch and select it."
            );
        }
        if !output.status.success() {
            if let Some(("!", reason)) = status {
                anyhow::bail!("Cannot push to '{name}': {reason}");
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            let endpoint = std::str::from_utf8(&self.endpoint)?.trim();
            let message = stderr.trim().replace(endpoint, &self.remote);
            anyhow::ensure!(!message.is_empty(), "Cannot push to '{name}'.");
            return Err(crate::conflict::sentence(anyhow::anyhow!(message)));
        }
        Ok(match status {
            Some(("*", _)) => format!("Created '{name}'."),
            _ if new_branch => anyhow::bail!(
                "Branch '{name}' was not created. Check the remote and choose a new name."
            ),
            Some(("=", _)) => format!("'{name}' is up to date."),
            Some((" " | "+", _)) => format!("Pushed {:.7} to '{name}'.", self.id),
            _ => anyhow::bail!(
                "Git returned no update for '{name}'. Check the remote before retrying."
            ),
        })
    }
}

impl PendingPull {
    /// A pull can legitimately advance or rebase the local tip. Offer only
    /// that tip, on the same push route as before the fetch.
    pub fn apply_for_push(self, before: PushPlan) -> Result<(String, PushPlan)> {
        let repo = self.repo.clone();
        anyhow::ensure!(
            repo.root == before.root && before.selection.is_none(),
            "Expected a push of this worktree's current branch"
        );
        repo.check_push_source(&before)?;
        let target = self.target.clone();
        let report = self.apply()?;
        repo.check_no_operation()?;
        anyhow::ensure!(
            repo.unmerged()?.is_empty(),
            "Resolve pull conflicts before pushing"
        );
        let after = repo.prepare_push()?;
        anyhow::ensure!(
            before.same_route(&after),
            "Pull completed, but the branch or push destination changed. Nothing pushed."
        );
        anyhow::ensure!(
            repo.is_ancestor(&target, &after.id)?,
            "The fetched commit has not been integrated into the current branch. Nothing pushed."
        );
        Ok((report, after))
    }
}

impl Repo {
    pub fn prepare_push(&self) -> Result<PushPlan> {
        self.plan_push(None)
    }

    /// The branch shown in a menu may no longer be the checked-out one.
    pub fn prepare_push_on(&self, expected: &str) -> Result<PushPlan> {
        let plan = self.prepare_push()?;
        anyhow::ensure!(
            plan.branch == expected,
            "The current branch changed. Review the push again."
        );
        Ok(plan)
    }

    /// For a branch without an upstream the prompt supplies a new remote name.
    pub fn prepare_push_branch(&self, row: &BranchRow, destination: &str) -> Result<PushPlan> {
        self.plan_push(Some(BranchPush {
            row: row.clone(),
            destination: destination.into(),
            remote: None,
        }))
    }

    pub fn prepare_publish(
        &self,
        row: &BranchRow,
        remote: &str,
        destination: &str,
    ) -> Result<PushPlan> {
        anyhow::ensure!(
            row.remote.is_none() && row.upstream.is_none(),
            "This branch already tracks an upstream"
        );
        self.plan_push(Some(BranchPush {
            row: row.clone(),
            destination: destination.into(),
            remote: Some(remote.into()),
        }))
    }

    pub fn push(&self) -> Result<String> {
        self.send_push(&self.prepare_push()?)
    }

    pub fn push_branch(&self, row: &BranchRow, remote_name: &str) -> Result<String> {
        self.send_push(&self.prepare_push_branch(row, remote_name)?)
    }

    pub fn push_prepared(&self, plan: &PushPlan) -> Result<String> {
        let current = self.plan_push(plan.selection.clone())?;
        anyhow::ensure!(
            &current == plan,
            "The branch, commit or push destination changed. Review the push again."
        );
        self.send_push(&current)
    }

    pub fn pull_for_push(&self) -> Result<(String, PushPlan)> {
        let before = self.prepare_push()?;
        self.fetch_for_pull(&before.branch)?.apply_for_push(before)
    }

    pub fn pull_for_push_on(&self, expected: &str) -> Result<(String, PushPlan)> {
        let before = self.prepare_push_on(expected)?;
        self.fetch_for_pull(expected)?.apply_for_push(before)
    }

    fn plan_push(&self, selection: Option<BranchPush>) -> Result<PushPlan> {
        let fields = concat!(
            "%(refname:lstrip=2)%00%(objectname)%00%(HEAD)%00",
            "%(upstream:remotename)%00%(upstream:remoteref)%00",
            "%(push:remotename)%00%(push:remoteref)%00%(symref)"
        );
        let (format, pattern) = match &selection {
            Some(BranchPush { row, .. }) => (
                format!("--format={fields}"),
                format!("refs/heads/{}", row.name),
            ),
            None => (
                format!("--format=%(if:equals=*)%(HEAD)%(then){fields}%(end)"),
                "refs/heads".into(),
            ),
        };
        let mut args = Vec::new();
        let override_remote;
        if let Some(BranchPush {
            row,
            remote: Some(remote),
            ..
        }) = &selection
        {
            override_remote = format!("branch.{}.pushRemote={remote}", row.name);
            args.extend(["-c", &override_remote]);
        }
        args.extend(["for-each-ref", &format, &pattern]);
        let out = git(&self.root, &args)?;
        let fields: Vec<_> = std::str::from_utf8(&out)?.trim().split('\0').collect();
        let [name, id, active, upstream, merge, remote, target, ""] = fields.as_slice() else {
            if let Some(BranchPush { row, .. }) = &selection {
                anyhow::bail!("No local branch '{}'", row.name);
            }
            anyhow::ensure!(self.head_id().is_some(), "no commits to push");
            anyhow::bail!("Check out a local branch first");
        };
        let local = format!("refs/heads/{name}");
        let mut requested = None;
        if let Some(BranchPush {
            row,
            destination,
            remote: selected,
        }) = &selection
        {
            if let Some(selected) = selected {
                anyhow::ensure!(
                    selected == *remote && !selected.is_empty(),
                    "Selected remote changed. Review the push again."
                );
            }
            let expected = row.remote.as_ref().map(|(r, b)| (r.as_str(), b.as_str()));
            let current = merge.strip_prefix("refs/heads/").map(|b| (*upstream, b));
            anyhow::ensure!(
                row.name == *name && expected == current && (!row.current || *active == "*"),
                "Branch changed. Reopen the branch menu."
            );
            if merge.is_empty() {
                requested = Some(format!("refs/heads/{destination}"));
            }
        }
        // Do not let a missing remote name fall back to a local path.
        let remotes = self.remote_names()?;
        let default_remote = match remotes.as_slice() {
            [only] => only.as_str(),
            _ => "origin",
        };
        let remote = match (*remote, *upstream) {
            ("", "") => default_remote,
            ("", upstream) => upstream,
            (remote, _) => remote,
        };
        anyhow::ensure!(
            remotes.iter().any(|r| r == remote),
            "No such remote '{remote}'. Set remote.pushDefault before pushing this branch."
        );
        let mode = self.push_default(name, remote, merge, default_remote)?;
        let target = match mode.as_deref() {
            None => {
                anyhow::ensure!(
                    !target.is_empty(),
                    "Cannot determine the destination of '{name}' from remote.{remote}.push"
                );
                anyhow::ensure!(
                    requested.as_deref().is_none_or(|name| name == *target),
                    "The entered name conflicts with remote.{remote}.push"
                );
                *target
            }
            Some("nothing") => anyhow::bail!("Push disabled by push.default=nothing"),
            Some("matching") => anyhow::bail!(
                "push.default=matching can update several branches. Use Git to push matching branches."
            ),
            Some("simple") if remote == *upstream && !merge.is_empty() && *merge != local => {
                anyhow::bail!(
                    "push.default=simple requires '{name}' and its upstream to have the same name"
                );
            }
            Some("simple" | "current") => requested.as_deref().unwrap_or(&local),
            Some("upstream" | "tracking") => {
                anyhow::ensure!(
                    remote == *upstream && !merge.is_empty(),
                    "No upstream for '{name}' on '{remote}'"
                );
                *merge
            }
            Some(other) => anyhow::bail!("Unsupported push.default: {other}"),
        };
        let Some(destination) = target.strip_prefix("refs/heads/") else {
            anyhow::bail!("Not a branch: '{target}'");
        };
        if requested.is_some() {
            anyhow::ensure!(
                git(&self.root, &["check-ref-format", target]).is_ok(),
                "Invalid remote branch name '{destination}'"
            );
        }
        let set_upstream = mode.is_some() && merge.is_empty();
        // Ask Git to map this exact destination through the remote's fetch
        // refspec. It need not be refs/remotes/<remote>/<branch>.
        let target_remote = format!("branch.{name}.pushRemote={remote}");
        let mapping = format!("remote.{remote}.push={local}:{target}");
        let tracking = git(
            &self.root,
            &[
                "-c",
                &target_remote,
                "-c",
                &mapping,
                "for-each-ref",
                "--format=%(push)",
                &local,
            ],
        )?;
        let tracking_ref = std::str::from_utf8(&tracking)?.trim();
        anyhow::ensure!(
            !set_upstream || tracking_ref.starts_with("refs/remotes/"),
            "Cannot set up tracking for '{remote}/{destination}'. Check the remote fetch mapping."
        );
        let tracking_tip = self.tracking_tip(tracking_ref);
        let commits = tracking_tip
            .as_deref()
            .and_then(|tip| self.push_distance(tip, id));
        let endpoint = git(
            &self.root,
            &["remote", "get-url", "--push", "--all", "--", remote],
        )?;
        anyhow::ensure!(
            std::str::from_utf8(&endpoint)?.lines().count() == 1,
            "Expected one push URL for '{remote}'. Use Git for multiple destinations."
        );
        Ok(PushPlan {
            root: self.root.clone(),
            selection,
            branch: name.to_string(),
            id: id.to_string(),
            remote: remote.into(),
            destination: destination.into(),
            endpoint,
            tracking_ref: tracking_ref.into(),
            tracking_tip,
            set_upstream,
            commits,
        })
    }

    fn tracking_tip(&self, tracking: &str) -> Option<String> {
        if !tracking.starts_with("refs/remotes/") {
            return None;
        }
        let tip = git(&self.root, &["show-ref", "--verify", "--hash", tracking]).ok()?;
        Some(std::str::from_utf8(&tip).ok()?.trim().into())
    }

    fn push_distance(&self, tip: &str, id: &str) -> Option<usize> {
        if tip == id {
            return Some(0);
        }
        let range = format!("{tip}^{{commit}}..{id}^{{commit}}");
        let count = git(&self.root, &["rev-list", "--count", &range, "--"]).ok()?;
        std::str::from_utf8(&count).ok()?.trim().parse().ok()
    }

    fn check_push_source(&self, plan: &PushPlan) -> Result<()> {
        let unchanged = if plan.selection.as_ref().is_some_and(|s| !s.row.current) {
            self.branch_commit(&plan.branch)? == plan.id
        } else {
            let head = self.current_branch_head()?;
            head.branch == plan.branch && head.id == plan.id
        };
        anyhow::ensure!(unchanged, "The selected branch or commit changed");
        Ok(())
    }

    fn send_push(&self, plan: &PushPlan) -> Result<String> {
        self.check_push_source(plan)?;
        // A plain hex refspec can be a tag or branch of the same name. Peeling
        // pins the commit even if a local ref moves while Git starts.
        let spec = format!("{}^{{commit}}:refs/heads/{}", plan.id, plan.destination);
        let mut args = vec![
            "push",
            "--porcelain",
            "--no-follow-tags",
            "--recurse-submodules=no",
        ];
        let new_branch = plan
            .selection
            .as_ref()
            .is_some_and(|s| s.row.remote.is_none());
        let create;
        if new_branch {
            // “Push to a New Remote Branch” must never advance an existing
            // branch, even if it appeared after opening the dialog.
            create = format!("--force-with-lease=refs/heads/{}:", plan.destination);
            args.push(&create);
        }
        args.extend(["--", &plan.remote, &spec]);
        let output = git_command(&self.root, &args).output()?;
        let mut report = plan.report(&output, new_branch)?;
        if plan.set_upstream {
            if let Err(error) = self.track_pushed_branch(plan) {
                report.push_str(&format!(
                    "\nPushed, but could not set the upstream: {error}"
                ));
            }
        }
        Ok(report)
    }

    // Git ignores --set-upstream for a commit ID. Only link the branch after
    // success, and only while both ends still name the confirmed commit.
    fn track_pushed_branch(&self, plan: &PushPlan) -> Result<()> {
        let current = self.plan_push(plan.selection.clone())?;
        anyhow::ensure!(
            current.same_route(plan)
                && current.id == plan.id
                && current.set_upstream
                && current.tracking_ref == plan.tracking_ref
                && current.tracking_tip.as_ref() == Some(&plan.id),
            "The branch or remote-tracking ref changed"
        );
        let set = format!("--set-upstream-to={}", plan.tracking_ref);
        git_report(&self.root, &["branch", &set, "--", &plan.branch])?;
        Ok(())
    }

    /// A configured remote refspec takes precedence over push.default.
    /// A missing fetch mapping must not turn an existing upstream into a new one.
    fn push_default(
        &self,
        name: &str,
        remote: &str,
        merge: &str,
        default_remote: &str,
    ) -> Result<Option<String>> {
        let keys = r"^(push\.default|remote\..*\.(push|url)|branch\..*\.(remote|merge))$";
        let out = git(&self.root, &["config", "--null", "--get-regexp", keys])?;
        let settings: Vec<_> = std::str::from_utf8(&out)?
            .split_terminator('\0')
            .map(|entry| entry.split_once('\n').unwrap_or((entry, "")))
            .collect();
        let values = |key: &str| {
            settings
                .iter()
                .filter_map(|&(k, v)| (k == key).then_some(v))
                .collect::<Vec<_>>()
        };
        let urls = values(&format!("remote.{remote}.url"));
        anyhow::ensure!(
            urls.last().is_some_and(|url| !url.is_empty()),
            "No URL configured for remote '{remote}'"
        );
        let merges = values(&format!("branch.{name}.merge"));
        anyhow::ensure!(
            merges
                .iter()
                .copied()
                .eq((!merge.is_empty()).then_some(merge)),
            "Cannot resolve a single upstream for '{name}'"
        );
        let rules = values(&format!("remote.{remote}.push"));
        anyhow::ensure!(
            rules.len() <= 1,
            "Multiple remote.{remote}.push rules. Use Git to push these explicitly."
        );
        if !rules.is_empty() {
            return Ok(None);
        }
        let mode = values("push.default").last().copied().unwrap_or("simple");
        // Git only sets an upstream automatically in upstream mode
        // when the push and fetch remotes agree.
        if merge.is_empty() && matches!(mode, "upstream" | "tracking") {
            let fetch = values(&format!("branch.{name}.remote"));
            let auto = [
                "config",
                "--bool",
                "--default=false",
                "--get",
                "push.autoSetupRemote",
            ];
            if fetch.last().copied().unwrap_or(default_remote) == remote
                && git(&self.root, &auto)?.starts_with(b"true")
            {
                return Ok(Some("current".into()));
            }
        }
        Ok(Some(mode.to_owned()))
    }
}
