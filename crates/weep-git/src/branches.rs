//! What the branch tag's menu reads and does (M10, the branch-menu lane;
//! `docs/fleet-probe.md`, "M10 forms: branch-menu"): the local branches in
//! Fleet's order with their upstreams, the remote branches with
//! `origin/HEAD` kept, and a branch row's "⋮" submenu: a new branch from it,
//! Push, Fetch, Delete (and the toast's Restore).

use crate::{git, git_command, git_report, AheadBehind, Repo};
use anyhow::Result;

/// A local branch as the branch menu shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchRow {
    pub name: String,
    pub current: bool,
    /// The upstream's short name (`origin/main`), when it has one.
    pub upstream: Option<String>,
    /// The upstream's remote and its branch there (`origin`, `main`).
    pub remote: Option<(String, String)>,
    pub push_remote: Option<String>,
    /// Ahead of and behind the upstream; None without one.
    pub counts: Option<AheadBehind>,
    /// Upstream counts cannot tell whether a different push target is up to date.
    pub push_elsewhere: bool,
    /// The commit's committer time (unix seconds): the order of the
    /// branches never checked out.
    pub time: i64,
}

impl BranchRow {
    /// Fleet's "↑0 ↓0", shown for a branch without an upstream too.
    pub fn counts_text(&self) -> String {
        let c = self.counts.unwrap_or(AheadBehind {
            ahead: 0,
            behind: 0,
        });
        format!("↑{} ↓{}", c.ahead, c.behind)
    }

    /// Whether the row's Push does something: always without an upstream
    /// (Fleet then asks for the remote branch's name, more-05), else with
    /// commits to push (more-07: grey at ↑0).
    pub fn can_push(&self) -> bool {
        self.upstream.is_none() || self.push_elsewhere || self.counts.is_some_and(|c| c.ahead > 0)
    }

    /// Whether the row's Fetch does something: only with an upstream
    /// (more-03 grey, more-07 live).
    pub fn can_fetch(&self) -> bool {
        self.remote.is_some()
    }
}

/// The branches checked out most recently first, from `git reflog` lines
/// of HEAD (`... checkout: moving from main to feature`): each branch once,
/// at its latest arrival or departure.
pub fn checkout_order(reflog: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for line in reflog.lines() {
        let Some((_, moved)) = line.split_once("checkout: moving from ") else {
            continue;
        };
        let Some((from, to)) = moved.trim().split_once(" to ") else {
            continue;
        };
        for name in [to.trim(), from.trim()] {
            if !name.is_empty() && !seen.iter().any(|s| s == name) {
                seen.push(name.to_string());
            }
        }
    }
    seen
}

