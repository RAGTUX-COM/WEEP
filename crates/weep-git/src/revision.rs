use crate::{full_id, git, parse_name_status, Repo, Status, StatusEntry, LITERAL};
use anyhow::{ensure, Context, Result};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Maximum size of either side of a file comparison, including unsaved edits.
pub const MAX_REVISION_BYTES: u64 = 4 * 1024 * 1024;

fn full_branch_ref(name: &str) -> bool {
    name.starts_with("refs/heads/") || name.starts_with("refs/remotes/")
}

fn revision_entries(out: &[u8], root: &Path) -> Result<Vec<StatusEntry>> {
    let records = std::str::from_utf8(out).context("A changed path is not UTF-8")?;
    // Git uses '/' only. A literal '\' aliases a different file on Windows,
    // and a drive prefix would make Path::join drop the repository root.
    #[cfg(windows)]
    for name in records.split('\0') {
        ensure!(
            !name.contains('\\')
                && !matches!(
                    Path::new(name).components().next(),
                    Some(Component::Prefix(_))
                ),
            "Cannot represent Git path {name:?} on Windows"
        );
    }
    Ok(parse_name_status(records.as_bytes(), root))
}

/// The file list pins both commits before the user chooses a file. Only
/// the working tree is read live when opening that file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisionDiff {
    /// None for the empty tree before the root commit.
    pub source_id: Option<String>,
    /// None for the working tree, including staged and unstaged changes.
    pub target_id: Option<String>,
    pub entries: Vec<StatusEntry>,
}

impl RevisionDiff {
    pub fn rename_source(&self, destination: &Path) -> Option<&Path> {
        self.entries
            .iter()
            .find(|e| e.path == destination && e.status == Status::Renamed)?
            .old_path
            .as_deref()
    }

    /// A path-limited log can report the source as deleted even when the
    /// full commit pairs it with its destination.
    pub fn path_after_rename<'a>(&'a self, path: &'a Path) -> &'a Path {
        let mut result = path;
        for entry in &self.entries {
            if entry.path == path {
                return path;
            }
            if entry.status == Status::Renamed && entry.old_path.as_deref() == Some(path) {
                result = &entry.path;
            }
        }
        result
    }
}

impl Repo {
    /// A commit against its first parent, also for a merge.
    pub fn commit_diff(&self, id: &str) -> Result<RevisionDiff> {
        let (target, parent) = self.commit_and_parent(id)?;
        self.revision_diff(parent, Some(target))
    }

    /// The chosen commit on the left, HEAD or the working tree on the right.
    pub fn compare_commit(&self, id: &str, working_tree: bool) -> Result<RevisionDiff> {
        let (source, _) = self.commit_and_parent(id)?;
        self.compare_to_current(source, working_tree)
    }

    /// A full branch ref or a short name (local first, then remote).
    /// Exact ref lookup avoids resolving a tag or revision expression.
    pub fn compare_branch(&self, name: &str, working_tree: bool) -> Result<RevisionDiff> {
        self.compare_to_current(self.branch_tip(name)?, working_tree)
    }

    pub(super) fn branch_tip(&self, name: &str) -> Result<String> {
        let lookup = |full: &str| git(&self.root, &["show-ref", "--hash", "--verify", full]);
        let out = if full_branch_ref(name) {
            lookup(name)
        } else {
            lookup(&format!("refs/heads/{name}"))
                .or_else(|_| lookup(&format!("refs/remotes/{name}")))
        }
        .with_context(|| format!("Cannot find branch {name}"))?;
        Ok(std::str::from_utf8(&out)?.trim().to_owned())
    }

    /// The commit ID and original text for Current File. Use the absolute
    /// path at that commit, which can differ from the open document's name.
    pub fn compare_file_text(&self, reference: &str, path: &Path) -> Result<(String, String)> {
        let id = if full_branch_ref(reference) {
            self.branch_tip(reference)?
        } else {
            ensure!(
                full_id(reference),
                "Expected a full branch ref or commit ID"
            );
            reference.to_owned()
        };
        let (commit, _) = self.commit_and_parent(&id)?;
        // A 40-digit prefix in a SHA-256 repository is still an abbreviation.
        ensure!(
            commit.eq_ignore_ascii_case(&id),
            "Expected a full commit ID"
        );
        let text = self.revision_text(Some(&commit), path)?;
        Ok((commit, text))
    }

