//! Preflight for a confirmed hard reset. Only Git's index and tracked working
//! tree go into a stash. In particular it cannot restore an untracked folder
//! that replaced a tracked file.

use super::{BranchHead, Repo};
use crate::{check_file_name, git};
use anyhow::{ensure, Context, Result};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

impl Repo {
    // A hard reset and Git's autostash both restore a tree over local
    // files. An indexed path can now be an untracked directory on disk.
    pub(crate) fn check_stash_paths(&self, target: &str, action: &str) -> Result<()> {
        self.check_new_paths(target, action)?;
        let index = git(&self.root, &["ls-files", "-v", "--stage", "-z"])?;
        let mut directories = HashSet::new();
        for row in std::str::from_utf8(&index)?.split_terminator('\0') {
            let (prefix, name) = row.split_once('\t').context("Invalid index entry")?;
            ensure!(
                prefix.starts_with("H 100") && prefix.ends_with(" 0"),
                "Cannot back up a skipped, unmerged or special entry: {name}"
            );
            check_file_name(name)?;
            let file = Path::new(name);
            for part in file.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
                let parent = part != file;
                if parent && !directories.insert(part) {
                    break;
                }
                let allowed = match self.root.join(part).symlink_metadata() {
                    Ok(meta) if parent => meta.is_dir() && !meta.is_symlink(),
                    Ok(meta) => meta.is_file() && !meta.is_symlink(),
                    Err(e) if e.kind() == ErrorKind::NotFound => true,
                    Err(e) => return Err(e.into()),
                };
                ensure!(allowed, "{action} would replace '{}'", part.display());
            }
        }
        let tree = git(&self.root, &["ls-tree", "-r", "-z", target])?;
        ensure!(
            std::str::from_utf8(&tree)?
                .split_terminator('\0')
                .all(|row| row.starts_with("100")),
            "{action} does not support a target with links or submodules"
        );
        Ok(())
    }

    /// Save both trees without touching either. Applying with --index on a
    /// branch at the stash's first parent also restores partially staged files.
    pub(super) fn save_reset_changes(
        &self,
        expected: &BranchHead,
        target: &str,
    ) -> Result<Option<String>> {
        self.check_stash_paths(target, "Hard reset")?;
        let root = &self.root;
        let description = format!(
            "WEEP before hard reset of {} at {}",
            expected.branch,
            &expected.id[..7]
        );
        let index = git(root, &["write-tree"])?;
        let raw = git(root, &["stash", "create", &description])?;
        let id = std::str::from_utf8(&raw)?.trim();
        if id.is_empty() {
            git(root, &["diff", "--cached", "--quiet", "HEAD", "--"])
                .context("Could not save staged changes")?;
            git(root, &["diff", "--quiet", "--"]).context("Could not save local changes")?;
            return Ok(None);
        }
        ensure!(
            matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Git returned an invalid stash ID"
        );
        let base = git(root, &["rev-parse", "--verify", &format!("{id}^1")])?;
        let saved = git(
            root,
            &["rev-parse", "--verify", &format!("{id}^2^{{tree}}")],
        )?;
        ensure!(
            std::str::from_utf8(&base)?.trim() == expected.id && index == saved,
            "The branch or index changed while saving local changes"
        );
        git(root, &["stash", "store", "-m", &description, id])?;
        let tip = git(root, &["rev-parse", "--verify", "refs/stash"])?;
        ensure!(
            std::str::from_utf8(&tip)?.trim() == id,
            "Cannot verify stash {id}"
        );
        ensure!(
            git(root, &["write-tree"])? == index
                && git(root, &["diff", "--quiet", "--no-ext-diff", id, "--"]).is_ok(),
            "Files changed during backup. Review stash {id} before trying again."
        );
        Ok(Some(id.into()))
    }

    /// On a checkout that ignores the executable bit, comparing contents
    /// cannot tell whether dropping the index will lose a permission change.
    pub(super) fn check_staged_modes(&self) -> Result<()> {
        let Ok(value) = git(&self.root, &["config", "--bool", "core.filemode"]) else {
            return Ok(());
        };
        if value.strip_suffix(b"\n") != Some(b"false") {
            return Ok(());
        }
        let raw = git(
            &self.root,
            &["diff", "--cached", "--no-renames", "--raw", "-z"],
        )?;
        for row in raw.split(|&b| b == 0).step_by(2) {
            if row.starts_with(b":100755 100644 ")
                || row.starts_with(b":100644 100755 ")
                || row.starts_with(b":000000 100755 ")
            {
                anyhow::bail!("An executable bit exists only in the index. Use Soft to keep it.");
            }
        }
        Ok(())
    }
}
