//! Fetch exactly the selected upstream. Only integrate it once the branch,
//! local tip and upstream still match, after the potentially slow network I/O.

mod policy;
#[cfg(test)]
mod tests;
use crate::{git, git_command, git_report, Repo};
use anyhow::{ensure, Context, Result};
use policy::Policy;
use std::collections::HashSet;

#[derive(PartialEq, Eq)]
struct Source {
    branch: String,
    tip: Option<String>,
    remote: String,
    upstream: String,
    // A remote URL can include credentials. Keep this out of Debug and reports.
    endpoint: Vec<u8>,
    policy: Policy,
}

/// Branch and configured remote/ref shown by the UI. A tracking name
/// like `team/feature/x` alone cannot distinguish remote names with slashes.
#[derive(Clone, Debug)]
pub struct PullTarget {
    pub branch: String,
    pub remote: Option<(String, String)>,
}

impl crate::BranchRow {
    pub fn pull_target(&self) -> PullTarget {
        PullTarget {
            branch: self.name.clone(),
            remote: self.remote.clone(),
        }
    }
}

pub struct PendingPull {
    pub(super) repo: Repo,
    source: Source,
    pub(super) target: String,
}

impl Repo {
    fn pull_source(&self, expected: &str) -> Result<Source> {
        let current = git(&self.root, &["branch", "--show-current"])?;
        ensure!(
            !expected.is_empty() && current.trim_ascii() == expected.as_bytes(),
            "The current branch changed. Review the pull again."
        );
        let config = git(&self.root, &["config", "-z", "--get-regexp",
            r"^(branch\..*\.(remote|merge|rebase)|pull\.(rebase|ff|squash|autostash)|(merge|rebase)\.autostash|submodule\.recurse)$",
        ]).with_context(|| format!("Set an upstream for '{expected}' before pulling."))?;
        let (remote, upstream, policy) = policy::read(std::str::from_utf8(&config)?, expected)?;
        ensure!(
            upstream.starts_with("refs/heads/"),
            "Expected a branch as upstream"
        );
        git(&self.root, &["check-ref-format", upstream])?;
        let endpoint = if remote == "." {
            Vec::new()
        } else {
            git(&self.root, &["remote", "get-url", "--", remote])?
        };
        // A first pull can populate an unborn branch.
        Ok(Source {
            branch: expected.into(),
            tip: self.head_id(),
            remote: remote.into(),
            upstream: upstream.into(),
            endpoint,
            policy,
        })
    }

    fn fetch_tip(&self, source: &Source) -> Result<String> {
        if source.remote == "." {
            // A local upstream is a ref, even if a URL rewrite matches ".".
            let id = git(
                &self.root,
                &["show-ref", "--verify", "--hash", &source.upstream],
            )?;
            return Ok(std::str::from_utf8(&id)?.trim().into());
        }
        // Consume this fetch's own result. Neither a remote-tracking ref nor
        // .git/FETCH_HEAD can identify it after another process fetches.
        let out = git(
            &self.root,
            &[
                "fetch",
                "--porcelain",
                "--verbose",
                "--show-forced-updates",
                "--no-recurse-submodules",
                "--",
                &source.remote,
                &source.upstream,
            ],
        )?;
        let output = std::str::from_utf8(&out)?;
        let mut fetched = output.lines().filter_map(|line| {
            let (prefix, name) = line.rsplit_once(' ')?;
            (name == "FETCH_HEAD").then_some(prefix.rsplit_once(' ')?.1)
        });
        let id = fetched
            .next()
            .context("No commit fetched for the selected upstream")?;
        ensure!(fetched.next().is_none(), "Expected a single fetched commit");
        ensure!(
            !output.lines().any(|line| line.starts_with("+ ")),
            "Upstream history was rewritten. Review the fetched changes in Git before pulling."
        );
        Ok(id.into())
    }

    pub fn fetch_for_pull(&self, expected: &str) -> Result<PendingPull> {
        self.check_no_operation()?;
        self.fetch_source(self.pull_source(expected)?)
    }

    pub fn fetch_selected(&self, shown: &PullTarget) -> Result<PendingPull> {
        self.check_no_operation()?;
        let source = self.pull_source(&shown.branch)?;
        let matches = match &shown.remote {
            Some((remote, name)) => {
                source.remote == *remote
                    && source.upstream.strip_prefix("refs/heads/") == Some(name.as_str())
            }
            // An unborn local branch has no row in for-each-ref.
            None => source.tip.is_none(),
        };
        ensure!(matches, "The upstream changed. Review the pull again.");
        self.fetch_source(source)
    }

    fn fetch_source(&self, source: Source) -> Result<PendingPull> {
        let target = self.fetch_tip(&source)?;
        ensure!(
            matches!(target.len(), 40 | 64) && target.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid fetched commit"
        );
        Ok(PendingPull {
            repo: self.clone(),
            source,
            target,
        })
    }

    pub fn pull_on(&self, expected: &str) -> Result<String> {
        self.fetch_for_pull(expected)?.apply()
    }

    pub fn pull(&self) -> Result<String> {
        let current = git(&self.root, &["branch", "--show-current"])?;
        self.pull_on(std::str::from_utf8(&current)?.trim())
    }