    fn commit_and_parent(&self, id: &str) -> Result<(String, Option<String>)> {
        ensure!(
            id == "HEAD"
                || ((4..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid commit ID"
        );
        let rev = format!("{id}^{{commit}}");
        // --parents drops the real parent at a shallow boundary. The raw
        // header preserves it, so a missing parent fails the diff instead
        // of showing every file as added.
        let out = git(
            &self.root,
            &[
                "rev-list",
                "-1",
                "--pretty=raw",
                "--end-of-options",
                &rev,
                "--",
            ],
        )?;
        let text = String::from_utf8_lossy(&out);
        let mut header = text.lines().take_while(|line| !line.is_empty());
        let commit = header
            .next()
            .and_then(|l| l.strip_prefix("commit "))
            .context("Commit not found")?;
        ensure!(
            id == "HEAD" || commit.starts_with(&id.to_ascii_lowercase()),
            "Ambiguous commit ID"
        );
        let parent = header.nth(1).and_then(|l| l.strip_prefix("parent "));
        Ok((commit.to_owned(), parent.map(str::to_owned)))
    }

    fn compare_to_current(&self, source: String, working_tree: bool) -> Result<RevisionDiff> {
        let target = if working_tree {
            None
        } else {
            Some(self.head_id().context("No commit at HEAD")?)
        };
        self.revision_diff(Some(source), target)
    }

    /// Re-read tracked changes against the original base, even after checkout.
    pub fn compare_worktree(&self, source_id: &str) -> Result<RevisionDiff> {
        self.revision_diff(Some(source_id.to_owned()), None)
    }

    fn revision_diff(
        &self,
        source_id: Option<String>,
        target_id: Option<String>,
    ) -> Result<RevisionDiff> {
        ensure!(
            source_id.as_deref().is_none_or(full_id) && target_id.as_deref().is_none_or(full_id),
            "Invalid revision"
        );
        let mut args = if target_id.is_some() {
            vec!["diff-tree", "--root", "--no-commit-id", "-r"]
        } else {
            vec!["--no-optional-locks", "diff"]
        };
        args.extend([
            "--no-ext-diff",
            "--no-textconv",
            "-M",
            "-z",
            "--name-status",
        ]);
        args.extend(source_id.as_deref());
        args.extend(target_id.as_deref());
        args.push("--");
        let out = git(&self.root, &args)?;
        Ok(RevisionDiff {
            entries: revision_entries(&out, &self.root)?,
            source_id,
            target_id,
        })
    }

    /// None denotes an absent side of an addition or deletion. A missing
    /// file, unreadable blob or unsupported format is an error instead.
    pub fn revision_texts(
        &self,
        diff: &RevisionDiff,
        entry: &StatusEntry,
    ) -> Result<(Option<String>, Option<String>)> {
        let source = diff.source_id.as_deref();
        let target = diff.target_id.as_deref();
        ensure!(
            source.is_none_or(full_id) && target.is_none_or(full_id),
            "Invalid revision"
        );
        self.diff_texts(source, target, entry)
    }

    /// The live card uses HEAD and the working tree. A missing side is
    /// determined by status, never by a failed or unsupported read.
    pub fn changed_texts(&self, entry: &StatusEntry) -> Result<(Option<String>, Option<String>)> {
        self.diff_texts(Some("HEAD"), None, entry)
    }

    fn diff_texts(
        &self,
        source: Option<&str>,
        target: Option<&str>,
        entry: &StatusEntry,
    ) -> Result<(Option<String>, Option<String>)> {
        let old = if matches!(entry.status, Status::Added | Status::Untracked) {
            None
        } else {
            let path = entry.old_path.as_deref().unwrap_or(&entry.path);
            let id = source.context("Missing source commit")?;
            Some(self.revision_text(Some(id), path)?)
        };
        let new = if entry.status == Status::Deleted {
            None
        } else {
            Some(self.revision_text(target, &entry.path)?)
        };
        Ok((old, new))
    }

    fn revision_relative<'a>(&self, path: &'a Path) -> Result<&'a Path> {
        let rel = path.strip_prefix(&self.root)?;
        ensure!(
            !rel.as_os_str().is_empty()
                && rel.components().all(|c| matches!(c, Component::Normal(_))),
            "Invalid repository path"
        );
        Ok(rel)
    }

    fn revision_text(&self, id: Option<&str>, path: &Path) -> Result<String> {
        let bytes = match id {
            Some(id) => self.tree_bytes(id, self.revision_relative(path)?)?,
            None => self.working_bytes(path)?,
        };
        ensure!(
            bytes.len() as u64 <= MAX_REVISION_BYTES,
            "File exceeds 4 MiB"
        );
        ensure!(!bytes.contains(&0), "Cannot display a binary file");
        String::from_utf8(bytes).context("File is not UTF-8 text")
    }

    fn tree_bytes(&self, id: &str, rel: &Path) -> Result<Vec<u8>> {
        ensure!(id == "HEAD" || full_id(id), "Invalid commit ID");
        ensure!(rel.to_str().is_some(), "File name is not UTF-8");
        let name = self.relative(rel);
        let out = git(&self.root, &[LITERAL, "ls-tree", "-lz", id, "--", &name])?;
        let (header, listed) = std::str::from_utf8(&out)?
            .split_once('\t')
            .with_context(|| format!("Missing file in commit {id}: {name}"))?;
        ensure!(
            listed.strip_suffix('\0') == Some(&name),
            "Unexpected file in commit"
        );
        let mut fields = header.split_whitespace();
        ensure!(
            matches!(fields.next(), Some("100644" | "100755")) && fields.next() == Some("blob"),
            "Cannot display links or submodules"
        );
        let blob = fields.next().context("Missing blob ID")?;
        let size = fields.next().context("Missing blob size")?.parse::<u64>()?;
        ensure!(size <= MAX_REVISION_BYTES, "File exceeds 4 MiB");
        self.blob(blob)
    }