/// Fleet's order of the menu's branches (M10 branch-menu lane, more-09 and
/// remote-01): the current branch, then the ones checked out most recently,
/// then the rest by their commit's time, newest first, then by name.
pub fn order_branches(rows: &mut [BranchRow], recent: &[String]) {
    let rank = |r: &BranchRow| recent.iter().position(|n| *n == r.name);
    rows.sort_by(|a, b| {
        b.current
            .cmp(&a.current)
            .then_with(|| match (rank(a), rank(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => b.time.cmp(&a.time),
            })
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Git prints an empty track for an up-to-date branch and "gone" for a
/// missing upstream. The query pins the messages to the C locale.
fn tracking_counts(track: &str) -> Option<AheadBehind> {
    let mut counts = AheadBehind::default();
    for part in track.split(", ").filter(|s| !s.is_empty()) {
        let (kind, n) = part.split_once(' ')?;
        match kind {
            "ahead" => counts.ahead = n.parse().ok()?,
            "behind" => counts.behind = n.parse().ok()?,
            _ => return None,
        }
    }
    Some(counts)
}

/// Parses `git for-each-ref refs/heads` printed with [`BRANCH_FORMAT`].
pub fn parse_branch_rows(out: &str) -> Vec<BranchRow> {
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\0').collect();
            let [name, head, upstream, remote, merge, time, track @ ..] = f.as_slice() else {
                return None;
            };
            if name.is_empty() {
                return None;
            }
            let branch = merge.strip_prefix("refs/heads/").unwrap_or(merge);
            let push_elsewhere = match track {
                [_, push_remote, push_ref, ..] if !upstream.is_empty() => {
                    (!push_remote.is_empty() && push_remote != remote)
                        || (!push_ref.is_empty() && push_ref != merge)
                }
                _ => false,
            };
            Some(BranchRow {
                name: name.to_string(),
                current: *head == "*",
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
                remote: (!remote.is_empty() && !branch.is_empty())
                    .then(|| (remote.to_string(), branch.to_string())),
                push_remote: track
                    .get(1)
                    .filter(|r| !r.is_empty())
                    .map(|r| r.to_string()),
                counts: track
                    .first()
                    .filter(|_| !upstream.is_empty())
                    .and_then(|s| tracking_counts(s)),
                push_elsewhere,
                time: time.trim().parse().unwrap_or(0),
            })
        })
        .collect()
}

const BRANCH_FORMAT: &str = concat!(
    "--format=%(refname:lstrip=2)%00%(HEAD)%00%(upstream:lstrip=2)%00",
    "%(upstream:remotename)%00%(upstream:remoteref)%00%(committerdate:unix)%00",
    "%(upstream:track,nobracket)%00%(push:remotename)%00%(push:remoteref)"
);

/// A remote branch row: `origin/main`, or `origin/HEAD` with the branch it
/// points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteBranch {
    /// `origin/feature`, `origin/HEAD`.
    pub name: String,
    /// For `origin/HEAD`: `origin/main`.
    pub target: Option<String>,
    /// The commit's committer time (unix seconds).
    pub time: i64,
}

impl RemoteBranch {
    pub fn resolved_name(&self) -> &str {
        self.target.as_deref().unwrap_or(&self.name)
    }

    /// The local branch a click checks out: `feature` for `origin/feature`,
    /// the target's for `origin/HEAD` (estimate: Fleet's click on it was
    /// not tried).
    pub fn local_name(&self) -> &str {
        let name = self.resolved_name();
        name.split_once('/').map_or(name, |(_, b)| b)
    }
}

/// Parses `git for-each-ref refs/remotes` printed with
/// [`REMOTE_FORMAT`] and orders the rows as Fleet's "Remote Branches ›"
/// did: each remote's `HEAD` first, then the newest commit first, then by
/// name (remote-01: `origin/HEAD`, `origin/main`, `origin/feature` with
/// main's commit the newer; the git probe's branch-03 had feature's).
/// `refname:short` writes `origin/HEAD` as `origin`, which the menu showed
/// as a branch of that name.
pub fn parse_remote_branches(out: &str) -> Vec<RemoteBranch> {
    let mut rows: Vec<RemoteBranch> = out
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\0');
            let name = f.next()?.trim();
            let target = f.next().unwrap_or("").trim();
            let time = f.next().unwrap_or("").trim().parse().unwrap_or(0);
            (!name.is_empty()).then(|| RemoteBranch {
                name: name.to_string(),
                target: (!target.is_empty()).then(|| target.to_string()),
                time,
            })
        })
        .collect();
    let is_head = |r: &RemoteBranch| r.name.ends_with("/HEAD");
    rows.sort_by(|a, b| {
        is_head(b)
            .cmp(&is_head(a))
            .then(b.time.cmp(&a.time))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

const REMOTE_FORMAT: &str =
    "--format=%(refname:lstrip=2)%00%(symref:lstrip=2)%00%(committerdate:unix)";

/// What Restore needs after `git branch -D` removes the branch's configuration.
#[derive(Clone, Debug)]
pub struct DeletedBranch {
    pub name: String,
    commit: String,
    upstream: Option<String>,
}

impl Repo {
    pub(crate) fn local_branch_rows(&self) -> Result<Vec<BranchRow>> {
        self.branch_rows_for("refs/heads")
    }

    pub fn current_branch_row(&self, name: &str) -> Option<BranchRow> {
        self.branch_rows_for(&format!("refs/heads/{name}"))
            .ok()?
            .into_iter()
            .find(|row| row.current && row.name == name)
    }

    fn branch_rows_for(&self, pattern: &str) -> Result<Vec<BranchRow>> {
        let out = git_command(&self.root, &["for-each-ref", BRANCH_FORMAT, pattern])
            .env("LC_ALL", "C")
            .output()?;
        if !out.status.success() {
            anyhow::bail!(
                "git for-each-ref: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(parse_branch_rows(&String::from_utf8_lossy(&out.stdout)))
    }

    /// The local branches in Fleet's order, each with its upstream counts.
    pub fn branch_rows(&self) -> Result<Vec<BranchRow>> {
        let mut rows = self.local_branch_rows()?;
        let reflog = git(
            &self.root,
            &["reflog", "show", "--format=%gs", "-n", "1000", "HEAD"],
        )
        .map(|o| String::from_utf8_lossy(&o).into_owned())
        .unwrap_or_default();
        order_branches(&mut rows, &checkout_order(&reflog));
        Ok(rows)
    }

    /// The remote branches, `origin/HEAD` with its target, by name.
    pub fn remote_branch_rows(&self) -> Vec<RemoteBranch> {
        git(&self.root, &["for-each-ref", REMOTE_FORMAT, "refs/remotes"])
            .map(|o| parse_remote_branches(&String::from_utf8_lossy(&o)))
            .unwrap_or_default()
    }

    /// Change tracking only. Choosing origin/HEAD follows its displayed target.
    pub fn track_remote_branch(&self, local: &str, choice: &RemoteBranch) -> Result<String> {
        let rows = self.remote_branch_rows();
        let target = choice.resolved_name();
        anyhow::ensure!(
            rows.iter()
                .any(|r| r.name == choice.name && r.target == choice.target)
                && rows.iter().any(|r| r.name == target && r.target.is_none()),
            "Remote branch changed. Choose it again."
        );
        // for-each-ref omits an upstream if its remote is no longer configured.
        let merge = format!("branch.{local}.merge");
        let configured = git_command(&self.root, &["config", "--get-all", &merge]).output()?;
        anyhow::ensure!(
            configured.status.code() == Some(1)
                && self
                    .current_branch_row(local)
                    .is_some_and(|r| r.upstream.is_none() && r.remote.is_none()),
            "Current branch or upstream changed. Choose the remote branch again."
        );
        let set = format!("--set-upstream-to=refs/remotes/{target}");
        git_report(&self.root, &["branch", &set, "--", local])
    }

    /// "New Branch from 'feature'": a branch at `start`, checked out, with
    /// git's report.
    pub fn create_branch_from(&self, name: &str, start: &str) -> Result<String> {
        self.check_branch_name(name)?;
        anyhow::ensure!(self.branch_exists(start), "No local branch '{start}'");
        let start = format!("refs/heads/{start}");
        self.switch_branch(&["-c", name, "--no-guess", "--", &start])
    }

    /// The commit a local branch points at.
    pub fn branch_commit(&self, name: &str) -> Result<String> {
        Ok(self.branch_snapshot(name)?.commit)
    }

    fn branch_snapshot(&self, name: &str) -> Result<DeletedBranch> {
        let full = format!("refs/heads/{name}");
        let format = "--format=%(refname)%00%(objectname)%00%(upstream)%00%(symref)";
        let out = git(&self.root, &["for-each-ref", format, &full])?;
        let fields: Vec<_> = std::str::from_utf8(&out)?.trim_end().split('\0').collect();
        let [reference, commit, upstream, ""] = fields.as_slice() else {
            anyhow::bail!("Missing or symbolic local branch '{name}'");
        };
        // A for-each-ref pattern can also match children of a missing branch.
        anyhow::ensure!(*reference == full, "No local branch '{name}'");
        Ok(DeletedBranch {
            name: name.into(),
            commit: commit.to_string(),
            upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
        })
    }

    /// The row's Delete: `git branch -D`, merged or not, as Fleet's did
    /// (more-04: no question, the toast offers Restore).
    pub fn delete_branch(&self, name: &str) -> Result<DeletedBranch> {
        self.check_branch_name(name)?;
        let deleted = self.branch_snapshot(name)?;
        git_report(&self.root, &["branch", "-D", "--", name]).map_err(crate::conflict::sentence)?;
        Ok(deleted)
    }

    /// A vanished upstream must not prevent recovery of the local commits.
    /// Returns a warning if tracking could not be restored.
    pub fn restore_branch(&self, deleted: &DeletedBranch) -> Result<Option<String>> {
        let name = &deleted.name;
        self.check_branch_name(name)?;
        git_report(
            &self.root,
            &["branch", "--no-track", "--", name, &deleted.commit],
        )
        .map_err(crate::conflict::sentence)?;
        let Some(upstream) = &deleted.upstream else {
            return Ok(None);
        };
        let set = format!("--set-upstream-to={upstream}");
        // Without an exact match, Git could accept a local branch named
        // "refs/remotes/..." in place of a vanished remote-tracking ref.
        Ok(git(&self.root, &["show-ref", "--verify", upstream])
            .and_then(|_| git_report(&self.root, &["branch", &set, "--", name]))
            .err()
            .map(|e| format!("Could not restore upstream '{upstream}'. {e}")))
    }

    /// A row's Fetch: its upstream's branch from its remote (the
    /// remote-tracking branch follows).
    pub fn fetch_branch(&self, row: &BranchRow) -> Result<String> {
        let Some((remote, branch)) = &row.remote else {
            anyhow::bail!("'{}' has no upstream", row.name);
        };
        let source = format!("refs/heads/{branch}");
        git_report(&self.root, &["fetch", "--", remote, &source]).map_err(crate::conflict::sentence)
    }
}

/// A branch as Goto lists it (M12): local and remote in one listing, read
/// with one `git for-each-ref` (no counts, no reflog), so Goto can read it
/// when a query is typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefRow {
    /// `main`, `origin/feature`.
    pub name: String,
    /// The local branch a checkout names: `feature` for `origin/feature`,
    /// as the branch menu's "Remote Branches" rows check out.
    pub checkout: String,
    pub remote: bool,
    pub current: bool,
}

const REF_FORMAT: &str = "--format=%(refname)%00%(HEAD)%00%(symref)";

/// Parses [`REF_FORMAT`] over `refs/heads` and `refs/remotes`: the local
/// branches first (the current one first among them), then the remote ones,
/// each part by name as git sorts it; a remote's `HEAD` (a symbolic ref)
/// is left out, its target being listed already.
pub fn parse_ref_rows(out: &str) -> Vec<RefRow> {
    let mut rows: Vec<RefRow> = out
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\0');
            let full = f.next()?.trim();
            let head = f.next().unwrap_or("").trim();
            let symref = f.next().unwrap_or("").trim();
            if !symref.is_empty() {
                return None;
            }
            if let Some(name) = full.strip_prefix("refs/heads/") {
                return Some(RefRow {
                    name: name.to_string(),
                    checkout: name.to_string(),
                    remote: false,
                    current: head == "*",
                });
            }
            let name = full.strip_prefix("refs/remotes/")?;
            let checkout = name.split_once('/').map_or(name, |(_, b)| b);
            Some(RefRow {
                name: name.to_string(),
                checkout: checkout.to_string(),
                remote: true,
                current: false,
            })
        })
        .filter(|r| !r.name.is_empty())
        .collect();
    rows.sort_by(|a, b| {
        a.remote
            .cmp(&b.remote)
            .then(b.current.cmp(&a.current))
            .then_with(|| a.name.cmp(&b.name))
    });
    rows
}

impl Repo {
    /// Every local and remote branch for Goto ([`parse_ref_rows`]).
    pub fn ref_rows(&self) -> Result<Vec<RefRow>> {
        let out = git(
            &self.root,
            &["for-each-ref", REF_FORMAT, "refs/heads", "refs/remotes"],
        )?;
        Ok(parse_ref_rows(&String::from_utf8_lossy(&out)))
    }
}

#[cfg(test)]
pub(super) fn with_branches(test: impl FnOnce(&Repo)) {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let repo = Repo::init(root).unwrap();
    git(root, &["config", "user.email", "weep@example.com"]).unwrap();
    git(root, &["config", "user.name", "WEEP Test"]).unwrap();
    git(root, &["config", "commit.gpgsign", "false"]).unwrap();
    git(root, &["checkout", "-b", "trunk"]).unwrap();
    std::fs::write(root.join("note"), "original").unwrap();
    git(root, &["add", "note"]).unwrap();
    git(root, &["commit", "-m", "base"]).unwrap();
    git(root, &["init", "-q", "--bare", "origin.git"]).unwrap();
    git(root, &["remote", "add", "origin", "./origin.git"]).unwrap();
    test(&repo);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpublished_commits_exclude_every_remote_but_keep_the_total_beyond_the_page() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            let (total, local) = repo.unpublished_commits(1).unwrap();
            assert_eq!(total, 1);
            assert_eq!(local[0].summary, "base");
            run(&["push", "origin", "trunk"]);
            run(&["checkout", "-b", "review"]);
            for name in ["one", "two"] {
                run(&["commit", "--allow-empty", "-m", name]);
            }
            let (total, local) = repo.unpublished_commits(1).unwrap();
            assert_eq!(total, 2);
            assert_eq!(local.len(), 1);
            assert_eq!(local[0].summary, "two");
            run(&["remote", "add", "second", "."]);
            run(&[
                "fetch",
                "second",
                "refs/heads/review:refs/remotes/second/seen",
            ]);
            let (total, local) = repo.unpublished_commits(20).unwrap();
            assert_eq!(total, 0);
            assert!(local.is_empty());
            assert_eq!(repo.history(None, 1).unwrap()[0].summary, "two");
            assert!(repo.upstream().is_none());
        });
    }

    #[test]
    fn tracking_a_remote_head_changes_only_the_local_upstream() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["push", "origin", "trunk:team/shared"]);
            run(&["remote", "set-head", "origin", "team/shared"]);
            run(&["commit", "--allow-empty", "-m", "local"]);
            std::fs::write(repo.root.join("note"), "staged").unwrap();
            run(&["add", "note"]);
            std::fs::write(repo.root.join("note"), "working").unwrap();
            let before = || {
                (
                    run(&["show-ref"]),
                    run(&["write-tree"]),
                    run(&["ls-remote", "origin"]),
                )
            };
            let snapshot = before();
            let alias = repo
                .remote_branch_rows()
                .into_iter()
                .find(|r| r.name == "origin/HEAD")
                .unwrap();
            repo.track_remote_branch("trunk", &alias).unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("origin/team/shared"));
            assert_eq!(before(), snapshot);
            assert_eq!(
                std::fs::read_to_string(repo.root.join("note")).unwrap(),
                "working"
            );
            assert_eq!(repo.ahead_behind().unwrap().ahead, 1);
        });
    }

    #[test]
    fn a_stale_remote_picker_cannot_retarget_a_branch() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["push", "origin", "trunk:one", "trunk:two"]);
            run(&["remote", "set-head", "origin", "one"]);
            let rows = repo.remote_branch_rows();
            let alias = rows.iter().find(|r| r.name == "origin/HEAD").unwrap();
            let one = rows.iter().find(|r| r.name == "origin/one").unwrap();
            run(&["remote", "set-head", "origin", "two"]);
            assert!(repo.track_remote_branch("trunk", alias).is_err());
            run(&["checkout", "-b", "other"]);
            assert!(repo.track_remote_branch("trunk", one).is_err());
            assert!(repo.upstream().is_none());
            run(&["checkout", "trunk"]);
            assert!(repo.upstream().is_none());
            run(&["config", "branch.trunk.remote", "vanished"]);
            run(&["config", "branch.trunk.merge", "refs/heads/old"]);
            assert!(repo.track_remote_branch("trunk", one).is_err());
            assert_eq!(run(&["config", "branch.trunk.remote"]), b"vanished\n");
            run(&["branch", "--set-upstream-to=origin/two", "trunk"]);
            assert!(repo.track_remote_branch("trunk", one).is_err());
            assert_eq!(repo.upstream().as_deref(), Some("origin/two"));
        });
    }

    #[test]
    fn goto_lists_local_branches_then_remote_ones_without_a_remote_head() {
        let out = "refs/heads/main\0 \0\n\
                   refs/heads/feature\0*\0\n\
                   refs/remotes/origin/HEAD\0 \0refs/remotes/origin/main\n\
                   refs/remotes/origin/main\0 \0\n\
                   refs/remotes/origin/team/x\0 \0\n";
        let rows = parse_ref_rows(out);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["feature", "main", "origin/main", "origin/team/x"]);
        assert!(rows[0].current && !rows[1].current);
        assert!(rows[2].remote);
        assert_eq!(rows[2].checkout, "main");
        assert_eq!(rows[3].checkout, "team/x");
    }

    fn row(name: &str, current: bool, time: i64) -> BranchRow {
        BranchRow {
            name: name.into(),
            current,
            upstream: None,
            remote: None,
            push_remote: None,
            counts: None,
            push_elsewhere: false,
            time,
        }
    }

    #[test]
    fn branches_come_in_fleets_order() {
        // more-09: scratch (current), fromscratch, main (checked out
        // before), feature (never, older commit).
        let reflog = "checkout: moving from main to scratch\n\
                      checkout: moving from fromscratch to main\n\
                      checkout: moving from scratch to fromscratch\n\
                      commit: Local work\n\
                      checkout: moving from main to unmerged\n";
        assert_eq!(
            checkout_order(reflog),
            ["scratch", "main", "fromscratch", "unmerged"]
        );
        let mut rows = vec![
            row("feature", false, 10),
            row("fromscratch", false, 20),
            row("main", false, 20),
            row("scratch", true, 20),
            row("zzz", false, 30),
        ];
        order_branches(&mut rows, &checkout_order(reflog));
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["scratch", "main", "fromscratch", "zzz", "feature"]);
    }

    #[test]
    fn rows_and_remotes_parse() {
        let out =
            "feature\x00 \x00origin/feature\x00origin\x00refs/heads/feature\x00100\x00behind 2\n\
                   main\x00*\x00origin/main\x00origin\x00refs/heads/main\x00200\x00gone\n\
                   local\x00 \x00\x00\x00\x00300\x00\n";
        let rows = parse_branch_rows(out);
        assert_eq!(rows.len(), 3);
        assert!(rows[1].current);
        assert_eq!(
            rows[0].remote,
            Some(("origin".to_string(), "feature".to_string()))
        );
        assert!(rows[2].upstream.is_none() && rows[2].can_push() && !rows[2].can_fetch());
        assert!(!rows[0].can_push() && rows[0].can_fetch());
        assert_eq!(rows[0].counts_text(), "↑0 ↓2");
        assert_eq!(rows[1].counts, None);
        assert_eq!(rows[2].counts_text(), "↑0 ↓0");

        let remotes = parse_remote_branches(
            "origin/feature\x00\x00100\norigin/HEAD\x00origin/main\x00200\norigin/main\x00\x00200\n",
        );
        let names: Vec<&str> = remotes.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["origin/HEAD", "origin/main", "origin/feature"]);
        assert_eq!(remotes[0].local_name(), "main");
        assert_eq!(remotes[2].local_name(), "feature");
    }

    #[test]
    fn stale_menu_cannot_sync_the_new_current_branch_even_on_the_same_commit() {
        with_branches(|repo| {
            git(&repo.root, &["config", "push.default", "simple"]).unwrap();
            git(&repo.root, &["switch", "-c", "other"]).unwrap();
            for err in [
                repo.prepare_push_on("trunk").unwrap_err(),
                repo.pull_on("trunk").unwrap_err(),
                repo.pull_for_push_on("trunk").unwrap_err(),
            ] {
                assert!(err.to_string().contains("current branch changed"), "{err}");
            }
            assert_eq!(repo.prepare_push_on("other").unwrap().branch, "other");
        });
    }

    #[test]
    fn an_up_to_date_upstream_does_not_disable_publishing_to_a_fork() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["config", "push.default", "simple"]);
            run(&["update-ref", "refs/remotes/origin/trunk", "HEAD"]);
            run(&["branch", "--set-upstream-to=origin/trunk", "trunk"]);
            let current = || repo.current_branch_row("trunk").unwrap();
            assert!(!current().can_push());
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            run(&["config", "remote.pushDefault", "fork"]);
            let row = current();
            assert_eq!(row.counts.unwrap().ahead, 0);
            assert!(row.can_push());
            assert_eq!(repo.prepare_push_on("trunk").unwrap().remote, "fork");
            run(&["config", "branch.trunk.pushRemote", "origin"]);
            assert!(!current().can_push());
            run(&[
                "config",
                "remote.origin.push",
                "refs/heads/trunk:refs/heads/publish",
            ]);
            assert!(current().can_push());
        });
    }

    #[test]
    fn branch_rows_count_both_sides_of_each_upstream() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["update-ref", "refs/remotes/origin/topic", "HEAD"]);
            run(&["branch", "--set-upstream-to=origin/topic", "trunk"]);
            run(&["branch", "--track", "behind", "origin/topic"]);
            let current = || repo.branch_rows().unwrap().remove(0);
            assert_eq!(current().counts, Some(AheadBehind::default()));
            run(&["commit", "--allow-empty", "-m", "local"]);
            assert_eq!(current().counts_text(), "↑1 ↓0");
            assert!(current().can_push());
            run(&["checkout", "-b", "other", "behind"]);
            run(&["commit", "--allow-empty", "-m", "remote"]);
            run(&["update-ref", "refs/remotes/origin/topic", "HEAD"]);
            run(&["tag", "trunk"]);
            let rows = repo.branch_rows().unwrap();
            let row = |name| rows.iter().find(|r| r.name == name).unwrap();
            assert_eq!(row("trunk").counts_text(), "↑1 ↓1");
            assert!(row("trunk").can_push());
            assert_eq!(row("behind").counts_text(), "↑0 ↓1");
            assert!(!row("behind").can_push());
            assert_eq!(row("other").counts, None);
        });
    }

    #[test]
    fn a_missing_branch_never_restores_a_file_or_detaches_at_a_tag() {
        with_branches(|repo| {
            let note = repo.root.join("note");
            std::fs::write(&note, "unsaved").unwrap();
            assert!(repo.checkout_report("note").is_err());
            assert!(repo.checkout_local("note").is_err());
            assert_eq!(std::fs::read_to_string(note).unwrap(), "unsaved");
            git(&repo.root, &["tag", "missing"]).unwrap();
            git(&repo.root, &["tag", "refs/heads/missing"]).unwrap();
            assert!(repo.checkout_report("missing").is_err());
            assert!(repo.checkout_local("missing").is_err());
            assert!(repo.create_branch_from("copy", "missing").is_err());
            assert!(repo.branch_commit("missing").is_err());
            assert!(repo.push_branch(&row("missing", false, 0), "copy").is_err());
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
        });
    }

    #[test]
    fn creating_a_branch_preserves_an_unfinished_merge() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["checkout", "-b", "topic"]);
            std::fs::write(repo.root.join("note"), "merged").unwrap();
            run(&["commit", "-am", "topic"]);
            run(&["checkout", "trunk"]);
            run(&["merge", "--no-ff", "--no-commit", "topic"]);
            let pending = run(&["rev-parse", "--verify", "MERGE_HEAD"]);
            assert!(repo.create_branch("new").is_err());
            assert!(repo.create_branch_from("copy", "topic").is_err());
            assert_eq!(run(&["rev-parse", "--verify", "MERGE_HEAD"]), pending);
            assert_eq!(run(&["show", ":note"]), b"merged");
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
        });
    }

    #[cfg(windows)]
    #[test]
    fn a_packed_branch_cannot_be_shadowed_by_a_different_case() {
        with_branches(|repo| {
            git(&repo.root, &["branch", "Topic"]).unwrap();
            git(&repo.root, &["branch", "Тема"]).unwrap();
            assert!(repo.checkout_local("topic").is_err());
            git(&repo.root, &["pack-refs", "--all"]).unwrap();
            assert!(repo.create_branch("topic").is_err());
            assert!(repo.create_branch("тема").is_err());
            assert!(repo.create_branch_from("topic", "trunk").is_err());
            assert!(!repo.branch_exists("topic"));
            repo.checkout_local("Topic").unwrap();
            assert_eq!(repo.branch().as_deref(), Some("Topic"));
        });
    }

    #[test]
    fn current_push_is_limited_to_the_configured_branch_even_after_pruning() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            run(&["branch", "other"]);
            run(&["push", "-u", "fork", "trunk:review", "other"]);
            let old = run(&["rev-parse", "HEAD"]);
            run(&["config", "push.default", "upstream"]);
            run(&["commit", "--allow-empty", "-m", "next"]);
            run(&["branch", "-f", "other", "HEAD"]);
            run(&["update-ref", "-d", "refs/remotes/fork/review"]);
            repo.push().unwrap();
            let remote = |name| run(&["--git-dir=fork.git", "rev-parse", name]);
            assert_eq!(remote("refs/heads/review"), run(&["rev-parse", "HEAD"]));
            run(&["commit", "--allow-empty", "-m", "again"]);
            run(&["config", "push.default", "matching"]);
            assert!(repo.push().is_err());
            assert_eq!(remote("refs/heads/review"), run(&["rev-parse", "HEAD~"]));
            assert_eq!(remote("refs/heads/other"), old);
            assert_eq!(repo.upstream().as_deref(), Some("fork/review"));
            assert!(run(&["--git-dir=origin.git", "for-each-ref"]).is_empty());
        });
    }

    #[test]
    fn push_confirmation_is_for_one_branch_tip_and_destination() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["init", "-q", "--bare", "fork.git"]);
            let plan = repo.prepare_push().unwrap();
            assert_eq!(plan.branch, "trunk");
            assert_eq!(plan.id, repo.head_id().unwrap());
            assert_eq!(plan.remote, "origin");
            assert_eq!(plan.destination, "trunk");
            assert_eq!(plan.commits, None);
            run(&["switch", "-c", "other"]);
            assert!(repo.push_prepared(&plan).is_err());
            run(&["switch", "trunk"]);
            run(&["config", "remote.origin.pushurl", "./fork.git"]);
            assert!(repo.push_prepared(&plan).is_err());
            run(&["config", "--unset", "remote.origin.pushurl"]);
            run(&[
                "config",
                "remote.origin.push",
                "refs/heads/trunk:refs/heads/review",
            ]);
            assert!(repo.push_prepared(&plan).is_err());
            run(&["config", "--unset", "remote.origin.push"]);
            run(&["commit", "--allow-empty", "-m", "new"]);
            assert!(repo.push_prepared(&plan).is_err());
            assert!(run(&["--git-dir=origin.git", "for-each-ref"]).is_empty());
            assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
        });
    }

    #[test]
    fn named_push_pins_the_commit_even_when_a_branch_and_tag_have_its_id() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            let topic = repo.head_id().unwrap();
            run(&["branch", "topic"]);
            run(&["tag", "-a", "-m", "extra", "extra"]);
            run(&["config", "push.followTags", "true"]);
            run(&[
                "config",
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/vendor/*",
            ]);
            run(&["commit", "--allow-empty", "-m", "other"]);
            run(&["branch", &topic]);
            run(&["tag", &topic]);
            let row = || {
                repo.branch_rows()
                    .unwrap()
                    .into_iter()
                    .find(|row| row.name == "topic")
                    .unwrap()
            };
            let plan = repo.prepare_push_branch(&row(), "incoming").unwrap();
            assert_eq!(plan.id, topic);
            assert_eq!(plan.destination, "incoming");
            repo.push_prepared(&plan).unwrap();
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
            assert_eq!(row().upstream.as_deref(), Some("vendor/incoming"));
            let remote = || {
                run(&[
                    "--git-dir=origin.git",
                    "for-each-ref",
                    "--format=%(refname) %(objectname)",
                ])
            };
            assert_eq!(
                String::from_utf8(remote()).unwrap().trim(),
                format!("refs/heads/incoming {topic}")
            );
            run(&["config", "push.default", "upstream"]);
            let plan = repo.prepare_push_branch(&row(), "topic").unwrap();
            assert_eq!(plan.commits, Some(0));
            run(&["branch", "-f", "topic", "HEAD"]);
            assert!(repo.push_prepared(&plan).is_err());
            assert_eq!(
                String::from_utf8(remote()).unwrap().trim(),
                format!("refs/heads/incoming {topic}")
            );
        });
    }

    #[test]
    fn creating_a_remote_branch_must_not_advance_an_existing_one() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["push", "-u", "origin", "trunk"]);
            let old = run(&["rev-parse", "trunk"]);
            run(&["switch", "-c", "topic"]);
            run(&["commit", "--allow-empty", "-m", "topic"]);
            run(&["switch", "trunk"]);
            let row = repo.branch_rows().unwrap().remove(1);
            assert_eq!(row.name, "topic");
            assert!(row.remote.is_none());
            let plan = repo.prepare_push_branch(&row, "fresh").unwrap();
            run(&[
                "--git-dir=origin.git",
                "update-ref",
                "refs/heads/fresh",
                "refs/heads/trunk",
            ]);
            // Git reports success for an existing branch at the same tip.
            run(&["push", "origin", "topic:already-there"]);
            for (name, result) in [
                ("fresh", repo.push_prepared(&plan)),
                ("trunk", repo.push_branch(&row, "trunk")),
                ("already-there", repo.push_branch(&row, "already-there")),
            ] {
                let error = result.unwrap_err().to_string();
                let reason = format!("'origin/{name}' already exists");
                assert!(error.contains(&reason), "{error}");
            }
            for name in ["refs/heads/fresh", "refs/heads/trunk"] {
                assert_eq!(run(&["--git-dir=origin.git", "rev-parse", name]), old);
            }
            assert!(repo.branch_rows().unwrap()[1].remote.is_none());
        });
    }

    #[test]
    fn push_reports_the_branch_and_tip_without_the_url_or_refspec() {
        with_branches(|repo| {
            let created = repo.push().unwrap();
            assert_eq!(created, "Created 'origin/trunk'.");
            let same = repo.push().unwrap();
            assert_eq!(same, "'origin/trunk' is up to date.");
            git(&repo.root, &["commit", "--allow-empty", "-m", "change"]).unwrap();
            let id = repo.head_id().unwrap();
            let advanced = repo.push().unwrap();
            assert_eq!(advanced, format!("Pushed {} to 'origin/trunk'.", &id[..7]));
            git(&repo.root, &["switch", "-c", "fruit/груши"]).unwrap();
            assert_eq!(repo.push().unwrap(), "Created 'origin/fruit/груши'.");
            git(&repo.root, &["branch", "-f", "trunk", "HEAD^"]).unwrap();
            git(&repo.root, &["switch", "trunk"]).unwrap();
            let refused = repo.push().unwrap_err().to_string();
            assert!(refused.contains("origin/trunk"), "{refused}");
            assert!(!refused.contains("origin.git"), "{refused}");
        });
    }

    #[test]
    fn publication_uses_the_shown_remote_and_rechecks_its_url() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            run(&["config", "remote.pushDefault", "origin"]);
            let row = repo.current_branch_row("trunk").unwrap();
            assert_eq!(row.push_remote.as_deref(), Some("origin"));
            assert_eq!(repo.remote_names().unwrap(), ["fork", "origin"]);
            let plan = repo.prepare_publish(&row, "fork", "review/fruit").unwrap();
            assert_eq!(plan.remote, "fork");
            run(&["remote", "set-url", "--push", "fork", "./origin.git"]);
            assert!(repo.push_prepared(&plan).is_err());
            assert!(repo.upstream().is_none());
            assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
            run(&["remote", "set-url", "--push", "fork", "./fork.git"]);
            repo.push_prepared(&plan).unwrap();
            assert!(run(&["--git-dir=origin.git", "for-each-ref"]).is_empty());
            assert_eq!(
                run(&["--git-dir=fork.git", "rev-parse", "refs/heads/review/fruit"]),
                run(&["rev-parse", "HEAD"])
            );
            assert_eq!(repo.upstream().as_deref(), Some("fork/review/fruit"));
            let tracked = repo.current_branch_row("trunk").unwrap();
            assert!(repo.prepare_publish(&tracked, "origin", "other").is_err());
        });
    }

    #[test]
    fn publication_never_substitutes_another_remote_or_overrides_its_push_rule() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            run(&[
                "config",
                "remote.fork.push",
                "refs/heads/trunk:refs/heads/restricted",
            ]);
            let row = repo.current_branch_row("trunk").unwrap();
            assert!(repo.prepare_publish(&row, "fork", "other").is_err());
            assert!(repo.prepare_publish(&row, "not-a-remote", "topic").is_err());
            let plan = repo.prepare_publish(&row, "origin", "topic").unwrap();
            run(&["remote", "rename", "origin", "previous"]);
            assert!(repo.push_prepared(&plan).is_err());
            assert!(run(&["--git-dir=origin.git", "for-each-ref"]).is_empty());
            assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
        });
    }

    #[test]
    fn first_push_sets_tracking_but_does_not_guess_between_remotes() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            repo.create_branch("fresh").unwrap();
            repo.push().unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("origin/fresh"));
            run(&["remote", "rename", "origin", "primary"]);
            repo.create_branch("second").unwrap();
            run(&["config", "push.default", "current"]);
            repo.push().unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("primary/second"));
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            repo.create_branch("third").unwrap();
            assert!(repo.push().is_err());
            assert!(run(&["--git-dir=fork.git", "for-each-ref"]).is_empty());
            run(&["config", "remote.pushDefault", "fork"]);
            let row = repo.branch_rows().unwrap().remove(0);
            repo.push_branch(&row, "publish").unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("fork/publish"));
            repo.create_branch("auto").unwrap();
            run(&["config", "push.default", "upstream"]);
            run(&["config", "push.autoSetupRemote", "true"]);
            assert!(repo.push().is_err());
            run(&["config", "branch.auto.remote", "fork"]);
            repo.push().unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("fork/auto"));
        });
    }

    #[test]
    fn a_remote_without_a_url_cannot_push_to_a_same_named_directory() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["config", "--unset", "remote.origin.url"]);
            run(&["init", "-q", "--bare", "origin"]);
            assert!(repo.push().is_err());
            assert!(run(&["--git-dir=origin", "for-each-ref"]).is_empty());
        });
    }

    #[test]
    fn push_respects_default_modes_and_does_not_change_the_upstream() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["push", "-u", "origin", "trunk:review"]);
            let old = run(&["rev-parse", "HEAD"]);
            run(&["commit", "--allow-empty", "-m", "next"]);
            assert!(repo.push().is_err());
            for mode in ["simple", "nothing"] {
                run(&["config", "push.default", mode]);
                assert!(repo.push().is_err());
            }
            run(&["config", "push.default", "current"]);
            repo.push().unwrap();
            let remote = |name| run(&["--git-dir=origin.git", "rev-parse", name]);
            assert_eq!(remote("refs/heads/review"), old);
            assert_eq!(remote("refs/heads/trunk"), run(&["rev-parse", "HEAD"]));
            assert_eq!(repo.upstream().as_deref(), Some("origin/review"));
            run(&["config", "push.default", "upstream"]);
            run(&["config", "--add", "branch.trunk.merge", "refs/heads/review"]);
            assert!(repo.push().is_err());
            assert_eq!(remote("refs/heads/review"), old);
        });
    }

    #[test]
    fn row_push_uses_its_own_remote_and_respects_an_explicit_destination() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["init", "-q", "--bare", "fork.git"]);
            run(&["remote", "add", "fork", "./fork.git"]);
            run(&["push", "-u", "origin", "trunk"]);
            run(&["switch", "-c", "topic"]);
            run(&["push", "-u", "origin", "topic:review"]);
            let old = run(&["rev-parse", "HEAD"]);
            run(&["commit", "--allow-empty", "-m", "topic"]);
            let tip = run(&["rev-parse", "HEAD"]);
            run(&["switch", "trunk"]);
            let row = repo.branch_rows().unwrap().remove(1);
            assert_eq!(row.name, "topic");
            run(&["config", "remote.pushDefault", "fork"]);
            run(&["config", "push.default", "upstream"]);
            assert!(repo.push_branch(&row, "topic").is_err());
            run(&["config", "push.default", "simple"]);
            repo.push_branch(&row, "topic").unwrap();
            assert_eq!(
                run(&["--git-dir=fork.git", "rev-parse", "refs/heads/topic"]),
                tip
            );
            assert_eq!(
                run(&["--git-dir=origin.git", "rev-parse", "refs/heads/review"]),
                old
            );
            run(&["config", "branch.topic.pushRemote", "origin"]);
            run(&[
                "config",
                "remote.origin.push",
                "refs/heads/trunk:refs/heads/other",
            ]);
            assert!(repo.push_branch(&row, "topic").is_err());
            run(&[
                "config",
                "remote.origin.push",
                "refs/heads/topic:refs/heads/patch",
            ]);
            run(&["config", "push.default", "nothing"]);
            repo.push_branch(&row, "topic").unwrap();
            assert_eq!(
                run(&["--git-dir=origin.git", "rev-parse", "refs/heads/patch"]),
                tip
            );
            run(&[
                "config",
                "--add",
                "remote.origin.push",
                "refs/heads/topic:refs/heads/second",
            ]);
            assert!(repo.push_branch(&row, "topic").is_err());
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
        });
    }

    #[test]
    fn push_and_fetch_name_the_branch_even_with_a_matching_tag() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["tag", "trunk"]);
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
            assert_eq!(repo.branches().unwrap()[0].name, "trunk");
            run(&["config", "push.default", "nothing"]);
            assert!(repo.push().is_err());
            run(&["config", "push.default", "simple"]);
            repo.push().unwrap();
            run(&["push", "origin", "refs/tags/trunk"]);
            run(&["update-ref", "-d", "refs/remotes/origin/trunk"]);
            repo.fetch_branch(&repo.branch_rows().unwrap()[0]).unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("origin/trunk"));

            run(&["switch", "--detach"]);
            let short = repo.branch().unwrap();
            run(&["branch", &short]);
            assert!(repo.push().is_err());
            assert!(repo.branches().unwrap().iter().all(|b| !b.current));
        });
    }

    #[test]
    fn restore_recovers_tracking_or_warns_and_keeps_the_local_commits() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["branch", "copy"]);
            run(&["push", "-u", "origin", "copy:review"]);
            let deleted = repo.delete_branch("copy").unwrap();
            assert!(repo.restore_branch(&deleted).unwrap().is_none());
            assert_eq!(run(&["rev-parse", "copy@{u}"]), run(&["rev-parse", "HEAD"]));
            assert!(repo.restore_branch(&deleted).is_err());
            let deleted = repo.delete_branch("copy").unwrap();
            run(&["update-ref", "-d", "refs/remotes/origin/review"]);
            run(&["branch", "refs/remotes/origin/review"]);
            assert!(repo.restore_branch(&deleted).unwrap().is_some());
            assert_eq!(repo.branch_commit("copy").unwrap(), deleted.commit);
            assert!(git(&repo.root, &["rev-parse", "--verify", "copy@{u}"]).is_err());
        });
    }

    #[test]
    fn remote_checkout_keeps_the_chosen_remote_and_refuses_a_name_collision() {
        with_branches(|repo| {
            let run = |args: &[&str]| git(&repo.root, args).unwrap();
            run(&["remote", "add", "backup", "."]);
            run(&["update-ref", "refs/remotes/origin/team/topic", "HEAD"]);
            assert!(repo.checkout_local("team/topic").is_err());
            run(&["commit", "--allow-empty", "-m", "backup"]);
            run(&["update-ref", "refs/remotes/backup/team/topic", "HEAD"]);
            run(&[
                "symbolic-ref",
                "refs/remotes/backup/HEAD",
                "refs/remotes/backup/team/topic",
            ]);
            let remotes = repo.remote_branch_rows();
            let row = |name| remotes.iter().find(|r| r.name == name).unwrap();
            repo.checkout_remote(row("backup/HEAD")).unwrap();
            assert_eq!(repo.branch().as_deref(), Some("team/topic"));
            assert_eq!(repo.upstream().as_deref(), Some("backup/team/topic"));
            assert_eq!(
                repo.branch_commit("trunk").unwrap(),
                repo.branch_commit("team/topic").unwrap()
            );
            repo.checkout_local("trunk").unwrap();
            assert!(repo.checkout_remote(row("origin/team/topic")).is_err());
            assert_eq!(repo.branch().as_deref(), Some("trunk"));
            repo.checkout_remote(row("backup/team/topic")).unwrap();
            assert_eq!(repo.upstream().as_deref(), Some("backup/team/topic"));
            run(&[
                "symbolic-ref",
                "refs/remotes/backup/HEAD",
                "refs/remotes/origin/team/topic",
            ]);
            assert!(repo.checkout_remote(row("backup/HEAD")).is_err());
        });
    }

    /// Against the real git: order, push to a new remote branch, fetch,
    /// delete an unmerged branch and restore it, a branch from a branch.
    #[test]
    fn the_more_menu_works_on_a_repository() {
        use std::path::Path;
        use std::process::Command;
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        let run = |cwd: &Path, args: &[&str]| {
            let ok = Command::new("git")
                .args(args)
                .current_dir(cwd)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {}", args.join(" "));
        };
        let repo = Repo::init(&work).expect("git init");
        run(&work, &["config", "user.email", "weep@example.com"]);
        run(&work, &["config", "user.name", "WEEP Test"]);
        run(&work, &["config", "commit.gpgsign", "false"]);
        run(&work, &["checkout", "-q", "-b", "main"]);
        std::fs::write(work.join("a.txt"), "a\n").unwrap();
        run(&work, &["add", "a.txt"]);
        run(&work, &["commit", "-q", "-m", "one"]);
        run(dir.path(), &["init", "-q", "--bare", "origin.git"]);
        let bare = dir.path().join("origin.git");
        // The main menu's Sync, Pull and Fetch wait for a remote.
        assert!(!repo.has_remote());
        run(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        assert!(repo.has_remote());
        run(&work, &["push", "-q", "-u", "origin", "main"]);
        run(&work, &["checkout", "-q", "-b", "unmerged"]);
        std::fs::write(work.join("u.txt"), "u\n").unwrap();
        run(&work, &["add", "u.txt"]);
        run(&work, &["commit", "-q", "-m", "unmerged"]);
        run(&work, &["checkout", "-q", "main"]);
        run(&work, &["branch", "scratch"]);

        let rows = repo.branch_rows().unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["main", "unmerged", "scratch"]);
        let main = &rows[0];
        assert_eq!(main.upstream.as_deref(), Some("origin/main"));
        assert!(!main.can_push() && main.can_fetch());

        // Push without an upstream: a new remote branch, tracked.
        let scratch = rows.iter().find(|r| r.name == "scratch").unwrap();
        repo.push_branch(scratch, "scratch").expect("push");
        let rows = repo.branch_rows().unwrap();
        let scratch = rows.iter().find(|r| r.name == "scratch").unwrap();
        assert_eq!(scratch.upstream.as_deref(), Some("origin/scratch"));
        repo.fetch_branch(scratch).expect("fetch");
        let remotes: Vec<String> = repo
            .remote_branch_rows()
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert!(remotes.contains(&"origin/scratch".to_string()));

        // Delete an unmerged branch, then Restore.
        let commit = repo.branch_commit("unmerged").unwrap();
        let deleted = repo.delete_branch("unmerged").expect("delete");
        assert!(!repo.branch_exists("unmerged"));
        assert!(repo.restore_branch(&deleted).expect("restore").is_none());
        assert_eq!(repo.branch_commit("unmerged").unwrap(), commit);

        // New Branch from 'unmerged': checked out at its commit.
        let report = repo.create_branch_from("from-u", "unmerged").expect("new");
        assert!(report.contains("from-u"), "{report}");
        assert_eq!(repo.branch().as_deref(), Some("from-u"));
        assert!(work.join("u.txt").exists());
    }
}
