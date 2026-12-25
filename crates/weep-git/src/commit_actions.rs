//! Actions on a history row. The row supplies an object id, never a revision expression.

mod recovery;

use crate::conflict::{sentence, switched};
use crate::{git, git_report, parse_status_entries, Repo, Status};
use anyhow::{ensure, Context, Result};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchHead {
    pub branch: String,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetMode {
    Soft,
    Mixed,
    Keep,
    Hard,
}

impl Repo {
    fn commit_target(&self, id: &str) -> Result<String> {
        ensure!(
            matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Expected a full commit ID"
        );
        // Peeling verifies the object type. Equality rejects annotated tags and
        // a 40-digit abbreviation in a SHA-256 repository.
        let target = format!("{id}^{{commit}}");
        let commit = git(&self.root, &["rev-parse", "--verify", &target]).map_err(sentence)?;
        ensure!(
            std::str::from_utf8(&commit)?
                .trim()
                .eq_ignore_ascii_case(id),
            "Expected a full commit ID"
        );
        self.check_no_operation()?;
        // Checkout and switch prefer a same-named branch even over a full id.
        Ok(target)
    }

    pub fn checkout_commit(&self, id: &str) -> Result<String> {
        let target = self.commit_target(id)?;
        git_report(
            &self.root,
            &[
                "checkout",
                "--detach",
                "--no-overwrite-ignore",
                "--no-recurse-submodules",
                &target,
                "--",
            ],
        )
        .map(|report| switched(&report))
        .map_err(sentence)
    }

    pub fn create_branch_at(&self, name: &str, id: &str) -> Result<String> {
        self.check_branch_name(name)?;
        let target = self.commit_target(id)?;
        self.switch_branch(&["-c", name, "--no-recurse-submodules", "--", &target])
    }

    /// The branch and tip shown in the confirmation, from the same Git process.
    pub fn current_branch_head(&self) -> Result<BranchHead> {
        let out = git(
            &self.root,
            &[
                "rev-parse",
                "--revs-only",
                "HEAD",
                "--symbolic-full-name",
                "HEAD",
                "--",
            ],
        )?;
        let mut lines = std::str::from_utf8(&out)?.lines();
        let id = lines.next().context("The branch has no commits")?;
        let branch = lines
            .next()
            .and_then(|line| line.strip_prefix("refs/heads/"))
            .context("Check out a local branch first")?;
        Ok(BranchHead {
            branch: branch.into(),
            id: id.into(),
        })
    }

    // Unlike checkout, pull and reset have no --no-overwrite-ignore. Protect
    // paths absent from the index that Git would populate from the target tree.
    pub(super) fn check_new_paths(&self, target: &str, action: &str) -> Result<()> {
        let added = git(
            &self.root,
            &[
                "diff",
                "--cached",
                "--no-renames",
                "--name-only",
                "--diff-filter=D",
                "-z",
                target,
                "--",
            ],
        )?;
        for name in std::str::from_utf8(&added)?.split_terminator('\0') {
            self.check_absent(name, action)?;
        }
        Ok(())
    }

    pub(super) fn check_absent(&self, name: &str, action: &str) -> Result<()> {
        crate::check_file_name(name)?;
        let mut path = self.root.clone();
        let mut parts = Path::new(name).components().peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            match path.symlink_metadata() {
                Err(e) if e.kind() == ErrorKind::NotFound => break,
                Err(e) => return Err(e.into()),
                Ok(meta) if parts.peek().is_some() && meta.is_dir() && !meta.is_symlink() => {}
                Ok(_) => anyhow::bail!(
                    "{action} would overwrite '{}'. Move it first.",
                    self.relative(&path)
                ),
            }
        }
        Ok(())
    }

    fn check_reset_index(&self, mode: ResetMode) -> Result<()> {
        let status = git(
            &self.root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=no",
                "--ignore-submodules=none",
            ],
        )?;
        let mut staged = HashSet::new();
        for entry in parse_status_entries(&status, &self.root) {
            ensure!(
                entry.status != Status::Conflict,
                "Resolve all conflicts first"
            );
            ensure!(
                mode == ResetMode::Soft || !entry.staged || !entry.unstaged,
                "'{}' has staged and unstaged changes. Use Soft to keep both versions.",
                entry.path.display()
            );
            if mode != ResetMode::Soft && entry.staged && entry.status != Status::Deleted {
                staged.insert(entry.path);
            }
        }
        // Status hides working tree changes for skip-worktree (S) and
        // assume-unchanged (lowercase) paths. The index may hold the only copy.
        if !staged.is_empty() {
            self.check_staged_modes()?;
            let flags = git(&self.root, &["ls-files", "-v", "-z"])?;
            for row in flags.split(|&b| b == 0) {
                if let [b'S' | b'a'..=b'z', b' ', name @ ..] = row {
                    let path = self.root.join(String::from_utf8_lossy(name).as_ref());
                    ensure!(
                        !staged.contains(&path),
                        "Git skips checking '{}'. Use Soft to keep its staged version.",
                        path.display()
                    );
                }
            }
        }
        Ok(())
    }

    pub fn reset_branch(&self, expected: &BranchHead, id: &str, mode: ResetMode) -> Result<String> {
        let target = self.commit_target(id)?;
        let ensure_current = || -> Result<()> {
            ensure!(
                &self.current_branch_head()? == expected,
                "The current branch or its tip changed. Review the reset again."
            );
            self.check_no_operation()
        };
        ensure_current()?;
        // Git can replace files or the index before it discovers a locked ref.
        let lock = format!("refs/heads/{}.lock", expected.branch);
        let path = git(&self.root, &["rev-parse", "--git-path", &lock])?;
        ensure!(
            !self
                .root
                .join(std::str::from_utf8(&path)?.trim_end())
                .try_exists()?,
            "The branch is locked by another Git operation."
        );
        let mut recovery = None;
        if mode != ResetMode::Hard {
            self.check_reset_index(mode)?;
        }
        let flag = match mode {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Keep => {
                self.check_new_paths(&target, "Reset")?;
                "--keep"
            }
            ResetMode::Hard => {
                recovery = self.save_reset_changes(expected, &target)?;
                "--hard"
            }
        };
        let report = recovery
            .as_ref()
            .map(|id| {
                format!(
                    "Tracked changes saved in stash {} on {}.",
                    &id[..12],
                    &expected.id[..7]
                )
            })
            .unwrap_or_default();
        let reset = || -> Result<()> {
            ensure_current()?;
            // A build can create ignored files while the stash is being written.
            if mode == ResetMode::Hard {
                self.check_new_paths(&target, "Reset")?;
            }
            git_report(
                &self.root,
                &["reset", flag, "--no-recurse-submodules", &target, "--"],
            )
            .map_err(sentence)?;
            Ok(())
        };
        reset().with_context(|| format!("Check branch and file status. {report}"))?;
        let message = format!("Reset '{}' to {}", expected.branch, &id[..7]);
        Ok(if report.is_empty() {
            message
        } else {
            format!("{message}. {report}")
        })
    }
}

#[cfg(test)]
mod tests;