    /// Git Edit and F4 recheck the file on demand, even if the preview
    /// was never expanded or the file was replaced since the last scan.
    pub fn revision_edit_path(&self, path: &Path) -> Result<PathBuf> {
        self.working_text(path)?;
        Ok(path.to_owned())
    }

    /// A pathspec on the destination alone hides the other half of a staged rename.
    pub fn index_path_at_head(&self, path: &Path) -> Result<PathBuf> {
        let current = self.root.join(path);
        if current == self.root {
            return Ok(current);
        }
        let out = git(
            &self.root,
            &[
                "--no-optional-locks",
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "-M",
                "--diff-filter=R",
                "--name-status",
                "-z",
                "--",
            ],
        )?;
        for entry in revision_entries(&out, &self.root)? {
            if entry.path == current && entry.status == Status::Renamed {
                let old = entry.old_path.context("Missing rename source")?;
                self.revision_relative(&old)?;
                return Ok(old);
            }
        }
        Ok(current)
    }

    /// File History may come from another branch or a tab pinned before a
    /// checkout. Only follow the selected name's current lifetime, never a
    /// previous occupant of the same name or a copy's source.
    pub fn history_edit_path(&self, id: &str, at_commit: &Path, current: &Path) -> Result<PathBuf> {
        ensure!(full_id(id), "Invalid commit ID");
        self.revision_relative(at_commit)?;
        let head = self.head_id().context("No commit checked out")?;
        let missing = if let Err(error) = self.revision_edit_metadata(current) {
            let missing = error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            if !missing || at_commit != current {
                return Err(error);
            }
            let indexed = git(
                &self.root,
                &[LITERAL, "ls-files", "-z", "--", &self.relative(current)],
            )?;
            ensure!(
                indexed.is_empty(),
                "The file is missing from this working tree"
            );
            true
        } else {
            if head == id || at_commit != current || self.is_ancestor(id, &head)? {
                return self.traced_edit_path(&head, id, at_commit, current);
            }
            false
        };

        // A rename on another branch can be pending in the index here.
        // In either spelling the source must lead back to the same change.
        let diff = self.commit_diff(id)?;
        let old = diff
            .rename_source(at_commit)
            .context("Cannot trace the rename source")?;
        if !missing {
            ensure!(
                self.index_path_at_head(current)? == old,
                "The rename source changed"
            );
        }
        let parent = diff.source_id.as_deref().context("Missing rename parent")?;
        let log = self.commit_log(Some(parent), Some(old), 1)?;
        let change = log
            .commits
            .first()
            .context("Cannot trace the rename source")?;
        ensure!(
            log.matched_paths
                .get(&change.id)
                .is_some_and(|path| path == old),
            "The rename source changed"
        );
        self.traced_edit_path(&head, &change.id, old, if missing { old } else { current })
    }

    fn traced_edit_path(
        &self,
        head: &str,
        id: &str,
        at_commit: &Path,
        current: &Path,
    ) -> Result<PathBuf> {
        self.revision_relative(current)?;
        let name = self.relative(current);
        let indexed = git(&self.root, &[LITERAL, "ls-files", "-z", "--", &name])?;
        ensure!(
            indexed.strip_suffix(&[0]) == Some(name.as_bytes()),
            "The selected file is no longer tracked or has an unresolved conflict"
        );
        let mut expected = self.index_path_at_head(current)?;
        // --follow can omit a merge that took the file from its second parent.
        if head == id && expected == at_commit {
            let path = self.relative(at_commit);
            let tree = git(
                &self.root,
                &[LITERAL, "ls-tree", "-z", "--name-only", head, "--", &path],
            )?;
            ensure!(
                tree.strip_suffix(&[0]) == Some(path.as_bytes()),
                "The file is absent from HEAD"
            );
            return self.revision_edit_path(current);
        }
        // Stop at the parents of the selected commit, independently of the UI page size.
        let out = git(
            &self.root,
            &[
                LITERAL,
                "log",
                "--follow",
                "-z",
                "--name-status",
                "--format=%x00%H",
                head,
                "--not",
                &format!("{id}^@"),
                "--",
                &self.relative(&expected),
            ],
        )?;
        let records = std::str::from_utf8(&out)?
            .strip_prefix('\0')
            .unwrap_or_default();
        for record in records.split("\0\0") {
            let Some((commit, changes)) = record.split_once("\0\n") else {
                break;
            };
            let entries = revision_entries(changes.as_bytes(), &self.root)?;
            let [entry] = entries.as_slice() else { break };
            if entry.path != expected || entry.status == Status::Deleted {
                break;
            }
            if commit == id && entry.path == at_commit {
                return self.revision_edit_path(current);
            }
            match (&entry.status, &entry.old_path) {
                (Status::Modified, _) => {}
                (Status::Renamed, Some(old)) => expected = old.clone(),
                _ => break,
            }
        }
        anyhow::bail!(
            "Cannot trace '{}' at {} to '{}' in this checkout. The name may have been reused.",
            self.relative(at_commit),
            &id[..7],
            name
        )
    }