    pub(super) fn is_ancestor(&self, old: &str, new: &str) -> Result<bool> {
        let out = git_command(&self.root, &["merge-base", "--is-ancestor", old, new]).output()?;
        match out.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => anyhow::bail!("Cannot determine the relationship between the two commits"),
        }
    }

    // A previous fetch can consume the forced-update marker. When the
    // remote-tracking reflog still knows the old fork, don't replay dropped
    // upstream commits as local changes or push them back on sync.
    fn check_pull_base(&self, branch: &str, tip: &str, target: &str) -> Result<()> {
        let local = format!("refs/heads/{branch}");
        let upstream = git(
            &self.root,
            &["for-each-ref", "--format=%(upstream)", &local],
        )?;
        let tracking = std::str::from_utf8(&upstream)?.trim();
        if tracking.is_empty() {
            return Ok(());
        }
        let fork =
            git_command(&self.root, &["merge-base", "--fork-point", tracking, tip]).output()?;
        match fork.status.code() {
            Some(0) => {
                let base = std::str::from_utf8(&fork.stdout)?.trim();
                ensure!(self.is_ancestor(base, target)?,
                    "Upstream history was rewritten. Review the old branch base in Git before pulling.");
                Ok(())
            }
            // No such point in the retained reflog, as with a new upstream.
            Some(1) => Ok(()),
            _ => anyhow::bail!("Cannot verify the branch base for '{tracking}'"),
        }
    }

    // A directory rename can introduce a file at a path absent from *both*
    // input trees. Even a conflicted merge can write it before stopping.
    fn check_merged_paths(&self, local: &str, incoming: &str) -> Result<()> {
        let out = git_command(
            &self.root,
            &[
                "merge-tree",
                "--write-tree",
                "--name-only",
                "-z",
                local,
                incoming,
            ],
        )
        .output()?;
        ensure!(
            matches!(out.status.code(), Some(0 | 1)),
            "Cannot preview the merge: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        let tree = out.stdout.split(|b| *b == 0).next().unwrap_or_default();
        let tree = std::str::from_utf8(tree)?;
        ensure!(
            tree.len() == local.len() && tree.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid merge preview"
        );
        self.check_new_paths(tree, "Pull")
    }

    // A replayed commit can add a path and a later one delete it. Comparing
    // just the tips misses ignored data now living under that path.
    fn check_replay(&self, local: &str, incoming: &str) -> Result<()> {
        let range = format!("{incoming}..{local}");
        let changed = git(
            &self.root,
            &[
                "log",
                "--format=",
                "--name-only",
                "-z",
                "-m",
                "--no-renames",
                &range,
                "--",
            ],
        )?;
        let files = git(&self.root, &["ls-files", "-z"])?;
        let mut known: HashSet<_> = std::str::from_utf8(&files)?
            .split_terminator('\0')
            .collect();
        for path in std::str::from_utf8(&changed)?.split_terminator('\0') {
            if known.insert(path) {
                self.check_absent(path, "Rebase")?;
            }
        }
        Ok(())
    }
}

impl PendingPull {
    pub fn apply(self) -> Result<String> {
        let Self {
            repo,
            source,
            target,
        } = self;
        let branch = &source.branch;
        repo.check_no_operation()?;
        ensure!(
            repo.pull_source(branch)? == source,
            "The local commit or upstream changed. Review the pull again."
        );
        let local = source.tip.as_deref();
        let diverged = if let Some(tip) = local {
            if tip == target {
                return Ok("Already up to date.".into());
            }
            let ahead = !repo.is_ancestor(tip, &target)?;
            if ahead {
                repo.check_pull_base(branch, tip, &target)?;
                if repo.is_ancestor(&target, tip)? {
                    return Ok("Already up to date.".into());
                }
            }
            ahead
        } else {
            false
        };
        let mut args = source.policy.command(diverged)?;
        let revision = format!("{target}^{{commit}}");
        repo.check_new_paths(&revision, "Pull")?;
        if let Some(tip) = local.filter(|_| args.contains(&"--autostash")) {
            let tracked = git(
                &repo.root,
                &["status", "--porcelain", "--untracked-files=no"],
            )?;
            if !tracked.is_empty() {
                repo.check_stash_paths(tip, "Pull with autostash")?;
            }
        }
        if let Some(tip) = local.filter(|_| diverged) {
            repo.check_merged_paths(tip, &revision)?;
            if args[0] == "rebase" {
                repo.check_replay(tip, &revision)?;
            }
        }
        // No second fetch. Both commands receive an immutable object name.
        args.extend(["--", &revision]);
        repo.check_no_operation()?;
        let still_current = if let Some(tip) = local {
            let head = repo.current_branch_head()?;
            head.branch == *branch && head.id == tip
        } else {
            let name = git(&repo.root, &["branch", "--show-current"])?;
            name.trim_ascii() == branch.as_bytes() && repo.head_id().is_none()
        };
        ensure!(
            still_current,
            "The current branch or commit changed. Review the pull again."
        );
        git_report(&repo.root, &args)
    }
}
