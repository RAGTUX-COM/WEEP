//! Bind a destructive file action to the versions shown for confirmation.
//! A status letter alone cannot distinguish two edits of the same file.

use crate::{git, paths_fit_args, trash_file, IndexAction, Repo, Status, StatusEntry, LITERAL};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;

pub struct RevertPlan {
    repo: Repo,
    entries: Vec<StatusEntry>,
    before: Versions,
}

#[derive(PartialEq)]
struct Versions {
    branch: String,
    head: Option<String>,
    index: Vec<u8>,
    files: Vec<u8>,
}

impl StatusEntry {
    /// A reason known from the displayed row alone. A later check still
    /// validates the actual paths, index and file contents on disk.
    pub fn revert_blocker(&self) -> Option<&'static str> {
        match self.status {
            Status::Conflict => Some("Resolve the conflict first."),
            Status::Ignored => Some("Ignored files cannot be reverted."),
            Status::Recreated => Some("Unstage the deletion before reverting the file on disk."),
            Status::Added | Status::Renamed | Status::Deleted if self.staged && self.unstaged => {
                Some("Save the staged version before reverting. It differs from the working copy.")
            }
            _ => None,
        }
    }
}

impl Repo {
    pub fn prepare_revert(&self, entries: Vec<StatusEntry>) -> Result<RevertPlan> {
        let before = self.revert_versions(&entries)?;
        Ok(RevertPlan {
            repo: self.clone(),
            entries,
            before,
        })
    }

    fn revert_versions(&self, entries: &[StatusEntry]) -> Result<Versions> {
        let branch = self
            .branch()
            .context("Cannot determine the current branch")?;
        let head = self.head_id();
        let current: HashMap<_, _> = self
            .status_entries()?
            .into_iter()
            .map(|e| (e.path.clone(), e))
            .collect();
        let mut paths = Vec::new();
        let mut disk = Vec::new();
        for entry in entries {
            let path = &entry.path;
            let name = self.relative(path);
            ensure!(
                current.get(path) == Some(entry),
                "'{name}' changed. Review it and try again."
            );
            if let Some(reason) = entry.revert_blocker() {
                anyhow::bail!("'{name}': {reason}");
            }
            self.check_revert_path(path, entry.status == Status::Deleted)?;
            if let Some(old) = &entry.old_path {
                self.check_revert_path(old, true)?;
                paths.push(self.relative(old));
            }
            if entry.status != Status::Deleted {
                ensure!(path.try_exists()?, "'{name}' is no longer on disk.");
                disk.push(name.clone());
            }
            paths.push(name);
        }
        let mut args = vec![LITERAL, "ls-files", "--stage", "-v", "-z", "--"];
        if paths_fit_args(paths.iter().map(String::as_str)) {
            args.extend(paths.iter().map(String::as_str));
        }
        let index = git(&self.root, &args)?;
        // Compare the actual bytes, including line endings. No object is
        // written, no clean filter runs, and binary files need no decoding.
        let mut files = Vec::new();
        let mut batch = vec!["hash-object", "--no-filters", "--"];
        for name in &disk {
            if batch.len() > 3 && !paths_fit_args(batch.iter().copied().chain([name.as_str()])) {
                files.extend(git(&self.root, &batch)?);
                batch.truncate(3);
            }
            batch.push(name);
        }
        if batch.len() > 3 {
            files.extend(git(&self.root, &batch)?);
        }
        Ok(Versions {
            branch,
            head,
            index,
            files,
        })
    }
}

impl RevertPlan {
    pub fn entries(&self) -> &[StatusEntry] {
        &self.entries
    }

    pub fn apply(self) -> Result<()> {
        let repo = &self.repo;
        ensure!(
            repo.revert_versions(&self.entries)? == self.before,
            "The branch, index or file changed. Review the changes before reverting."
        );
        let tracked: Vec<_> = self
            .entries
            .iter()
            .filter(|e| !matches!(e.status, Status::Untracked | Status::Ignored))
            .collect();
        // Checkout below updates both the index and the work tree.
        repo.apply_index_action(&tracked, IndexAction::CheckRevert)?;
        for entry in &self.entries {
            let path = &entry.path;
            repo.check_revert_path(path, entry.status == Status::Deleted)?;
            if matches!(
                entry.status,
                Status::Renamed | Status::Modified | Status::Deleted
            ) {
                let original = entry.old_path.as_ref().unwrap_or(path);
                if original != path {
                    repo.check_revert_path(original, true)?;
                }
                let id = self
                    .before
                    .head
                    .as_deref()
                    .context("No commit to restore")?;
                git(
                    &repo.root,
                    &[
                        LITERAL,
                        "checkout",
                        "--quiet",
                        id,
                        "--",
                        &repo.relative(original),
                    ],
                )?;
            }
            if matches!(entry.status, Status::Added | Status::Renamed) {
                ensure!(
                    path.try_exists()?,
                    "'{}' is missing from disk",
                    path.display()
                );
                git(
                    &repo.root,
                    &[
                        LITERAL,
                        "rm",
                        "--quiet",
                        "--cached",
                        "--",
                        &repo.relative(path),
                    ],
                )?;
            }
            if matches!(
                entry.status,
                Status::Added | Status::Renamed | Status::Untracked
            ) {
                trash_file(path)?;
            }
        }
        Ok(())
    }
}