    pub fn working_text(&self, path: &Path) -> Result<String> {
        self.revision_text(None, path)
    }

    /// Reject indirections before accessing any component on disk.
    pub fn revision_edit_metadata(&self, path: &Path) -> Result<std::fs::Metadata> {
        let rel = self.revision_relative(path)?;
        let mut path = self.root.clone();
        let mut parts = rel.iter().peekable();
        while let Some(part) = parts.next() {
            #[cfg(windows)]
            ensure!(
                !part.as_encoded_bytes().contains(&b':'),
                "Invalid file name"
            );
            path.push(part);
            let meta = path.symlink_metadata()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
                ensure!(
                    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                    "Cannot follow a link"
                );
            }
            if parts.peek().is_some() {
                ensure!(meta.is_dir(), "Expected a directory");
            } else {
                ensure!(meta.is_file(), "Cannot display links or submodules");
                return Ok(meta);
            }
        }
        anyhow::bail!("Expected a file")
    }

    fn working_bytes(&self, path: &Path) -> Result<Vec<u8>> {
        self.revision_edit_metadata(path)?;
        let file = std::fs::File::open(path)?;
        ensure!(
            file.metadata()?.len() <= MAX_REVISION_BYTES,
            "File exceeds 4 MiB"
        );
        let mut bytes = Vec::new();
        file.take(MAX_REVISION_BYTES + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TestRepo;

    #[test]
    fn a_copy_or_an_exact_match_never_redirects_the_preview() {
        let root = Path::new("repo");
        let old = root.join("old");
        let mut diff = RevisionDiff {
            source_id: None,
            target_id: None,
            entries: revision_entries(b"C100\0old\0copy\0", root).unwrap(),
        };
        assert_eq!(diff.path_after_rename(&old), old);
        diff.entries = revision_entries(b"R100\0old\0new\0A\0old\0", root).unwrap();
        assert_eq!(diff.path_after_rename(&old), old);
    }

    #[test]
    fn file_history_edits_the_rename_even_after_the_old_name_is_taken() {
        let Some(t) = TestRepo::new(&[("src/old", "fruit"), ("other/old", "sibling")]) else {
            return;
        };
        let old = t.repo.root.join("src/old");
        let now = t.repo.root.join("src/new name");
        let id = t.git(&["rev-parse", "HEAD"]);
        t.git(&["mv", "src/old", "src/new name"]);
        t.git(&["commit", "-qm", "move"]);
        let rename = t.git(&["rev-parse", "HEAD"]);
        let edit = |path: &Path| t.repo.history_edit_path(id.trim(), &old, path);
        assert_eq!(edit(&now).unwrap(), now);
        t.write("src/new name", "changed");
        t.write("src/old", "unrelated");
        t.git(&["add", "-A"]);
        t.git(&["commit", "-qm", "reuse"]);
        assert_eq!(edit(&now).unwrap(), now);
        let log = t.repo.commit_log(None, Some(&now), 10).unwrap();
        let original = &log.matched_paths[id.trim()];
        assert_eq!(
            t.repo.compare_file_text(id.trim(), original).unwrap(),
            (id.trim().to_owned(), "fruit".to_owned())
        );
        assert_eq!(
            t.repo.history_edit_path(rename.trim(), &now, &now).unwrap(),
            now
        );
        assert!(edit(&old).unwrap_err().to_string().contains("reused"));
        assert!(edit(&t.repo.root.join("other/old")).is_err());
        t.git(&["rm", "--cached", "-q", "src/new name"]);
        assert!(edit(&now).is_err());
    }

    #[test]
    fn a_rename_on_another_branch_opens_only_its_traced_source() {
        let Some(t) = TestRepo::new(&[("src/old", "fruit"), ("info", "one")]) else {
            return;
        };
        let old = t.repo.root.join("src/old");
        let new = t.repo.root.join("src/new");
        t.git(&["switch", "-qc", "feature"]);
        t.write("info", "two");
        t.git(&["commit", "-qam", "unrelated"]);
        t.git(&["mv", "src/old", "src/new"]);
        t.git(&["commit", "-qm", "rename"]);
        let id = t.repo.head_id().unwrap();
        let edit = || t.repo.history_edit_path(&id, &new, &new);
        assert_eq!(edit().unwrap(), new);
        std::fs::remove_file(&new).unwrap();
        assert!(edit().is_err());
        t.git(&["restore", "src/new"]);
        t.git(&["switch", "-q", "trunk"]);
        t.write("src/old", "local edits");
        assert_eq!(edit().unwrap(), old);
        t.write("src/new", "untracked");
        assert!(edit().is_err());
        std::fs::remove_file(&new).unwrap();
        t.git(&["commit", "-qam", "edit locally"]);
        assert_eq!(edit().unwrap(), old);
        t.git(&["rm", "-q", "src/old"]);
        t.git(&["commit", "-qm", "delete"]);
        t.write("src/old", "unrelated");
        t.git(&["add", "src/old"]);
        t.git(&["commit", "-qm", "reuse"]);
        assert!(edit().is_err());
        t.write("src/new", "other occupant");
        t.git(&["add", "src/new"]);
        t.git(&["commit", "-qm", "occupy"]);
        assert!(edit().is_err());
    }

    #[test]
    fn an_equivalent_index_rename_must_share_its_source_history() {
        let Some(t) = TestRepo::new(&[("a", "fruit")]) else {
            return;
        };
        let b = t.repo.root.join("b");
        t.git(&["switch", "-qc", "feature"]);
        t.git(&["mv", "a", "b"]);
        t.git(&["commit", "-qm", "rename"]);
        let id = t.repo.head_id().unwrap();
        let edit = || t.repo.history_edit_path(&id, &b, &b);
        t.git(&["switch", "-q", "trunk"]);
        t.git(&["mv", "a", "b"]);
        assert_eq!(edit().unwrap(), b);
        t.git(&["rm", "-qf", "b"]);
        t.git(&["commit", "-qm", "remove"]);
        t.write("a", "fruit");
        t.git(&["add", "a"]);
        t.git(&["commit", "-qm", "reuse"]);
        t.git(&["mv", "a", "b"]);
        assert!(edit().is_err());
    }

    #[test]
    fn a_merge_can_take_a_rename_unchanged_from_its_second_parent() {
        let Some(t) = TestRepo::new(&[("a", "fruit"), ("info", "one")]) else {
            return;
        };
        t.git(&["switch", "-qc", "feature"]);
        t.git(&["mv", "a", "b"]);
        t.git(&["commit", "-qm", "rename"]);
        t.git(&["switch", "-q", "trunk"]);
        t.write("info", "two");
        t.git(&["commit", "-qam", "edit"]);
        t.git(&["merge", "-q", "--no-edit", "feature"]);
        let id = t.repo.head_id().unwrap();
        let b = t.repo.root.join("b");
        assert_eq!(
            t.repo.commit_diff(&id).unwrap().entries[0].status,
            Status::Renamed
        );
        assert_eq!(t.repo.history_edit_path(&id, &b, &b).unwrap(), b);
    }

    #[test]
    fn opening_a_rename_is_not_limited_to_the_first_page_of_history() {
        let Some(t) = TestRepo::new(&[("a", "fruit")]) else {
            return;
        };
        let b = t.repo.root.join("b");
        t.git(&["mv", "a", "b"]);
        t.git(&["commit", "-qm", "rename"]);
        let id = t.repo.head_id().unwrap();
        let mut batch = String::new();
        for n in 0..201 {
            batch.push_str("commit refs/heads/long\ncommitter WEEP <weep@example.com> 1700000000 +0000\ndata 4\nedit\n");
            if n == 0 {
                batch.push_str(&format!("from {id}\n"));
            }
            batch.push_str(&format!("M 100644 inline b\ndata 3\n{n:03}\n\n"));
        }
        crate::git_stdin(&t.repo.root, &["fast-import", "--quiet"], batch.as_bytes()).unwrap();
        t.git(&["switch", "-q", "long"]);
        assert_eq!(t.repo.history_edit_path(&id, &b, &b).unwrap(), b);
    }

    #[test]
    fn file_history_edits_a_staged_rename_but_not_a_copy_or_reused_name() {
        let Some(t) = TestRepo::new(&[("a", "fruit"), ("b", "old occupant")]) else {
            return;
        };
        let id = t.repo.head_id().unwrap();
        let a = t.repo.root.join("a");
        let b = t.repo.root.join("b");
        let edit = |then: &Path| t.repo.history_edit_path(&id, then, &b);
        t.git(&["rm", "-q", "b"]);
        t.git(&["commit", "-qm", "remove"]);
        t.git(&["mv", "a", "b"]);
        t.write("b", "edited on disk");
        assert_eq!(edit(&a).unwrap(), b);
        assert!(edit(&b).is_err());
        t.write("a", "fruit");
        t.git(&["add", "a"]);
        assert!(edit(&a).is_err());
        assert!(edit(&b).is_err());
    }

    #[test]
    fn a_pinned_file_history_never_opens_a_new_occupant_of_the_destination() {
        let Some(t) = TestRepo::new(&[("a", "original")]) else {
            return;
        };
        let original = t.git(&["rev-parse", "HEAD"]);
        t.git(&["mv", "a", "b"]);
        t.git(&["commit", "-qm", "move"]);
        t.git(&["rm", "-q", "b"]);
        t.git(&["commit", "-qm", "remove"]);
        t.write("b", "replacement");
        t.git(&["add", "b"]);
        t.git(&["commit", "-qm", "replace"]);
        let path = t.repo.root.join("b");
        let error = t
            .repo
            .history_edit_path(original.trim(), &t.repo.root.join("a"), &path)
            .unwrap_err();
        assert!(error.to_string().contains("reused"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_does_not_alias_distinct_git_paths() {
        let root = Path::new(r"C:\repo");
        for records in [
            "A\0file/part.txt\0A\0file\\part.txt\0",
            "R100\0file\\part.txt\0new.txt\0",
            "A\0C:part.txt\0",
        ] {
            assert!(
                revision_entries(records.as_bytes(), root).is_err(),
                "{records:?}"
            );
        }
        let entries = revision_entries("A\0путь/файл.txt\0".as_bytes(), root).unwrap();
        assert_eq!(entries[0].path, root.join("путь/файл.txt"));
    }

    fn file<'a>(t: &TestRepo, diff: &'a RevisionDiff, name: &str) -> &'a StatusEntry {
        let path = t.repo.root.join(name);
        diff.entries
            .iter()
            .find(|e| e.path == path)
            .unwrap_or_else(|| panic!("Missing {name}"))
    }

    fn assert_texts(
        t: &TestRepo,
        diff: &RevisionDiff,
        name: &str,
        old: Option<&str>,
        new: Option<&str>,
    ) {
        let (left, right) = t.repo.revision_texts(diff, file(t, diff, name)).unwrap();
        assert_eq!((left.as_deref(), right.as_deref()), (old, new), "{name}");
    }

    #[test]
    fn commits_pin_both_sides_including_renames_additions_and_deletions() {
        let Some(t) = TestRepo::new(&[("src/[x]", "rename me"), ("gone", "delete me")]) else {
            return;
        };
        let base = t.repo.head_id().unwrap();
        let root = t.repo.commit_diff(&base).unwrap();
        assert!(root.source_id.is_none());
        assert_eq!(root.target_id.as_ref(), Some(&base));
        assert_texts(&t, &root, "src/[x]", None, Some("rename me"));

        t.git(&["mv", "src/[x]", "src/new name"]);
        t.git(&["rm", "-q", "gone"]);
        t.write("-added", "new\n");
        t.git(&["add", "-A"]);
        t.git(&["commit", "-qm", "two", "-m", "details\n\nmore"]);
        let log = t.repo.history(None, 2).unwrap();
        assert_eq!(log[0].summary, "two");
        assert_eq!(log[0].body, "details\n\nmore");
        assert!(log[1].body.is_empty());
        let diff = t.repo.commit_diff(&log[0].short_id).unwrap();
        assert_eq!(diff.source_id, Some(base));
        assert_eq!(diff.target_id.as_ref(), Some(&log[0].id));
        assert_eq!(diff.entries.len(), 3);
        assert_eq!(file(&t, &diff, "src/new name").status, Status::Renamed);
        let old = t.repo.root.join("src/[x]");
        let old_log = t.repo.commit_log(None, Some(&old), 2).unwrap();
        let matched = &old_log.matched_paths[&log[0].id];
        assert_eq!(matched, &old);
        assert_eq!(
            diff.path_after_rename(matched),
            t.repo.root.join("src/new name")
        );
        let deleted = t.repo.root.join("gone");
        assert_eq!(diff.path_after_rename(&deleted), deleted);
        t.write("-added", "different");
        t.git(&["commit", "-qam", "three"]);
        assert_texts(
            &t,
            &diff,
            "src/new name",
            Some("rename me"),
            Some("rename me"),
        );
        assert_texts(&t, &diff, "gone", Some("delete me"), None);
        assert_texts(&t, &diff, "-added", None, Some("new\n"));
    }

    #[test]
    fn current_file_reads_one_literal_path_from_an_exact_commit() {
        let text = "café\r\nвторая строка\n";
        let Some(t) = TestRepo::new(&[("src/[x]", text), ("src/x", "other"), ("-empty", "")])
        else {
            return;
        };
        let id = t.repo.head_id().unwrap();
        let read = |r: &str, name: &str| t.repo.compare_file_text(r, &t.repo.root.join(name));
        t.write("src/[x]", "on disk");
        assert_eq!(read(&id, "src/[x]").unwrap(), (id.clone(), text.to_owned()));
        assert_eq!(read(&id, "-empty").unwrap().1, "");
        let error = read(&id, "missing").unwrap_err().to_string();
        assert!(error.contains("missing") && error.contains(&id), "{error}");
        assert!(read(&id, "src/../src/x").is_err());
        assert!(t.repo.compare_file_text(&id, Path::new("src/x")).is_err());

        let tree = t.git(&["rev-parse", "HEAD^{tree}"]);
        for bad in [
            "trunk",
            "HEAD",
            "--help",
            "refs/heads/trunk~0",
            "refs/heads/trunk:src/x",
            &id[..7],
            tree.trim(),
        ] {
            assert!(read(bad, "src/x").is_err(), "{bad}");
        }
    }

    #[test]
    fn comparisons_distinguish_branches_tags_head_and_the_work_tree() {
        let Some(t) = TestRepo::new(&[("a", "initial"), ("b", "initial")]) else {
            return;
        };
        let base = t.repo.head_id().unwrap();
        t.git(&["branch", "feature"]);
        t.git(&["update-ref", "refs/remotes/origin/feature", "HEAD"]);
        t.write("a", "committed");
        t.git(&["commit", "-qam", "second"]);
        t.git(&["tag", "feature"]);
        t.git(&["branch", "origin/feature"]);
        t.write("a", "staged");
        t.write("new", "staged only");
        t.git(&["add", "a", "new"]);
        t.write("a", "edited again");
        t.write("b", "unstaged only");
        t.write("ignore", "untracked");

        let read = |r: &str| t.repo.compare_file_text(r, &t.repo.root.join("a"));
        let initial = (base.clone(), "initial".to_owned());
        assert_eq!(read("refs/heads/feature").unwrap(), initial);
        assert_eq!(read("refs/remotes/origin/feature").unwrap(), initial);
        assert_eq!(
            read("refs/heads/origin/feature").unwrap(),
            (t.repo.head_id().unwrap(), "committed".to_owned())
        );
        assert!(read("refs/tags/feature").is_err());

        let saved = t.repo.compare_branch("feature", false).unwrap();
        assert_eq!(saved.source_id.as_ref(), Some(&base));
        assert_eq!(saved.target_id, t.repo.head_id());
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved, t.repo.compare_commit(&base, false).unwrap());
        assert_eq!(
            saved,
            t.repo
                .compare_branch("refs/remotes/origin/feature", false)
                .unwrap()
        );
        assert!(t
            .repo
            .compare_branch("origin/feature", false)
            .unwrap()
            .entries
            .is_empty());

        let live = t.repo.compare_commit(&base, true).unwrap();
        assert_eq!(
            live,
            t.repo.compare_branch("refs/heads/feature", true).unwrap()
        );
        assert!(live.target_id.is_none());
        assert_eq!(live.entries.len(), 3);
        t.git(&["branch", "-f", "feature", "HEAD"]);
        assert_texts(&t, &saved, "a", Some("initial"), Some("committed"));
        assert_texts(&t, &live, "a", Some("initial"), Some("edited again"));
        assert_texts(&t, &live, "b", Some("initial"), Some("unstaged only"));
        assert_texts(&t, &live, "new", None, Some("staged only"));
        assert_eq!(t.git(&["show", ":a"]), "staged");
        t.write("b", "initial");
        t.write("a", "after checkout");
        let refreshed = t
            .repo
            .compare_worktree(live.source_id.as_deref().unwrap())
            .unwrap();
        assert_eq!(refreshed.entries.len(), 2);
        assert_texts(&t, &refreshed, "a", Some("initial"), Some("after checkout"));
        assert_eq!(t.git(&["show", ":a"]), "staged");
        assert!(t.repo.compare_worktree("HEAD").is_err());
        for bad in ["--help", "feature~1", "HEAD:a", "trunk..feature", "@{-1}"] {
            assert!(t.repo.compare_branch(bad, true).is_err(), "{bad}");
            assert!(t.repo.compare_commit(bad, false).is_err(), "{bad}");
            assert!(t.repo.commit_diff(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn missing_and_unsupported_files_are_not_reported_as_deletions() {
        let Some(t) = TestRepo::new(&[("a", "initial")]) else {
            return;
        };
        let id = t.repo.head_id().unwrap();
        t.write("a", "changed");
        t.write("binary", "a\0b");
        std::fs::File::create(t.repo.root.join("large"))
            .unwrap()
            .set_len(MAX_REVISION_BYTES + 1)
            .unwrap();
        t.git(&["add", "-A"]);
        let live = t.repo.compare_commit(&id, true).unwrap();
        std::fs::rename(t.repo.root.join("a"), t.repo.root.join("other")).unwrap();
        assert!(t.repo.revision_texts(&live, file(&t, &live, "a")).is_err());
        let blob = t.git(&["rev-parse", "HEAD:a"]);
        t.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "120000",
            blob.trim(),
            "link",
        ]);
        t.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000",
            &id,
            "module",
        ]);
        t.git(&["commit", "-qm", "files"]);
        let saved = t.repo.commit_diff("HEAD").unwrap();
        let tip = saved.target_id.as_deref().unwrap();
        for name in ["binary", "large", "link", "module"] {
            assert!(t
                .repo
                .compare_file_text(tip, &t.repo.root.join(name))
                .is_err());
        }
        for diff in [&live, &saved] {
            for (name, reason) in [("binary", "binary"), ("large", "4 MiB")] {
                let err = t
                    .repo
                    .revision_texts(diff, file(&t, diff, name))
                    .unwrap_err();
                assert!(err.to_string().contains(reason), "{err}");
            }
        }
        for name in ["link", "module"] {
            assert!(t
                .repo
                .revision_texts(&saved, file(&t, &saved, name))
                .is_err());
        }
    }

    #[test]
    fn changed_files_reads_the_old_path_and_checks_head_even_for_a_deletion() {
        let Some(t) = TestRepo::new(&[("old", "original\n"), ("binary", "x\0y")]) else {
            return;
        };
        t.git(&["mv", "old", "new"]);
        t.write("new", "changed\n");
        t.git(&["rm", "-q", "binary"]);
        let entries = t.repo.status_entries().unwrap();
        let renamed = entries
            .iter()
            .find(|e| e.status == Status::Renamed)
            .unwrap();
        let deleted = entries
            .iter()
            .find(|e| e.status == Status::Deleted)
            .unwrap();
        assert_eq!(
            t.repo.changed_texts(renamed).unwrap(),
            (Some("original\n".into()), Some("changed\n".into()))
        );
        let err = t.repo.changed_texts(deleted).unwrap_err();
        assert!(err.to_string().contains("binary"), "{err}");
    }

    #[test]
    fn untracked_preview_and_edit_apply_the_same_text_limits() {
        let Some(t) = TestRepo::new(&[("a", "base")]) else {
            return;
        };
        t.write("new", "ok");
        let entry = t.repo.status_entries().unwrap().pop().unwrap();
        assert_eq!(entry.status, Status::Untracked);
        assert_eq!(
            t.repo.changed_texts(&entry).unwrap(),
            (None, Some("ok".into()))
        );
        let check = |reason: &str| {
            let preview = t.repo.changed_texts(&entry).unwrap_err();
            let edit = t.repo.revision_edit_path(&entry.path).unwrap_err();
            for error in [preview, edit] {
                assert!(error.to_string().contains(reason), "{error}");
            }
        };
        t.write("new", "ok\0bad");
        check("binary");
        std::fs::write(&entry.path, [0xff]).unwrap();
        check("UTF-8");
        std::fs::File::create(&entry.path)
            .unwrap()
            .set_len(MAX_REVISION_BYTES + 1)
            .unwrap();
        check("4 MiB");
    }

    #[test]
    fn replacing_an_untracked_file_with_a_link_cannot_stage_it_as_the_shown_text() {
        let Some(t) = TestRepo::new(&[("tracked", "same\n")]) else {
            return;
        };
        t.write("draft", "same\n");
        let entry = t.repo.status_entries().unwrap().pop().unwrap();
        let shown = t.repo.index_diff(&entry).unwrap();
        std::fs::rename(&entry.path, t.repo.root.join("saved")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("tracked", &entry.path).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_file("tracked", &entry.path) {
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        let change = crate::Change {
            old: 0..0,
            new: 0..1,
        };
        assert!(t.repo.changed_texts(&entry).is_err());
        assert!(t.repo.revision_edit_path(&entry.path).is_err());
        assert!(t
            .repo
            .toggle_hunk(&entry, &change, &shown, None, Some("same\n"))
            .is_err());
        assert_eq!(t.git(&["diff", "--cached", "--name-only"]), "");
    }

    #[test]
    fn a_shallow_boundary_is_not_an_initial_commit() {
        let Some(t) = TestRepo::new(&[("a", "initial"), ("b", "unchanged")]) else {
            return;
        };
        let base = t.repo.head_id().unwrap();
        t.write("a", "changed");
        t.git(&["commit", "-qam", "second"]);
        let tip = t.repo.head_id().unwrap();
        std::fs::write(t.repo.root.join(".git/shallow"), format!("{tip}\n")).unwrap();
        let diff = t.repo.commit_diff(&tip).unwrap();
        assert_eq!(diff.source_id, Some(base));
        assert_eq!(diff.entries.len(), 1);
        assert_texts(&t, &diff, "a", Some("initial"), Some("changed"));
    }

    #[test]
    fn working_files_must_stay_inside_the_repository() {
        let Some(t) = TestRepo::new(&[("src/a", "initial")]) else {
            return;
        };
        t.write("src/a", "changed");
        let diff = t.repo.compare_commit("HEAD", true).unwrap();
        let entry = file(&t, &diff, "src/a");
        assert_eq!(t.repo.revision_edit_path(&entry.path).unwrap(), entry.path);
        let mut other = entry.clone();
        other.path = t.repo.root.join("src/../src/a");
        assert!(t.repo.revision_edit_path(&other.path).is_err());
        assert!(t.repo.revision_texts(&diff, &other).is_err());
        let src = t.repo.root.join("src");
        let moved = t.repo.root.join("moved");
        std::fs::rename(&src, &moved).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&moved, &src).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_dir(&moved, &src) {
            // Windows without developer mode requires a privilege for links.
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        assert!(t.repo.revision_edit_path(&entry.path).is_err());
        assert!(t.repo.revision_texts(&diff, entry).is_err());
        assert!(t.repo.changed_texts(entry).is_err());
    }

    #[test]
    fn a_merge_shows_the_changes_since_its_first_parent() {
        let Some(t) = TestRepo::new(&[("a", "base")]) else {
            return;
        };
        t.git(&["checkout", "-qb", "feature"]);
        t.write("a", "changed");
        t.git(&["commit", "-qam", "edit"]);
        t.git(&["checkout", "-q", "trunk"]);
        t.git(&["merge", "-q", "--no-ff", "-m", "merge", "feature"]);
        let entries = t.repo.head_changes().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, t.repo.root.join("a"));
    }

    #[test]
    fn file_history_matches_a_literal_path() {
        let Some(t) = TestRepo::new(&[("a", "base"), ("[a]", "other")]) else {
            return;
        };
        t.write("a", "changed");
        t.git(&["commit", "-qam", "edit"]);
        let log = t.repo.history(Some(&t.repo.root.join("[a]")), 10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].summary, "one");
    }
}
