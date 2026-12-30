//! Git for WEEP, M4's first piece: the branch the toolbar shows and the
//! per-file status the Files tree colours (`editor.gitDiff.text.*`,
//! `icon.background.*`, `docs/fleet-probe.md`, eighth pass), a file's
//! changed lines for the gutter, its history and its blame, the index for
//! the Git tool (stage, unstage, commit), push, pull and revert, the line
//! diff behind the Changed Files tab (ninth pass), and its single hunks
//! staged, unstaged or reverted through `git apply` (`Repo::stage_hunk`).
//! `conflict` (M10) reads an unmerged file's three stages, merges them
//! three ways and resolves it region by region, and makes branches. Everything
//! shells out to the `git` on the path, as Fleet does
//! (`git.discoverGitManually`); when there is no git, there is no repository
//! and nothing is coloured.

use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;

pub mod blame;
pub mod branches;
mod commit_actions;
pub mod conflict;
mod index_hunks;
mod pull;
mod push;
pub mod refs;
mod revert;
mod revision;
pub mod words;
pub use blame::{age_fade, blame_date, code_author, local_offset, CodeAuthor};
pub use branches::{BranchRow, DeletedBranch, RefRow, RemoteBranch};
pub use commit_actions::{BranchHead, ResetMode};
pub use conflict::{
    has_markers, mark_plan, marker_blocks, merge3, sanitize_branch_name, Chunk, ChunkKind,
    ConflictKind, FileConflict, MarkPlan, MarkerBlock, MarkerChoice, Merge, MergeState, Operation,
    Region, Resolution, Side, Stages,
};
pub use pull::{PendingPull, PullTarget};
pub use push::PushPlan;
pub use refs::{parse_refs, HistoryRef};
pub use revert::RevertPlan;
pub use revision::{RevisionDiff, MAX_REVISION_BYTES};
pub use words::{line_pieces, word_diff, WordChange};

/// What `git status` says about a file, folded to the states Fleet colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Staged as new or copied (`A`, `C`).
    Added,
    /// Changed in the index or the work tree (`M`, `T`).
    Modified,
    /// Staged as renamed (`R`); the new path carries it.
    Renamed,
    /// Deleted in the index or the work tree.
    Deleted,
    /// Removed from the index, with an untracked file at the same path.
    Recreated,
    /// Not tracked (`??`).
    Untracked,
    /// An unmerged path (`U` on either side, `AA`, `DD`).
    Conflict,
    /// Ignored (`!!`, only with `--ignored`).
    Ignored,
}

impl Status {
    /// The two columns of a porcelain v1 entry.
    pub fn from_xy(x: u8, y: u8) -> Option<Status> {
        Some(match (x, y) {
            (b'?', b'?') => Status::Untracked,
            (b'!', b'!') => Status::Ignored,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Status::Conflict,
            (b'R', _) => Status::Renamed,
            (b'A' | b'C', _) => Status::Added,
            (b'D', _) | (_, b'D') => Status::Deleted,
            (b'M', _) | (b'T', _) | (_, b'M') | (_, b'T') => Status::Modified,
            _ => return None,
        })
    }
}

/// One changed file as the Git tool lists it: its status, whether the index
/// holds it (the row's checkbox) and, for a rename, the old path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEntry {
    pub path: PathBuf,
    pub status: Status,
    /// The index holds a change of the file.
    pub staged: bool,
    /// The work tree holds one the index does not (an untracked file too).
    /// Both at once: a file with single hunks staged, or edited again.
    pub unstaged: bool,
    pub old_path: Option<PathBuf>,
}

impl StatusEntry {
    /// All of the file's change is in the index: its checkbox is checked,
    /// and a click unstages it. With some of it staged the box shows the
    /// file half staged, and a click stages the rest.
    pub fn fully_staged(&self) -> bool {
        self.staged && !self.unstaged
    }
}

/// A repository found above a workspace folder.
#[derive(Clone, Debug)]
pub struct Repo {
    /// The work tree's top level, absolute.
    pub root: PathBuf,
}

/// `git <args>` in `dir`. On Windows git is a console program and a release WEEP is
/// not (no console to share), so without CREATE_NO_WINDOW every call would flash a
/// console window of its own in front of the editor.
fn git_command(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// git's global option that takes the paths after `--` as names, not
/// patterns: a file called `a*.rs` or `[x].txt` is that file alone.
const LITERAL: &str = "--literal-pathspecs";

fn full_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = git_command(dir, args)
        .output()
        .with_context(|| format!("git {}", args.join(" ")))?;
    if !output.status.success() {
        anyhow::bail!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

impl Repo {
    /// The repository holding `dir`, if git is on the path and `dir` is in
    /// a work tree.
    pub fn discover(dir: &Path) -> Option<Repo> {
        let out = git(dir, &["rev-parse", "--show-toplevel", "--show-prefix"]).ok()?;
        let text = String::from_utf8_lossy(&out);
        let mut lines = text.lines();
        let top = lines.next()?.trim();
        if top.is_empty() {
            return None;
        }
        let prefix = lines.next().unwrap_or("").trim();
        Some(Repo {
            root: root_spelled_like(dir, top, prefix),
        })
    }
}

/// The work tree's top level spelled the way `dir` is: git prints a mapped
/// network drive as its UNC path (`//server/share/repo`), which never equals
/// the workspace's `Z:\repo\...` paths, so the statuses keyed by it would
/// colour no row. `prefix` is `dir` relative to the top level (git's
/// `--show-prefix`), so the root is `dir` less that many components; `top`
/// itself when they do not line up.
fn root_spelled_like(dir: &Path, top: &str, prefix: &str) -> PathBuf {
    let depth = Path::new(prefix)
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .count();
    let dir = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(dir))
            .unwrap_or_else(|_| dir.to_path_buf())
    };
    let same_name = |a: &Path, b: &Path| {
        a.file_name()
            .zip(b.file_name())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    match dir.ancestors().nth(depth) {
        Some(root) if same_name(root, Path::new(top)) => root.to_path_buf(),
        _ => PathBuf::from(top),
    }
}

impl Repo {
    /// HEAD names a branch even before the first commit. A detached HEAD
    /// instead displays its short commit id.
    pub fn branch(&self) -> Option<String> {
        let mut out = git(&self.root, &["branch", "--show-current"]).ok()?;
        if out.trim_ascii().is_empty() {
            out = git(&self.root, &["rev-parse", "--short", "HEAD"]).ok()?;
        }
        let name = String::from_utf8_lossy(&out).trim().to_string();
        (!name.is_empty()).then_some(name)
    }

    /// Every file with a status, by absolute path. Folders are not listed;
    /// Fleet colours only files.
    pub fn status(&self) -> Result<HashMap<PathBuf, Status>> {
        let out = git(
            &self.root,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        )?;
        Ok(parse_status(&out, &self.root))
    }
}

/// One changed run of lines in a file against HEAD, for the gutter's line
/// status (`editor.showLineStatus`). Rows are zero-based in the current
/// text; a deletion is the row the removed lines sat before, with no rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub row: usize,
    pub rows: usize,
    pub kind: HunkKind,
    /// The lines HEAD had there (what Revert puts back).
    pub old: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkKind {
    Added,
    Modified,
    Deleted,
}

impl HunkKind {
    fn from_lengths(old: usize, new: usize) -> Self {
        match (old, new) {
            (_, 0) => Self::Deleted,
            (0, _) => Self::Added,
            _ => Self::Modified,
        }
    }
}

impl Repo {
    /// The file's changed lines against HEAD (index and work tree together,
    /// as Fleet's gutter marks them); an untracked file has none.
    pub fn line_status(&self, path: &Path) -> Result<Vec<Hunk>> {
        let rel = self.relative(path);
        let mut args = PATCH_DIFF.to_vec();
        args.extend(["HEAD", "--", &rel]);
        let out = git(&self.root, &args)?;
        Ok(parse_hunks(&String::from_utf8_lossy(&out)))
    }
}

impl Repo {
    /// A changed file's hunks against HEAD for the Changed Files tab: as
    /// [`Repo::line_status`], but a rename is followed to its old path so
    /// the diff is of the contents, not a whole file added.
    pub fn file_diff(&self, entry: &StatusEntry) -> Result<Vec<Hunk>> {
        // Git's diff sees only the staged deletion, not the untracked
        // replacement. The caller must compare the two texts directly.
        anyhow::ensure!(
            entry.status != Status::Recreated,
            "Compare HEAD and the replacement file directly."
        );
        let rel = self.relative(&entry.path);
        let mut args = PATCH_DIFF.to_vec();
        args.extend(["-M", "HEAD", "--", &rel]);
        let old;
        if let Some(old_path) = &entry.old_path {
            old = self.relative(old_path);
            args.push(&old);
        }
        let out = git(&self.root, &args)?;
        Ok(parse_hunks(&String::from_utf8_lossy(&out)))
    }
}

/// The rows of a side-by-side view from git's own hunks, so the pairing
/// is git's (and Fleet's) rather than a second diff's; None when the hunks
/// do not fit texts of these lengths.
pub fn ops_from_hunks(hunks: &[Hunk], old_len: usize, new_len: usize) -> Option<Vec<LineOp>> {
    let mut ops = Vec::new();
    let (mut o, mut n) = (0, 0);
    for h in hunks {
        while n < h.row {
            if o >= old_len || n >= new_len {
                return None;
            }
            ops.push(LineOp::Keep(o, n));
            o += 1;
            n += 1;
        }
        if n != h.row {
            return None;
        }
        for _ in 0..h.old.len() {
            if o >= old_len {
                return None;
            }
            ops.push(LineOp::Remove(o));
            o += 1;
        }
        for _ in 0..h.rows {
            if n >= new_len {
                return None;
            }
            ops.push(LineOp::Add(n));
            n += 1;
        }
    }
    while n < new_len {
        if o >= old_len {
            return None;
        }
        ops.push(LineOp::Keep(o, n));
        o += 1;
        n += 1;
    }
    (o == old_len).then_some(ops)
}

/// A patch adds a newline even to an unterminated line, then marks it
/// with a separate `\ No newline…` line. Only a real LF can be part of CRLF.
fn line_body(line: &str, terminated: bool) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    if terminated {
        line.strip_suffix('\r').unwrap_or(line)
    } else {
        line
    }
}

/// Parses the `@@ -a,b +c,d @@` lines of a unified diff with no context.
pub fn parse_hunks(diff: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    let mut lines = diff.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let Some((_, old_len, start, rows)) = parse_hunk_header(line.as_bytes()) else {
            continue;
        };
        let row = if rows == 0 { start } else { start - 1 };
        let mut old = Vec::new();
        while old.len() < old_len {
            let Some(line) = lines.next_if(|s| s.starts_with('-')) else {
                break;
            };
            let last = lines.peek().is_some_and(|s| s.starts_with("\\ "));
            old.push(line_body(&line[1..], !last).to_owned());
        }
        hunks.push(Hunk {
            row,
            rows,
            kind: HunkKind::from_lengths(old_len, rows),
            old,
        });
    }
    hunks
}

/// The gutter diff for unsaved edits. LF and CRLF compare equal, but
/// the absence of a final newline changes the last line, as in Git.
pub fn line_hunks(old: &str, new: &str) -> Vec<Hunk> {
    fn lines(text: &str) -> Vec<(&str, bool)> {
        text.split_inclusive('\n')
            .map(|line| {
                let terminated = line.ends_with('\n');
                (line_body(line, terminated), terminated)
            })
            .collect()
    }
    let (old, new) = (lines(old), lines(new));
    changes_from_ops(&diff_lines(&old, &new))
        .into_iter()
        .map(|change| Hunk {
            row: change.new.start,
            rows: change.new.len(),
            kind: HunkKind::from_lengths(change.old.len(), change.new.len()),
            old: old[change.old].iter().map(|&(s, _)| s.to_owned()).collect(),
        })
        .collect()
}

/// One commit of a history (`git/history/*`, `git/file-history`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub short_id: String,
    pub author: String,
    /// ISO 8601, as `%aI` prints it.
    pub date: String,
    pub summary: String,
    pub body: String,
    /// The parents' full ids (`%P`): none for a root, two or more for a merge.
    pub parents: Vec<String>,
}

/// Which path matched a commit depends on the selected file or folder.
#[derive(Default)]
pub struct CommitLog {
    pub commits: Vec<Commit>,
    pub matched_paths: HashMap<String, PathBuf>,
}

/// Who last changed one line (`git/toggle-blame`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameLine {
    pub short_id: String,
    pub author: String,
    /// `author-time`: unix seconds as parsed; `Repo::blame` replaces it
    /// with the local time (`2025-12-31T18:00`).
    pub date: String,
    /// `author-tz`: `+0100`.
    pub tz: String,
    pub summary: String,
    /// An uncommitted line (the all-zero commit).
    pub uncommitted: bool,
    /// `author-time`, unix seconds, kept once `date` is local (the bar's
    /// fade by age; `blame::BlameLine::date_label`).
    pub time: i64,
}

/// Seven NUL-ended fields; the date in the machine's zone, as Fleet shows it
/// (the fixture's `2026-01-01T00:00:00Z` commit reads `18:00 Dec 31, 2025`
/// in Fleet's rows, ninth pass).
const LOG_FIELDS: &str = "%H%x00%h%x00%an%x00%ad%x00%s%x00%b%x00%P";
const LOG_DATE: &str = "--date=format-local:%Y-%m-%dT%H:%M:%S";

// A short branch name may also be a tag or a branch in the other namespace.
fn history_ref(name: &str, remote: bool) -> String {
    let namespace = if remote { "remotes" } else { "heads" };
    format!("refs/{namespace}/{name}")
}

impl HistoryRef {
    pub fn history_ref(&self) -> String {
        history_ref(&self.name, self.remote)
    }
}

impl RefRow {
    pub fn history_ref(&self) -> String {
        history_ref(&self.name, self.remote)
    }
}

impl Repo {
    /// The newest `limit` commits of the repository, or of one file.
    pub fn history(&self, path: Option<&Path>, limit: usize) -> Result<Vec<Commit>> {
        self.history_of(None, path, limit)
    }

    /// Commits reachable from HEAD but not from any remote-tracking ref.
    /// The count includes rows beyond the visible page.
    pub fn unpublished_commits(&self, limit: usize) -> Result<(usize, Vec<Commit>)> {
        let revisions = ["HEAD", "--not", "--remotes", "--"];
        let page = format!("-n{}", limit.saturating_add(1));
        let format = format!("--format={LOG_FIELDS}");
        let mut args = vec!["log", "-z", &format, LOG_DATE, &page];
        args.extend(revisions);
        let log = git(&self.root, &args)?;
        let mut rows = parse_history(&String::from_utf8_lossy(&log), None).commits;
        if rows.len() <= limit {
            return Ok((rows.len(), rows));
        }
        rows.truncate(limit);
        let mut args = vec!["rev-list", "--count"];
        args.extend(revisions);
        let count = git(&self.root, &args)?;
        Ok((std::str::from_utf8(&count)?.trim().parse()?, rows))
    }

    /// The same on another branch (the History tool's branch chip); None
    /// is HEAD.
    pub fn history_of(
        &self,
        branch: Option<&str>,
        path: Option<&Path>,
        limit: usize,
    ) -> Result<Vec<Commit>> {
        Ok(self.commit_log(branch, path, limit)?.commits)
    }

    /// Keep a file's name at each revision alongside the log, including renames.
    pub fn commit_log(
        &self,
        branch: Option<&str>,
        path: Option<&Path>,
        limit: usize,
    ) -> Result<CommitLog> {
        let limit = format!("-n{limit}");
        let rel = match (branch, path) {
            (None, Some(path)) => Some(self.relative(&self.index_path_at_head(path)?)),
            _ => path.map(|p| self.relative(p)),
        }
        .filter(|p| !p.is_empty());
        // An empty field marks each header among the -z paths. Git's --name-only
        // gives the destination at a rename, then the old name further back.
        let marker = if rel.is_some() { "%x00" } else { "" };
        let format = format!("--format={marker}{LOG_FIELDS}");
        let mut args = vec![LITERAL, "log", "-z", &format, LOG_DATE, &limit];
        if rel.is_some() {
            args.extend(["--follow", "--name-only"]);
        }
        args.push("--end-of-options");
        args.extend(branch);
        args.push("--");
        args.extend(rel.as_deref());
        let out = git(&self.root, &args)?;
        Ok(parse_history(
            &String::from_utf8_lossy(&out),
            rel.map(|_| self.root.as_path()),
        ))
    }

    /// One entry per line of the file as it is on disk, each commit's
    /// time in the machine's zone (`2026-01-01T00:00`).
    pub fn blame(&self, path: &Path) -> Result<Vec<BlameLine>> {
        let rel = self.relative(path);
        let out = git(&self.root, &["blame", "--line-porcelain", "--", &rel])?;
        let mut lines = parse_blame(&String::from_utf8_lossy(&out));
        let mut ids: Vec<String> = lines
            .iter()
            .filter(|l| !l.uncommitted)
            .map(|l| l.short_id.clone())
            .collect();
        ids.sort();
        ids.dedup();
        if !ids.is_empty() {
            let mut args = vec![
                "log",
                "--no-walk=unsorted",
                "--format=%h%x00%ad%x00",
                "--date=format-local:%Y-%m-%dT%H:%M",
            ];
            args.extend(ids.iter().map(String::as_str));
            if let Ok(out) = git(&self.root, &args) {
                let text = String::from_utf8_lossy(&out);
                let mut fields = text.split('\0').map(|s| s.trim_start_matches('\n'));
                let mut days: HashMap<String, String> = HashMap::new();
                while let (Some(id), Some(day)) = (fields.next(), fields.next()) {
                    if id.is_empty() {
                        break;
                    }
                    days.insert(id.to_string(), day.to_string());
                }
                for line in &mut lines {
                    if let Some(day) = days.get(&line.short_id) {
                        line.date = day.clone();
                    }
                }
            }
        }
        Ok(lines)
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/")
    }
}

/// A local branch (`git branch`), for the branch tag's menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    /// Ahead of and behind its upstream, when it has one.
    pub upstream: Option<AheadBehind>,
}

impl Repo {
    /// The local branches, the checked-out one marked.
    pub fn branches(&self) -> Result<Vec<Branch>> {
        Ok(self
            .local_branch_rows()?
            .into_iter()
            .map(|row| Branch {
                name: row.name,
                current: row.current,
                upstream: row.counts,
            })
            .collect())
    }

    /// Like `checkout_report`, without the success message.
    pub fn checkout(&self, branch: &str) -> Result<()> {
        self.checkout_report(branch).map(|_| ())
    }
}

/// Commits ahead of and behind the upstream branch (`git.autoFetch` feeds
/// this: "incoming/outgoing commits in the Git panel").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AheadBehind {
    pub ahead: usize,
    pub behind: usize,
}

impl Repo {
    /// `git fetch` from every remote, quietly; the work of `git.autoFetch`.
    pub fn fetch(&self) -> Result<()> {
        git(
            &self.root,
            &["fetch", "--all", "--quiet", "--no-write-fetch-head"],
        )
        .map(|_| ())
    }

    /// How far HEAD is from its upstream; None without an upstream.
    pub fn ahead_behind(&self) -> Option<AheadBehind> {
        let out = git(
            &self.root,
            &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
        )
        .ok()?;
        parse_ahead_behind(&String::from_utf8_lossy(&out))
    }

    /// Whether the repository has a remote (Fleet greys Sync, Pull and
    /// Fetch without one).
    pub fn has_remote(&self) -> bool {
        self.remote_names().is_ok_and(|names| !names.is_empty())
    }

    pub fn remote_names(&self) -> Result<Vec<String>> {
        let out = git(&self.root, &["remote"])?;
        Ok(std::str::from_utf8(&out)?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    /// The upstream branch's short name (`origin/main`), if HEAD has one.
    pub fn upstream(&self) -> Option<String> {
        let out = git(
            &self.root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "--symbolic-full-name",
                "@{upstream}",
            ],
        )
        .ok()?;
        let name = String::from_utf8_lossy(&out).trim().to_string();
        (!name.is_empty()).then_some(name)
    }

    /// The file's text in HEAD, or None when HEAD does not have the path
    /// (an added or untracked file).
    pub fn head_text(&self, path: &Path) -> Option<String> {
        let spec = format!("HEAD:{}", self.relative(path));
        let out = git(&self.root, &["show", &spec]).ok()?;
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    /// Revert immediately. A caller asking for confirmation uses prepare_revert
    /// before opening the dialog and applies the plan when the user agrees.
    pub fn revert(&self, entry: &StatusEntry) -> Result<()> {
        self.prepare_revert(vec![entry.clone()])?.apply()
    }

    fn check_revert_path(&self, path: &Path, must_be_absent: bool) -> Result<()> {
        check_file_name(&self.relative(path))?;
        let mut current = self.root.clone();
        for part in path.strip_prefix(&self.root)?.components() {
            current.push(part);
            match current.symlink_metadata() {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                Err(e) => return Err(e.into()),
                Ok(meta) if current != path && meta.is_dir() && !meta.is_symlink() => {}
                Ok(meta)
                    if current == path
                        && meta.is_file()
                        && !meta.is_symlink()
                        && !must_be_absent => {}
                Ok(_) => anyhow::bail!("Revert would overwrite '{}'", current.display()),
            }
        }
        Ok(())
    }
}

fn trash_file(path: &Path) -> Result<()> {
    trash::delete(path).with_context(|| format!("trash {}", path.display()))
}

/// Runs git for its report (push and pull write theirs to stderr), failing
/// with that report when the command does.
fn git_report(dir: &Path, args: &[&str]) -> Result<String> {
    let output = git_command(dir, args)
        .output()
        .with_context(|| format!("git {}", args.join(" ")))?;
    let mut text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !err.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&err);
    }
    if output.status.success() {
        Ok(text)
    } else {
        anyhow::bail!("git {}: {text}", args.join(" "))
    }
}

/// `git <args>` with `input` on its standard input (`git apply -`).
fn git_stdin(dir: &Path, args: &[&str], input: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = git_command(dir, args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("git {}", args.join(" ")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        anyhow::bail!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

// ---- single hunks: staging, unstaging and reverting one change ---------------------

/// One file's part of a unified diff, kept byte for byte as git printed it
/// (a CRLF line keeps its CR, `\ No newline at end of file` stays after its
/// line), so that some of its hunks can be fed back to `git apply`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePatch {
    /// The lines before the first hunk (`diff --git`, `index`, the modes,
    /// `---`, `+++`), each with its newline.
    pub header: Vec<Vec<u8>>,
    pub hunks: Vec<PatchHunk>,
}

/// One `@@ -a,b +c,d @@` hunk and its body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchHunk {
    /// As git numbers them: 1-based starts, and for an empty side the line
    /// before the change (0 at the top).
    pub old_start: usize,
    pub old_len: usize,
    pub new_start: usize,
    pub new_len: usize,
    /// The body as git printed it, newlines included.
    pub lines: Vec<Vec<u8>>,
}

/// Zero-based rows from git's numbering; an empty side is the empty range
/// at the row the change sits before.
fn zero_based(start: usize, len: usize) -> Range<usize> {
    if len == 0 {
        start..start
    } else {
        start - 1..start - 1 + len
    }
}

impl PatchHunk {
    /// The rows of the old side, zero-based.
    pub fn old_rows(&self) -> Range<usize> {
        zero_based(self.old_start, self.old_len)
    }

    /// For an index-to-worktree patch these are the lines in the index.
    pub fn removed_lines(&self) -> Result<Vec<&str>> {
        let mut lines = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            let Some(text) = line.strip_prefix(b"-") else {
                continue;
            };
            let text = std::str::from_utf8(text)?;
            let final_line = self.lines.get(i + 1).is_some_and(|s| s.starts_with(b"\\ "));
            lines.push(line_body(text, !final_line));
        }
        anyhow::ensure!(lines.len() == self.old_len, "Missing lines in Git patch");
        Ok(lines)
    }

    /// The rows of the new side, zero-based.
    pub fn new_rows(&self) -> Range<usize> {
        zero_based(self.new_start, self.new_len)
    }
}

/// Parses `@@ -a[,b] +c[,d] @@…` into (a, b, c, d).
fn parse_hunk_header(line: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let text = std::str::from_utf8(line.strip_prefix(b"@@ -")?).ok()?;
    let (old, rest) = text.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let range = |s: &str| -> Option<(usize, usize)> {
        match s.split_once(',') {
            Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let (a, b) = range(old)?;
    let (c, d) = range(new)?;
    Some((a, b, c, d))
}

/// Splits a unified diff into its files, each from its `diff --git` line.
pub fn parse_patches(diff: &[u8]) -> Vec<FilePatch> {
    let mut files: Vec<FilePatch> = Vec::new();
    for line in diff.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"diff --git ") {
            files.push(FilePatch {
                header: vec![line.to_vec()],
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with(b"@@ -") {
            if let Some((old_start, old_len, new_start, new_len)) = parse_hunk_header(line) {
                file.hunks.push(PatchHunk {
                    old_start,
                    old_len,
                    new_start,
                    new_len,
                    lines: Vec::new(),
                });
                continue;
            }
        }
        match file.hunks.last_mut() {
            Some(hunk) => hunk.lines.push(line.to_vec()),
            None => file.header.push(line.to_vec()),
        }
    }
    files
}

/// A path as git quotes it in a patch header: always in double quotes, with
/// C escapes for the quote, the backslash and control bytes and octal for
/// every byte past ASCII (which `git apply` reads back), so that spaces,
/// tabs and non-ASCII names survive.
pub fn quote_path(path: &str) -> String {
    let mut out = String::from("\"");
    for &b in path.as_bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03o}")),
        }
    }
    out.push('"');
    out
}

impl FilePatch {
    /// The patch creates the file (`new file mode`).
    pub fn is_creation(&self) -> bool {
        self.header.iter().any(|l| l.starts_with(b"new file mode"))
    }

    /// The patch deletes the file (`deleted file mode`).
    pub fn is_deletion(&self) -> bool {
        self.header
            .iter()
            .any(|l| l.starts_with(b"deleted file mode"))
    }

    /// A patch of only the hunks `keep` (indices, in order) for `git apply
    /// --unidiff-zero`, its new sides renumbered as if the others were not
    /// there. A creation or deletion (one hunk: the whole file) keeps git's
    /// header; any other change gets a plain header on `path` (relative to
    /// the work tree, `/`-separated), so a rename's or a mode change's hunk
    /// applies as a change of content alone.
    pub fn subset(&self, keep: &[usize], path: &str) -> Vec<u8> {
        self.subset_for_apply(keep, path, false)
    }

    fn subset_for_apply(&self, keep: &[usize], path: &str, reverse: bool) -> Vec<u8> {
        let mut out = Vec::new();
        if self.is_creation() || self.is_deletion() {
            for line in &self.header {
                out.extend_from_slice(line);
            }
        } else {
            let a = quote_path(&format!("a/{path}"));
            let b = quote_path(&format!("b/{path}"));
            out.extend_from_slice(format!("diff --git {a} {b}\n--- {a}\n+++ {b}\n").as_bytes());
        }
        let (mut skipped_old, mut skipped_new) = (0, 0);
        for (ix, hunk) in self.hunks.iter().enumerate() {
            if !keep.contains(&ix) {
                skipped_old += hunk.old_len;
                skipped_new += hunk.new_len;
                continue;
            }
            // Only renumber the output side. With --reverse Git reads the
            // new side from the index, including all the skipped edits.
            let (mut old_start, mut new_start) = (hunk.old_start, hunk.new_start);
            if reverse {
                old_start = old_start - skipped_old + skipped_new;
            } else {
                new_start = new_start - skipped_new + skipped_old;
            }
            out.extend_from_slice(
                format!(
                    "@@ -{},{} +{},{} @@\n",
                    old_start, hunk.old_len, new_start, hunk.new_len
                )
                .as_bytes(),
            );
            for line in &hunk.lines {
                out.extend_from_slice(line);
            }
            if hunk.lines.last().is_some_and(|l| !l.ends_with(b"\n")) {
                // The diff's last line came without one; `git apply` wants it.
                out.push(b'\n');
            }
        }
        out
    }
}

/// One change the Changed Files tab shows: a run of changed rows between
/// HEAD's text (`old`) and the work tree's (`new`), zero-based; an empty
/// side is the empty range at the row the change sits before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changes of a line diff: each run of removed and added rows.
pub fn changes_from_ops(ops: &[LineOp]) -> Vec<Change> {
    let mut changes: Vec<Change> = Vec::new();
    let (mut o, mut n) = (0, 0);
    let mut open = false;
    for op in ops {
        match *op {
            LineOp::Keep(a, b) => {
                open = false;
                o = a + 1;
                n = b + 1;
            }
            LineOp::Remove(a) => {
                if !open {
                    changes.push(Change {
                        old: a..a,
                        new: n..n,
                    });
                    open = true;
                }
                if let Some(c) = changes.last_mut() {
                    c.old.end = a + 1;
                }
                o = a + 1;
            }
            LineOp::Add(b) => {
                if !open {
                    changes.push(Change {
                        old: o..o,
                        new: b..b,
                    });
                    open = true;
                }
                if let Some(c) = changes.last_mut() {
                    c.new.end = b + 1;
                }
                n = b + 1;
            }
        }
    }
    changes
}

/// Whether two row ranges meet: overlapping rows, or an empty range (a
/// place between rows) at or inside the other's ends.
pub fn ranges_touch(a: &Range<usize>, b: &Range<usize>) -> bool {
    match (a.is_empty(), b.is_empty()) {
        (false, false) => a.start < b.end && b.start < a.end,
        (true, true) => a.start == b.start,
        (true, false) => b.start <= a.start && a.start <= b.end,
        (false, true) => a.start <= b.start && b.start <= a.end,
    }
}

/// `new` with one change reverted: its rows of `new` take `old`'s rows
/// back (the old side's "»" in the Changed Files tab, which edits the
/// document, not the file: the git probe's hunk-05). Rows are `\n`-split
/// as the tab numbers them, the empty row after a final newline included;
/// a CR before a newline is dropped, as the document holds LF.
pub fn revert_change(old: &str, new: &str, change: &Change) -> String {
    let old = old.replace("\r\n", "\n");
    let new = new.replace("\r\n", "\n");
    let old_rows: Vec<&str> = old.split('\n').collect();
    let mut rows: Vec<&str> = new.split('\n').collect();
    let clamp = |r: &Range<usize>, len: usize| r.start.min(len)..r.end.min(len);
    let from = clamp(&change.old, old_rows.len());
    let to = clamp(&change.new, rows.len());
    rows.splice(to, old_rows[from].iter().copied());
    rows.join("\n")
}

/// `git diff-tree -z --name-status` as entries (committed: neither staged
/// nor unstaged): `M\0path\0`, `R100\0old\0new\0`.
pub fn parse_name_status(out: &[u8], root: &Path) -> Vec<StatusEntry> {
    let mut fields = out
        .split(|b| *b == 0)
        .map(|f| String::from_utf8_lossy(f).into_owned());
    let mut entries = Vec::new();
    while let Some(code) = fields.next() {
        let Some(kind) = code.chars().next() else {
            continue;
        };
        let Some(first) = fields.next() else {
            break;
        };
        let (old_path, path) = if matches!(kind, 'R' | 'C') {
            match fields.next() {
                Some(new) => (Some(root.join(&first)), new),
                None => break,
            }
        } else {
            (None, first)
        };
        let status = match kind {
            'A' | 'C' => Status::Added,
            'D' => Status::Deleted,
            'R' => Status::Renamed,
            _ => Status::Modified,
        };
        entries.push(StatusEntry {
            path: root.join(path),
            status,
            staged: false,
            unstaged: false,
            old_path,
        });
    }
    entries
}

/// How much of a change the index holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Staging {
    Unstaged,
    Staged,
    /// Some of it is staged, some not.
    Partly,
}

/// A changed file's two diffs against the index, at git's finest grain
/// (`-U0`): HEAD to the index (what is staged) and the index to the work
/// tree (what is not).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexDiff {
    pub staged: Option<FilePatch>,
    pub unstaged: Option<FilePatch>,
    /// An untracked file: git diffs it against nothing, the whole file is
    /// one unstaged change.
    pub untracked: bool,
}

impl IndexDiff {
    /// The staged hunks within `old` (HEAD's rows).
    pub fn staged_in(&self, old: &Range<usize>) -> Vec<usize> {
        hunks_touching(self.staged.as_ref(), |h| ranges_touch(&h.old_rows(), old))
    }

    /// The unstaged hunks within `new` (the work tree's rows).
    pub fn unstaged_in(&self, new: &Range<usize>) -> Vec<usize> {
        hunks_touching(self.unstaged.as_ref(), |h| ranges_touch(&h.new_rows(), new))
    }

    /// How much of `change` is staged; None when neither diff has a hunk
    /// there (git paired the rows differently, or the file is binary).
    pub fn staging(&self, change: &Change) -> Option<Staging> {
        // Git emits disjoint hunks in row order. A checkbox needs only the
        // first match. Keep both boundaries for empty insertions/deletions.
        fn touches(
            patch: Option<&FilePatch>,
            target: &Range<usize>,
            rows: impl Fn(&PatchHunk) -> Range<usize>,
        ) -> bool {
            let Some(patch) = patch else { return false };
            let first = patch.hunks.partition_point(|h| rows(h).end < target.start);
            patch.hunks[first..]
                .iter()
                .map(rows)
                .take_while(|r| r.start <= target.end)
                .any(|r| ranges_touch(&r, target))
        }

        if self.untracked {
            return Some(Staging::Unstaged);
        }
        let staged = touches(self.staged.as_ref(), &change.old, PatchHunk::old_rows);
        let unstaged = touches(self.unstaged.as_ref(), &change.new, PatchHunk::new_rows);
        match (staged, unstaged) {
            (false, false) => None,
            (true, false) => Some(Staging::Staged),
            (false, true) => Some(Staging::Unstaged),
            (true, true) => Some(Staging::Partly),
        }
    }
}

fn hunks_touching(patch: Option<&FilePatch>, touch: impl Fn(&PatchHunk) -> bool) -> Vec<usize> {
    patch.map_or_else(Vec::new, |p| {
        p.hunks
            .iter()
            .enumerate()
            .filter(|(_, h)| touch(h))
            .map(|(ix, _)| ix)
            .collect()
    })
}

/// `git diff` for patches to apply: no colour, no external or textconv
/// driver, git's own `a/` `b/` prefixes whatever the user's config says,
/// paths taken literally.
const PATCH_DIFF: [&str; 9] = [
    LITERAL,
    "diff",
    "-U0",
    "--inter-hunk-context=0",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

// Even literal pathspecs match children of a directory. Require one raw
// record with the exact names before using the patch from the same diff.
fn index_patch(out: &[u8], path: &str, old: Option<&str>) -> Result<Option<FilePatch>> {
    if out.is_empty() && old.is_none() {
        return Ok(None);
    }
    let mut raw = out.splitn(2, |&b| b == 0);
    let code = raw
        .next()
        .and_then(|line| line.rsplit(|&b| b == b' ').next());
    let names = match (code, old) {
        (Some([b'R', ..]), Some(old)) => format!("{old}\0{path}\0\0"),
        (Some([b'A' | b'D' | b'M' | b'T']), None) => format!("{path}\0\0"),
        _ => anyhow::bail!("The file status changed. Refresh the file list."),
    };
    let diff = raw
        .next()
        .and_then(|data| data.strip_prefix(names.as_bytes()))
        .context("The diff includes unexpected paths. Refresh the file list.")?;
    let mut patches = parse_patches(diff);
    anyhow::ensure!(patches.len() == 1, "Expected one Git patch for '{path}'");
    Ok(patches.pop())
}

impl Repo {
    /// The file's staged and unstaged hunks. A rename's staged side is
    /// diffed from its old path, as the Changed Files tab shows it.
    pub fn index_diff(&self, entry: &StatusEntry) -> Result<IndexDiff> {
        anyhow::ensure!(
            entry.status != Status::Recreated,
            "This file was removed from the index. Use Add or Unstage on the whole file."
        );
        if entry.status == Status::Untracked {
            return Ok(IndexDiff {
                untracked: true,
                ..IndexDiff::default()
            });
        }
        let rel = self.relative(&entry.path);
        let old = entry.old_path.as_ref().map(|p| self.relative(p));
        let mut args = PATCH_DIFF.to_vec();
        args.extend(["--raw", "-z", "--patch"]);
        let mut staged_args = args.clone();
        staged_args.push("--cached");
        if old.is_some() {
            staged_args.push("-M");
        }
        staged_args.extend(["--", &rel]);
        staged_args.extend(old.as_deref());
        let staged = index_patch(&git(&self.root, &staged_args)?, &rel, old.as_deref())?;
        // A replacement may have appeared since the deletion card opened.
        // Its bytes never appear in either of Git's patches.
        if entry.status == Status::Deleted || staged.as_ref().is_some_and(FilePatch::is_deletion) {
            self.check_revert_path(&entry.path, true)
                .context("The deleted path is back on disk. Review the file list.")?;
        }
        args.extend(["--", &rel]);
        let unstaged = index_patch(&git(&self.root, &args)?, &rel, None)?;
        Ok(IndexDiff {
            staged,
            unstaged,
            untracked: false,
        })
    }

    /// Reject a stale card if either side or the index changed. For an
    /// untracked file, check its status in place of the missing index diff.
    pub fn toggle_hunk(
        &self,
        entry: &StatusEntry,
        change: &Change,
        shown: &IndexDiff,
        shown_old: Option<&str>,
        shown_new: Option<&str>,
    ) -> Result<()> {
        let staging = shown
            .staging(change)
            .context("No matching change in the index diff")?;
        let index_matches = if shown.untracked {
            let rel = self.relative(&entry.path);
            let status = git(
                &self.root,
                &[
                    LITERAL,
                    "status",
                    "--porcelain=v1",
                    "-z",
                    "--untracked-files=all",
                    "--",
                    &rel,
                ],
            )?;
            parse_status_entries(&status, &self.root).as_slice() == std::slice::from_ref(entry)
        } else {
            self.index_diff(entry)? == *shown
        };
        anyhow::ensure!(
            index_matches && {
                let (old, new) = self.changed_texts(entry)?;
                old.as_deref() == shown_old && new.as_deref() == shown_new
            },
            "The file, HEAD or index changed. Review the refreshed diff and try again."
        );
        match staging {
            Staging::Staged => self.unstage_from(entry, change, shown),
            Staging::Partly | Staging::Unstaged => self.stage_from(entry, change, shown),
        }
    }

    /// Stages the unstaged hunks within `change` (`git apply --cached`); an
    /// untracked file is added whole, as its one change is the file.
    pub fn stage_hunk(&self, entry: &StatusEntry, change: &Change) -> Result<()> {
        self.stage_from(entry, change, &self.index_diff(entry)?)
    }

    fn stage_from(&self, entry: &StatusEntry, change: &Change, diff: &IndexDiff) -> Result<()> {
        if diff.untracked {
            return self.stage(std::slice::from_ref(&entry.path));
        }
        let (Some(patch), keep) = (&diff.unstaged, diff.unstaged_in(&change.new)) else {
            return Ok(());
        };
        self.apply_hunks(entry, patch, &keep, &["--cached"])
    }

    /// Takes the staged hunks within `change` out of the index (`git apply
    /// --cached --reverse`); the work tree keeps them.
    pub fn unstage_hunk(&self, entry: &StatusEntry, change: &Change) -> Result<()> {
        self.unstage_from(entry, change, &self.index_diff(entry)?)
    }

    fn unstage_from(&self, entry: &StatusEntry, change: &Change, diff: &IndexDiff) -> Result<()> {
        let (Some(patch), keep) = (&diff.staged, diff.staged_in(&change.old)) else {
            return Ok(());
        };
        self.apply_hunks(entry, patch, &keep, &["--cached", "--reverse"])
    }

    /// Puts HEAD's rows back for `change`, in the index and the work tree:
    /// its staged part is unstaged, then the whole is reversed on disk. A
    /// new file is one change, so it is reverted whole ([`Repo::revert`]).
    pub fn revert_hunk(&self, entry: &StatusEntry, change: &Change) -> Result<()> {
        if matches!(entry.status, Status::Untracked | Status::Added) {
            return self.revert(entry);
        }
        self.unstage_hunk(entry, change)?;
        let diff = self.index_diff(entry)?;
        let (Some(patch), keep) = (&diff.unstaged, diff.unstaged_in(&change.new)) else {
            return Ok(());
        };
        self.apply_hunks(entry, patch, &keep, &["--reverse"])
    }

    fn apply_hunks(
        &self,
        entry: &StatusEntry,
        patch: &FilePatch,
        keep: &[usize],
        flags: &[&str],
    ) -> Result<()> {
        if keep.is_empty() {
            return Ok(());
        }
        let bytes = patch.subset_for_apply(
            keep,
            &self.relative(&entry.path),
            flags.contains(&"--reverse"),
        );
        let mut args = vec!["apply", "--unidiff-zero", "--whitespace=nowarn"];
        args.extend_from_slice(flags);
        args.push("-");
        git_stdin(&self.root, &args, &bytes)
    }
}

// ---- line diffs, for the Changed Files tab -----------------------------------------

/// One row of a line diff: both texts keep the line, or one side alone has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    /// The old row and the new row that match.
    Keep(usize, usize),
    /// A row only the old text has.
    Remove(usize),
    /// A row only the new text has.
    Add(usize),
}

/// Past this many edits the two texts count as wholly replaced.
const MAX_EDITS: usize = 1000;

/// A line diff of `old` against `new` (Myers' O(ND) algorithm, the edit
/// script git itself prints), in row order.
pub fn diff_lines<T: PartialEq>(old: &[T], new: &[T]) -> Vec<LineOp> {
    let n = old.len() as isize;
    let m = new.len() as isize;
    let max = (n + m) as usize;
    if max == 0 {
        return Vec::new();
    }
    // k runs -d..=d with d ≤ max; one spare slot each side keeps k ± 1 in range.
    let offset = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    // For each round d, the frontier before it over k in -d-1..=d+1.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut reached = None;
    'rounds: for d in 0..=max.min(MAX_EDITS) {
        let d = d as isize;
        let lo = (offset - d - 1) as usize;
        let hi = (offset + d + 1) as usize;
        trace.push(v[lo..=hi].to_vec());
        let mut k = -d;
        while k <= d {
            let idx = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                reached = Some(d);
                break 'rounds;
            }
            k += 2;
        }
    }
    let Some(last) = reached else {
        let mut ops: Vec<LineOp> = (0..old.len()).map(LineOp::Remove).collect();
        ops.extend((0..new.len()).map(LineOp::Add));
        return ops;
    };
    let mut ops = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=last).rev() {
        let v = &trace[d as usize];
        let at = |k: isize| v[(k + d + 1) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let (prev_x, prev_y) = if d == 0 {
            (0, 0)
        } else {
            let px = at(prev_k);
            (px, px - prev_k)
        };
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            ops.push(LineOp::Keep(x as usize, y as usize));
        }
        if d > 0 {
            if x == prev_x {
                ops.push(LineOp::Add(prev_y as usize));
            } else {
                ops.push(LineOp::Remove(prev_x as usize));
            }
            x = prev_x;
            y = prev_y;
        }
    }
    ops.reverse();
    ops
}

// ---- dates, as Fleet prints them ---------------------------------------------------

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `+0100` → seconds east of UTC.
fn tz_seconds(tz: &str) -> i64 {
    let (sign, digits) = match tz.chars().next() {
        Some('-') => (-1, &tz[1..]),
        Some('+') => (1, &tz[1..]),
        _ => (1, tz),
    };
    let hours: i64 = digits.get(..2).and_then(|h| h.parse().ok()).unwrap_or(0);
    let minutes: i64 = digits.get(2..4).and_then(|m| m.parse().ok()).unwrap_or(0);
    sign * (hours * 3600 + minutes * 60)
}

/// A unix time in the author's zone as the blame column shows it: `Dec 31, 2025`.
pub fn format_day(unix: i64, tz: &str) -> String {
    let local = unix + tz_seconds(tz);
    let (y, m, d) = civil_from_days(local.div_euclid(86_400));
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
}

/// An ISO 8601 date (`%aI`) as the commit rows show it: `18:00 Dec 31, 2025`.
pub fn format_iso(iso: &str) -> String {
    let (date, rest) = iso.split_once('T').unwrap_or((iso, ""));
    let mut parts = date.split('-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return iso.to_string();
    };
    let month = m
        .parse::<usize>()
        .ok()
        .and_then(|m| MONTHS.get(m.wrapping_sub(1)))
        .copied()
        .unwrap_or(m);
    let day = d.trim_start_matches('0');
    let time = rest.get(..5).unwrap_or("");
    if time.is_empty() {
        format!("{month} {day}, {y}")
    } else {
        format!("{time} {month} {day}, {y}")
    }
}

/// Parses `git rev-list --left-right --count HEAD...@{upstream}`: `ahead\tbehind`.
pub fn parse_ahead_behind(out: &str) -> Option<AheadBehind> {
    let mut parts = out.split_whitespace();
    let ahead = parts.next()?.parse().ok()?;
    let behind = parts.next()?.parse().ok()?;
    Some(AheadBehind { ahead, behind })
}

/// Parses `git log` printed with [`LOG_FIELDS`]: seven NUL-ended fields per
/// commit, the last the parents separated by spaces.
pub fn parse_log(out: &str) -> Vec<Commit> {
    parse_history(out, None).commits
}

fn parse_history(out: &str, root: Option<&Path>) -> CommitLog {
    let mut fields = out.strip_prefix('\0').unwrap_or(out).split('\0');
    let mut log = CommitLog::default();
    while let [Some(id), Some(short_id), Some(author), Some(date), Some(summary), Some(body), Some(parents)] =
        std::array::from_fn(|_| fields.next())
    {
        let id = id.trim_start_matches('\n');
        if id.is_empty() {
            break;
        }
        if let Some(root) = root {
            let mut paths = fields.by_ref().take_while(|p| !p.is_empty());
            if let Some(path) = paths.next().and_then(|p| p.strip_prefix('\n')) {
                log.matched_paths.insert(id.to_owned(), root.join(path));
            }
            paths.for_each(drop);
        }
        log.commits.push(Commit {
            id: id.to_string(),
            short_id: short_id.to_string(),
            author: author.to_string(),
            date: date.to_string(),
            summary: summary.to_string(),
            body: body.trim_end_matches(['\r', '\n']).to_string(),
            parents: parents.split_whitespace().map(str::to_string).collect(),
        });
    }
    log
}

/// Parses `git blame --line-porcelain`: a header line `<sha> <orig> <final>
/// [<count>]`, then `key value` lines, then the line itself after a tab.
pub fn parse_blame(out: &str) -> Vec<BlameLine> {
    let mut lines = Vec::new();
    let mut current: Option<BlameLine> = None;
    for line in out.lines() {
        if let Some(text) = line.strip_prefix('\t') {
            let _ = text;
            if let Some(entry) = current.take() {
                lines.push(entry);
            }
            continue;
        }
        match &mut current {
            None => {
                let sha = line.split(' ').next().unwrap_or("");
                if sha.len() < 7 {
                    continue;
                }
                current = Some(BlameLine {
                    short_id: sha[..7].to_string(),
                    author: String::new(),
                    date: String::new(),
                    tz: "+0000".to_string(),
                    summary: String::new(),
                    uncommitted: sha.bytes().all(|b| b == b'0'),
                    time: 0,
                });
            }
            Some(entry) => {
                if let Some(v) = line.strip_prefix("author ") {
                    entry.author = v.to_string();
                } else if let Some(v) = line.strip_prefix("author-time ") {
                    entry.date = v.to_string();
                    entry.time = v.trim().parse().unwrap_or(0);
                } else if let Some(v) = line.strip_prefix("author-tz ") {
                    entry.tz = v.to_string();
                } else if let Some(v) = line.strip_prefix("summary ") {
                    entry.summary = v.to_string();
                }
            }
        }
    }
    lines
}

/// Parses `git status --porcelain=v1 -z`: `XY path\0`, and for a rename or
/// copy `XY new\0old\0`.
pub fn parse_status(out: &[u8], root: &Path) -> HashMap<PathBuf, Status> {
    parse_status_entries(out, root)
        .into_iter()
        .map(|e| (e.path, e.status))
        .collect()
}

/// The same, keeping the index column and a rename's old path.
pub fn parse_status_entries(out: &[u8], root: &Path) -> Vec<StatusEntry> {
    let mut entries: Vec<StatusEntry> = Vec::new();
    let mut candidates = HashMap::<&[u8], usize>::new();
    let mut fields = out.split(|&b| b == 0);
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        let (x, y) = (entry[0], entry[1]);
        let path = String::from_utf8_lossy(&entry[3..]).to_string();
        let old_path = if matches!(x, b'R' | b'C') {
            fields
                .next()
                .filter(|_| x == b'R')
                .map(|old| root.join(String::from_utf8_lossy(old).to_string()))
        } else {
            None
        };
        if let Some(status) = Status::from_xy(x, y) {
            // Staged: the index column holds a change (not `?` or `!`).
            // An unmerged path has none staged: its columns say what each
            // side did, and the index holds its stages until it is resolved.
            let conflict = status == Status::Conflict;
            let staged = !conflict && !matches!(x, b' ' | b'?' | b'!');
            // The work tree column likewise (`?` is an untracked file).
            let unstaged = conflict || !matches!(y, b' ' | b'!');
            // After `git rm --cached` Git lists the deletion and the
            // replacement separately, often with other paths in between.
            if matches!((x, y), (b'D', b' ') | (b'?', b'?') | (b'!', b'!')) {
                let i = *candidates.entry(&entry[3..]).or_insert(entries.len());
                if let Some(previous) = entries.get_mut(i) {
                    if previous.staged != staged {
                        previous.status = Status::Recreated;
                        previous.staged = true;
                        previous.unstaged = true;
                    }
                    continue;
                }
            }
            entries.push(StatusEntry {
                path: root.join(path),
                status,
                staged,
                unstaged,
                old_path,
            });
        }
    }
    entries
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexAction {
    Stage,
    Unstage,
    CheckRevert,
}

fn parent_names(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

fn check_file_name(path: &str) -> Result<()> {
    anyhow::ensure!(
        !path.contains('\0')
            && !Path::new(path).is_absolute()
            && !path.split('/').any(|p| matches!(p, "" | "." | "..")),
        "Expected a repository file path, got '{}'",
        path
    );
    Ok(())
}

// Leave room for git's executable, options and quoting within the Windows
// command line limit of 32,767 UTF-16 units. UTF-8 bounds the name lengths.
fn paths_fit_args<'a>(paths: impl Iterator<Item = &'a str>) -> bool {
    paths.map(|path| path.len() + 1).sum::<usize>() <= 16 * 1024
}

impl Repo {
    /// Every changed file with its index state, for the Git tool.
    pub fn status_entries(&self) -> Result<Vec<StatusEntry>> {
        let out = git(
            &self.root,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        )?;
        Ok(parse_status_entries(&out, &self.root))
    }

    /// A file or group's checkbox stages the rest, or resets every path
    /// already staged. Unchecking a rename must undo the deletion as well.
    pub fn toggle_staging(&self, entries: &[&StatusEntry]) -> Result<()> {
        self.set_staging(entries, !entries.iter().all(|e| e.fully_staged()))
    }

    /// The file menu offers both Add and Unstage on a partially staged
    /// row. Keep both paths of a rename under the same checks as a toggle.
    pub fn set_staging(&self, entries: &[&StatusEntry], staged: bool) -> Result<()> {
        anyhow::ensure!(
            entries.iter().all(|e| e.status != Status::Conflict),
            "Mark conflicts resolved before staging"
        );
        let action = if staged {
            IndexAction::Stage
        } else {
            IndexAction::Unstage
        };
        self.apply_index_action(entries, action)
    }

    fn apply_index_action(&self, entries: &[&StatusEntry], action: IndexAction) -> Result<()> {
        let paths: Vec<_> = entries.iter().map(|e| self.relative(&e.path)).collect();
        let old: Vec<_> = entries
            .iter()
            .filter(|e| action != IndexAction::Stage && e.status == Status::Renamed)
            .filter_map(|e| e.old_path.as_ref())
            .map(|p| self.relative(p))
            .collect();
        self.apply_index_paths(&paths, &old, action)
    }

    /// `git add` on the paths (the Git tool's checkboxes).
    pub fn stage(&self, paths: &[PathBuf]) -> Result<()> {
        let rels: Vec<_> = paths.iter().map(|p| self.relative(p)).collect();
        self.apply_index_paths(&rels, &[], IndexAction::Stage)
    }

    /// `git reset` on the paths.
    pub fn unstage(&self, paths: &[PathBuf]) -> Result<()> {
        let rels: Vec<_> = paths.iter().map(|p| self.relative(p)).collect();
        self.apply_index_paths(&rels, &[], IndexAction::Unstage)
    }

    // Include each top-level path once. Limiting Git to a/b alone would
    // hide an index entry named a that adding or restoring a/b can evict.
    fn index_candidates(&self, selected: &HashSet<&str>, action: IndexAction) -> Result<Vec<u8>> {
        let roots: HashSet<_> = selected
            .iter()
            .map(|&p| p.split_once('/').map_or(p, |(root, _)| root))
            .collect();
        let mut query = match action {
            IndexAction::Stage => {
                let mut args = vec![LITERAL, "ls-files", "-z", "--cached"];
                if selected.iter().any(|p| self.root.join(p).is_dir()) {
                    args.extend(["--others", "--exclude-standard"]);
                }
                args
            }
            IndexAction::Unstage | IndexAction::CheckRevert => vec![
                LITERAL,
                "diff",
                "--cached",
                "--no-renames",
                "--ignore-submodules=none",
                "--ita-visible-in-index",
                "--name-status",
                "-z",
            ],
        };
        query.push("--");
        // ls-files and diff have no --pathspec-from-file. The roots only
        // narrow the scan. The same selection checks apply to a full scan.
        if paths_fit_args(roots.iter().copied()) {
            query.extend(roots);
        }
        git(&self.root, &query)
    }

    fn apply_index_paths(
        &self,
        paths: &[String],
        old: &[String],
        action: IndexAction,
    ) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.check_index_paths(paths, old, action)?;
        let mut args = match action {
            IndexAction::Stage => vec![LITERAL, "add"],
            IndexAction::Unstage => vec![LITERAL, "reset", "--quiet"],
            IndexAction::CheckRevert => return Ok(()),
        };
        let names = paths.iter().chain(old).map(String::as_str);
        if paths_fit_args(names.clone()) {
            args.push("--");
            args.extend(names);
            return git(&self.root, &args).map(|_| ());
        }
        // Keep the whole selection in one index transaction, including
        // both sides of a rename. Quoted names and newlines are literal.
        args.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        let mut input = Vec::new();
        for name in names {
            input.extend_from_slice(name.as_bytes());
            input.push(0);
        }
        git_stdin(&self.root, &args, &input)
    }

    // Even literal pathspecs recurse into directories. Check the entire
    // selection, including both sides of renames, before writing the index.
    fn check_index_paths(
        &self,
        paths: &[String],
        old: &[String],
        action: IndexAction,
    ) -> Result<()> {
        let selected: HashSet<_> = paths.iter().chain(old).map(String::as_str).collect();
        for path in &selected {
            check_file_name(path)?;
        }
        let parents: HashSet<_> = selected.iter().flat_map(|p| parent_names(p)).collect();
        let out = self.index_candidates(&selected, action)?;
        let mut fields = std::str::from_utf8(&out)?.split_terminator('\0');
        let mut sources: HashSet<_> = old.iter().map(String::as_str).collect();
        while let Some(field) = fields.next() {
            let (path, deleted) = match action {
                IndexAction::Stage => (field, false),
                IndexAction::Unstage | IndexAction::CheckRevert => {
                    (fields.next().context("Missing Git path")?, field == "D")
                }
            };
            if deleted {
                sources.remove(path);
            }
            if selected.contains(path) {
                if deleted && action == IndexAction::CheckRevert {
                    self.check_revert_path(&self.root.join(path), true)?;
                }
                continue;
            }
            anyhow::ensure!(
                (deleted || !parents.contains(path))
                    && !parent_names(path).any(|p| selected.contains(p)),
                "This would also change '{}'. Review and select both paths.",
                path
            );
        }
        if let Some(path) = sources.iter().next() {
            anyhow::bail!("Rename source '{}' changed. Refresh the file list.", path);
        }
        Ok(())
    }

    /// `git commit -m` with what the index holds.
    pub fn commit(&self, message: &str) -> Result<()> {
        git(&self.root, &["commit", "--quiet", "-m", message]).map(|_| ())
    }

    pub fn amend_at(&self, branch: &str, id: &str, message: &str) -> Result<()> {
        anyhow::ensure!(
            self.branch().as_deref() == Some(branch) && self.head_id().as_deref() == Some(id),
            "HEAD changed. Turn Amend Commit off and review the current commit."
        );
        self.commit_amend(message)
    }

    /// The Git tool's "Amend Commit": `git commit --amend` with what the
    /// index holds and `message` in place of the last commit's.
    pub fn commit_amend(&self, message: &str) -> Result<()> {
        git(
            &self.root,
            &[
                "commit",
                "--quiet",
                "--amend",
                "--allow-empty",
                "-m",
                message,
            ],
        )
        .map(|_| ())
    }

    /// The files the last commit changed, for the Git tool's "Changes from
    /// HEAD" while "Amend Commit" is on (`git diff-tree`, renames found).
    pub fn head_changes(&self) -> Result<Vec<StatusEntry>> {
        Ok(self.commit_diff("HEAD")?.entries)
    }

    /// The last commit's whole message (what "Amend Commit" puts in the
    /// commit field), without its trailing newlines; None before the first.
    pub fn last_commit_message(&self) -> Option<String> {
        let out = git(&self.root, &["log", "-1", "--format=%B"]).ok()?;
        Some(String::from_utf8_lossy(&out).trim_end().to_string())
    }

    /// How many commits HEAD has (the "unsynced" count without an upstream).
    pub fn commit_count(&self) -> usize {
        git(&self.root, &["rev-list", "--count", "HEAD"])
            .ok()
            .and_then(|o| String::from_utf8_lossy(&o).trim().parse().ok())
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_keeps_the_callers_spelling() {
        // A mapped drive: git prints the UNC path, the workspace is `Z:`.
        let dir = Path::new(if cfg!(windows) {
            "Z:\\repos\\weep"
        } else {
            "/mnt/z/repos/weep"
        });
        assert_eq!(root_spelled_like(dir, "//server/share/repos/weep", ""), dir);
        let sub = dir.join("crates").join("weep");
        assert_eq!(
            root_spelled_like(&sub, "//server/share/repos/weep", "crates/weep/"),
            dir
        );
        // Components that do not line up fall back to git's answer.
        assert_eq!(
            root_spelled_like(dir, "//server/share/elsewhere", ""),
            PathBuf::from("//server/share/elsewhere")
        );
        assert_eq!(
            root_spelled_like(dir, "//server/share/repos/weep", "deeper/than/dir/"),
            PathBuf::from("//server/share/repos/weep")
        );
    }

    #[test]
    fn parses_porcelain_entries() {
        let out = b" M README.md\0A  src/added.rs\0R  src/renamed.rs\0src/old.rs\0?? notes.txt\0UU both.rs\0D  gone.rs\0";
        let root = Path::new("/w");
        let s = parse_status(out, root);
        assert_eq!(s[&root.join("README.md")], Status::Modified);
        assert_eq!(s[&root.join("src/added.rs")], Status::Added);
        assert_eq!(s[&root.join("src/renamed.rs")], Status::Renamed);
        assert!(!s.contains_key(&root.join("src/old.rs")));
        assert_eq!(s[&root.join("notes.txt")], Status::Untracked);
        assert_eq!(s[&root.join("both.rs")], Status::Conflict);
        assert_eq!(s[&root.join("gone.rs")], Status::Deleted);
        assert_eq!(s.len(), 6);
        let entries = parse_status_entries(out, root);
        let readme = entries
            .iter()
            .find(|e| e.path == root.join("README.md"))
            .unwrap();
        assert!(!readme.staged);
        let added = entries
            .iter()
            .find(|e| e.path == root.join("src/added.rs"))
            .unwrap();
        assert!(added.staged);
        let renamed = entries
            .iter()
            .find(|e| e.path == root.join("src/renamed.rs"))
            .unwrap();
        assert_eq!(renamed.old_path, Some(root.join("src/old.rs")));
        assert!(
            !entries
                .iter()
                .find(|e| e.path == root.join("notes.txt"))
                .unwrap()
                .staged
        );
    }

    #[test]
    fn a_recreated_path_is_paired_by_name_in_either_order() {
        let entries = parse_status_entries(
            b"D  a\0?? b\0 M other\0D  b\0?? a\0D  missing\0?? new\0",
            Path::new("/w"),
        );
        assert_eq!(entries.len(), 5);
        assert_eq!(entries[0].status, Status::Recreated);
        assert_eq!(entries[1].status, Status::Recreated);
        assert_eq!(entries[2].status, Status::Modified);
        assert_eq!(entries[3].status, Status::Deleted);
        assert_eq!(entries[4].status, Status::Untracked);
    }

    #[test]
    fn a_file_half_staged_is_neither_checked_nor_empty() {
        // A single hunk staged, then the rest; an untracked file; a file
        // staged whole; one with nothing staged.
        let out = b"MM part.txt\0?? new.txt\0M  all.txt\0 M none.txt\0AM added.txt\0";
        let root = Path::new("/w");
        let entries = parse_status_entries(out, root);
        let of = |name: &str| {
            let e = entries.iter().find(|e| e.path == root.join(name)).unwrap();
            (e.staged, e.unstaged, e.fully_staged())
        };
        assert_eq!(of("part.txt"), (true, true, false));
        assert_eq!(of("added.txt"), (true, true, false));
        assert_eq!(of("new.txt"), (false, true, false));
        assert_eq!(of("all.txt"), (true, false, true));
        assert_eq!(of("none.txt"), (false, true, false));
    }

    #[test]
    fn folds_the_columns() {
        assert_eq!(Status::from_xy(b'M', b' '), Some(Status::Modified));
        assert_eq!(Status::from_xy(b' ', b'T'), Some(Status::Modified));
        assert_eq!(Status::from_xy(b'A', b'M'), Some(Status::Added));
        assert_eq!(Status::from_xy(b' ', b'D'), Some(Status::Deleted));
        assert_eq!(Status::from_xy(b'!', b'!'), Some(Status::Ignored));
        assert_eq!(Status::from_xy(b' ', b' '), None);
    }

    #[test]
    fn parses_hunk_headers() {
        let diff = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+b\n@@ -3,0 +4,2 @@\n+x\n+y\n@@ -8,2 +10,0 @@\n-p\n-q\n@@ -12,3 +12,4 @@\n";
        let hunks = parse_hunks(diff);
        assert_eq!(
            hunks,
            vec![
                Hunk {
                    row: 0,
                    rows: 1,
                    kind: HunkKind::Modified,
                    old: vec!["a".to_string()],
                },
                Hunk {
                    row: 3,
                    rows: 2,
                    kind: HunkKind::Added,
                    old: vec![],
                },
                Hunk {
                    row: 10,
                    rows: 0,
                    kind: HunkKind::Deleted,
                    old: vec!["p".to_string(), "q".to_string()],
                },
                Hunk {
                    row: 11,
                    rows: 4,
                    kind: HunkKind::Modified,
                    old: vec![],
                },
            ]
        );
        assert!(parse_hunks("").is_empty());
    }

    #[test]
    fn line_hunks_keep_removed_lines_that_look_like_headers() {
        let diff = "diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,3 +1 @@\n--- a/f\r\n----\r\n-\r\n+x\n\
                    diff --git a/g b/g\n--- a/g\n+++ b/g\n@@ -1 +1 @@\n-old\r\n\\ No newline at end of file\n+new\n";
        let hunks = parse_hunks(diff);
        assert_eq!(hunks[0].old, ["-- a/f", "---", ""]);
        assert_eq!(hunks[1].old, ["old\r"]);
    }

    #[test]
    fn line_hunks_count_a_missing_final_newline_as_a_change() {
        for (old, new, removed, added) in [
            ("a", "a\n", vec!["a"], 1),
            ("a\r\n", "a", vec!["a"], 1),
            ("a", "a\nb", vec!["a"], 2),
            ("a\nb", "a", vec!["a", "b"], 1),
        ] {
            let hunks = line_hunks(old, new);
            assert_eq!(hunks.len(), 1, "{old:?} -> {new:?}");
            let h = &hunks[0];
            assert_eq!((h.row, h.rows, h.kind), (0, added, HunkKind::Modified));
            assert_eq!(h.old, removed);
        }
    }

    #[test]
    fn line_hunks_are_the_diffs_own() {
        // The same changes as `parses_hunk_headers`' first three: a line
        // changed, two added, two removed.
        let old = "a\n2\n3\n4\n5\n6\n7\np\nq\n10\n";
        let new = "b\n2\n3\nx\ny\n4\n5\n6\n7\n10\n";
        let hunks = line_hunks(old, new);
        assert_eq!(
            hunks,
            vec![
                Hunk {
                    row: 0,
                    rows: 1,
                    kind: HunkKind::Modified,
                    old: vec!["a".to_string()],
                },
                Hunk {
                    row: 3,
                    rows: 2,
                    kind: HunkKind::Added,
                    old: vec![],
                },
                Hunk {
                    row: 9,
                    rows: 0,
                    kind: HunkKind::Deleted,
                    old: vec!["p".to_string(), "q".to_string()],
                },
            ]
        );
        // The same text is no change, whatever its line ends; lines taken
        // from the end sit after the last one.
        assert!(line_hunks("a\r\nb\r\n", "a\nb\n").is_empty());
        assert!(line_hunks("", "").is_empty());
        let cut = line_hunks("a\nb\n", "a\n");
        assert_eq!(
            (cut[0].row, cut[0].rows, cut[0].kind),
            (1, 0, HunkKind::Deleted)
        );
        // An empty line added in the middle is one added row.
        let added = line_hunks("a\nb\n", "a\n\nb\n");
        assert_eq!(
            (added[0].row, added[0].rows, added[0].kind),
            (1, 1, HunkKind::Added)
        );
    }

    #[test]
    fn rows_from_hunks() {
        let hunks = vec![
            Hunk {
                row: 1,
                rows: 1,
                kind: HunkKind::Modified,
                old: vec!["b".to_string()],
            },
            Hunk {
                row: 3,
                rows: 0,
                kind: HunkKind::Deleted,
                old: vec!["d".to_string()],
            },
            Hunk {
                row: 3,
                rows: 2,
                kind: HunkKind::Added,
                old: vec![],
            },
        ];
        // old: a b c d e; new: a x c y z e
        assert_eq!(
            ops_from_hunks(&hunks, 5, 6),
            Some(vec![
                LineOp::Keep(0, 0),
                LineOp::Remove(1),
                LineOp::Add(1),
                LineOp::Keep(2, 2),
                LineOp::Remove(3),
                LineOp::Add(3),
                LineOp::Add(4),
                LineOp::Keep(4, 5),
            ])
        );
        assert_eq!(ops_from_hunks(&hunks, 4, 6), None, "the old text is short");
        assert_eq!(
            ops_from_hunks(&[], 2, 2),
            Some(vec![LineOp::Keep(0, 0), LineOp::Keep(1, 1)])
        );
    }

    #[test]
    fn file_history_reveals_the_name_at_each_revision() {
        let Some(t) = TestRepo::new(&[("a", "unrelated"), ("src/old", "keep me")]) else {
            return;
        };
        t.git(&["mv", "src/old", "src/new name"]);
        t.write("a", "also changed");
        t.git(&["commit", "-qam", "move", "-m", "details\n\nmore"]);
        t.write("src/new name", "changed");
        t.git(&["commit", "-qam", "edit"]);
        let old = t.repo.root.join("src/old");
        let new = t.repo.root.join("src/new name");
        let page = t.repo.commit_log(None, Some(&new), 10).unwrap();
        let log = page.commits;
        assert_eq!(log.len(), 3);
        assert_eq!(log[1].body, "details\n\nmore");
        assert!(log[2].parents.is_empty());
        for (c, path) in log.iter().zip([&new, &new, &old]) {
            assert_eq!(page.matched_paths.get(&c.id), Some(path));
            let diff = t.repo.commit_diff(&c.id).unwrap();
            assert!(diff.entries.iter().any(|e| e.path == *path));
        }
    }

    #[test]
    fn file_history_follows_a_staged_rename_only_in_this_checkout() {
        let Some(t) = TestRepo::new(&[("src/first.js", "fruit"), ("test/index.js", "test")]) else {
            return;
        };
        t.git(&["mv", "src/first.js", "src/index.js"]);
        t.git(&["commit", "-qm", "move"]);
        t.write("src/index.js", "apples");
        t.git(&["commit", "-qam", "edit"]);
        t.git(&["branch", "other"]);
        t.git(&["mv", "test/index.js", "test/new name.js"]);
        t.git(&["mv", "src/index.js", "src/new name.js"]);
        t.write("src/new name.js", "pears");
        t.write("src/index.js", "unrelated");

        let path = t.repo.root.join("src/new name.js");
        let log = t.repo.commit_log(None, Some(&path), 10).unwrap();
        assert_eq!(log.commits.len(), 3);
        let old = t.repo.index_path_at_head(&path).unwrap();
        let id = t.repo.head_id().unwrap();
        assert_eq!(t.repo.compare_file_text(&id, &old).unwrap().1, "apples");
        for (c, name) in log
            .commits
            .iter()
            .zip(["src/index.js", "src/index.js", "src/first.js"])
        {
            assert_eq!(log.matched_paths[&c.id], t.repo.root.join(name));
        }
        assert_eq!(
            t.repo
                .history(Some(Path::new("src/new name.js")), 1)
                .unwrap(),
            log.commits[..1]
        );
        assert!(t
            .repo
            .history_of(Some("refs/heads/other"), Some(&path), 10)
            .unwrap()
            .is_empty());
        assert_eq!(t.index("src/new name.js"), "apples");
        assert_eq!(t.read("src/new name.js"), "pears");
    }

    #[test]
    fn directory_history_keeps_records_separate_and_excludes_similar_names() {
        let Some(t) = TestRepo::new(&[("src/a", "a"), ("src/b", "b"), ("src.txt", "c")]) else {
            return;
        };
        t.write("src/a", "one");
        t.write("src/b", "two");
        t.git(&["commit", "-qam", "both"]);
        t.write("src.txt", "only me");
        t.git(&["commit", "-qam", "outside"]);
        let history = |name| {
            t.repo
                .commit_log(None, Some(&t.repo.root.join(name)), 10)
                .unwrap()
        };
        let dir = history("src");
        let file = history("src.txt");
        assert_eq!(dir.commits.len(), 2);
        assert_eq!(dir.commits[0].summary, "both");
        assert_eq!(file.commits.len(), 2);
        assert_eq!(file.commits[0].summary, "outside");
        assert_eq!(dir.commits[1], file.commits[1]);
        let id = &dir.commits[1].id;
        assert_eq!(dir.matched_paths[id], t.repo.root.join("src/a"));
        assert_eq!(file.matched_paths[id], t.repo.root.join("src.txt"));
        assert_eq!(history("").commits, t.repo.history(None, 10).unwrap());
    }

    #[test]
    fn history_reads_the_chosen_branch_even_with_a_shadowing_tag() {
        let Some(t) = TestRepo::new(&[("a", "root")]) else {
            return;
        };
        let root = t.repo.head_id().unwrap();
        t.git(&["update-ref", "refs/remotes/origin/topic", "HEAD"]);
        t.git(&["tag", "origin/topic"]);
        t.write("a", "local");
        t.git(&["commit", "-qam", "local"]);
        let local = t.repo.head_id().unwrap();
        t.git(&["branch", "origin/topic"]);
        let refs = t.repo.history_refs().unwrap();
        let goto = t.repo.ref_rows().unwrap();
        for remote in [false, true] {
            let name = "origin/topic";
            let from_chip = refs
                .iter()
                .find(|r| r.name == name && r.remote == remote)
                .unwrap()
                .history_ref();
            let from_goto = goto
                .iter()
                .find(|r| r.name == name && r.remote == remote)
                .unwrap()
                .history_ref();
            assert_eq!(from_chip, from_goto);
            let log = t
                .repo
                .history_of(Some(&from_chip), Some(Path::new("a")), 1)
                .unwrap();
            assert_eq!(&log[0].id, if remote { &root } else { &local });
        }
    }

    #[test]
    fn merge_history_keeps_both_parents_and_the_file_on_its_branch() {
        let Some(t) = TestRepo::new(&[("a", "one"), ("b", "two")]) else {
            return;
        };
        t.git(&["checkout", "-qb", "side"]);
        t.write("b", "three");
        t.git(&["commit", "-qam", "side change"]);
        let side = t.repo.head_id().unwrap();
        t.git(&["checkout", "-q", "trunk"]);
        t.write("a", "four");
        t.git(&["commit", "-qam", "trunk change"]);
        let trunk = t.repo.head_id().unwrap();
        t.git(&["merge", "-q", "--no-ff", "-m", "merge", "side"]);
        let log = t.repo.history(None, 10).unwrap();
        assert_eq!(log[0].parents, [trunk, side.clone()]);
        let path = t.repo.root.join("b");
        let page = t.repo.commit_log(None, Some(&path), 10).unwrap();
        let log = page.commits;
        assert_eq!(page.matched_paths.get(&side), Some(&path));
        assert!(log.last().unwrap().parents.is_empty());
    }

    #[test]
    fn parses_log_and_blame() {
        let log = "abc123def\x00abc123d\x00Ada\x002026-11-02T10:00:00+01:00\x00First\x00Details\n\nMore\n\x000f0f0f0f0 1234abcd\x00\n0f0f0f0f0\x000f0f0f0\x00Bo\x002026-11-01T09:00:00+01:00\x00Second line\x00\x00\x00\n";
        let commits = parse_log(log);
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].short_id, "abc123d");
        assert_eq!(commits[0].author, "Ada");
        assert_eq!(commits[0].body, "Details\n\nMore");
        assert!(commits[1].body.is_empty());
        assert_eq!(commits[1].summary, "Second line");
        assert_eq!(commits[0].parents, ["0f0f0f0f0", "1234abcd"], "a merge");
        assert!(commits[1].parents.is_empty(), "a root");
        assert!(parse_log("").is_empty());

        let blame = "abc123def4567890 1 1 1\nauthor Ada\nauthor-mail <a>\nauthor-time 1762074000\nauthor-tz +0100\nsummary First\nfilename f\n\tline one\n0000000000000000000000000000000000000000 2 2 1\nauthor Not Committed Yet\nauthor-time 1762074001\nsummary Version of f from f\nfilename f\n\tline two\n";
        let lines = parse_blame(blame);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].short_id, "abc123d");
        assert_eq!(lines[0].author, "Ada");
        assert_eq!(lines[0].date, "1762074000");
        assert_eq!(lines[0].tz, "+0100");
        assert_eq!(lines[0].summary, "First");
        assert!(!lines[0].uncommitted);
        assert_eq!(lines[0].time, 1_762_074_000);
        // Nov 2, 2025, seen a year later.
        let later = 1_762_074_000 + 400 * 86_400;
        assert_eq!(lines[0].date_label(later).as_deref(), Some("Nov 2, 2025"));
        assert!(lines[1].uncommitted);
        assert_eq!(lines[1].date_label(later), None);
    }

    #[test]
    fn formats_dates() {
        // 2025-12-31T18:00:00+01:00 is 17:00 UTC: 1767200400.
        assert_eq!(format_day(1_767_200_400, "+0100"), "Dec 31, 2025");
        assert_eq!(format_day(1_767_200_400, "+0000"), "Dec 31, 2025");
        // Just before midnight in Tokyo is the next day there.
        assert_eq!(format_day(1_767_200_400, "+0900"), "Jan 1, 2026");
        assert_eq!(format_day(0, "+0000"), "Jan 1, 1970");
        assert_eq!(format_day(-1, "+0000"), "Dec 31, 1969");
        assert_eq!(format_day(951_782_400, "+0000"), "Feb 29, 2000");
        assert_eq!(
            format_iso("2025-12-31T18:00:00+01:00"),
            "18:00 Dec 31, 2025"
        );
        assert_eq!(format_iso("2026-03-05"), "Mar 5, 2026");
        assert_eq!(format_iso("soon"), "soon");
    }

    #[test]
    fn diffs_lines() {
        let old = ["a", "b", "c", "d"];
        let new = ["a", "x", "c", "d", "e"];
        assert_eq!(
            diff_lines(&old, &new),
            vec![
                LineOp::Keep(0, 0),
                LineOp::Remove(1),
                LineOp::Add(1),
                LineOp::Keep(2, 2),
                LineOp::Keep(3, 3),
                LineOp::Add(4),
            ]
        );
        assert_eq!(diff_lines(&["a"], &["a"]), vec![LineOp::Keep(0, 0)]);
        assert_eq!(diff_lines::<&str>(&[], &[]), vec![]);
        assert_eq!(diff_lines(&[], &["a"]), vec![LineOp::Add(0)]);
        assert_eq!(diff_lines(&["a"], &[]), vec![LineOp::Remove(0)]);
        assert_eq!(
            diff_lines(&["a", "b"], &["b", "a"]),
            vec![LineOp::Remove(0), LineOp::Keep(1, 0), LineOp::Add(1)]
        );
        // Every op accounts for every row of both sides, in order.
        let old: Vec<String> = (0..300).map(|i| format!("l{}", i * 3 % 17)).collect();
        let new: Vec<String> = (0..320).map(|i| format!("l{}", i * 5 % 13)).collect();
        let ops = diff_lines(&old, &new);
        let (mut o, mut n) = (0, 0);
        for op in &ops {
            match *op {
                LineOp::Keep(a, b) => {
                    assert_eq!((a, b), (o, n));
                    assert_eq!(old[a], new[b]);
                    o += 1;
                    n += 1;
                }
                LineOp::Remove(a) => {
                    assert_eq!(a, o);
                    o += 1;
                }
                LineOp::Add(b) => {
                    assert_eq!(b, n);
                    n += 1;
                }
            }
        }
        assert_eq!((o, n), (old.len(), new.len()));
    }

    /// git's `-U0` output for a file with a space and an `é` in its name:
    /// two hunks, the second at the end with no final newline, and a CRLF line.
    const TWO_HUNKS: &[u8] = b"diff --git \"a/sp ace \\303\\251.txt\" \"b/sp ace \\303\\251.txt\"\nindex 422c2b7..36ef1ba 100644\n--- \"a/sp ace \\303\\251.txt\"\t\n+++ \"b/sp ace \\303\\251.txt\"\t\n@@ -2 +2 @@ a\n-b\r\n+B\r\n@@ -5,0 +6,2 @@ d\n+x\n+y\n@@ -9,2 +11 @@ g\n-h\n-i\n\\ No newline at end of file\n+I\n\\ No newline at end of file\n";

    #[test]
    fn reads_index_lines_with_git_prefixes_and_missing_terminators() {
        let patch = "diff --git a/x b/x\n@@ -5,4 +5 @@\n--- a/x\r\n-\r\n-\tгруша\r\n-last\r\n\\ No newline at end of file\n+different";
        let file = parse_patches(patch.as_bytes()).pop().unwrap();
        assert_eq!(
            file.hunks[0].removed_lines().unwrap(),
            ["-- a/x", "", "\tгруша", "last\r"]
        );
        let broken = parse_patches(b"diff --git a/x b/x\n@@ -1 +1 @@\n-\xff\n+new\n");
        assert!(broken[0].hunks[0].removed_lines().is_err());
    }

    #[test]
    fn parses_patches() {
        let files = parse_patches(TWO_HUNKS);
        assert_eq!(files.len(), 1);
        let file = &files[0];
        assert_eq!(file.header.len(), 4);
        assert!(!file.is_creation() && !file.is_deletion());
        assert_eq!(file.hunks.len(), 3);
        assert_eq!(
            (file.hunks[0].old_start, file.hunks[0].old_len),
            (2, 1),
            "a missing count is one"
        );
        assert_eq!(
            file.hunks[0].lines,
            vec![b"-b\r\n".to_vec(), b"+B\r\n".to_vec()]
        );
        assert_eq!(file.hunks[1].old_rows(), 5..5, "an insertion after row 5");
        assert_eq!(file.hunks[1].new_rows(), 5..7);
        assert_eq!(file.hunks[2].old_rows(), 8..10);
        assert_eq!(file.hunks[2].lines.len(), 5, "the markers stay in the body");

        let two = b"diff --git a/x b/x\nnew file mode 100644\nindex 0000000..8ba3a16\n--- /dev/null\n+++ b/x\n@@ -0,0 +1 @@\n+n\ndiff --git a/y b/y\ndeleted file mode 100644\nindex 8ba3a16..0000000\n--- a/y\n+++ /dev/null\n@@ -1 +0,0 @@\n-n\n";
        let files = parse_patches(two);
        assert_eq!(files.len(), 2);
        assert!(files[0].is_creation());
        assert_eq!(files[0].hunks[0].old_rows(), 0..0);
        assert!(files[1].is_deletion());
        assert_eq!(files[1].hunks[0].new_rows(), 0..0);
        assert!(parse_patches(b"").is_empty());
    }

    #[test]
    fn builds_a_patch_of_some_hunks() {
        let file = &parse_patches(TWO_HUNKS)[0];
        // Without the insertion before it, the last hunk's new side starts
        // two rows sooner.
        let patch = file.subset(&[0, 2], "sp ace é.txt");
        assert_eq!(
            String::from_utf8(patch).unwrap(),
            "diff --git \"a/sp ace \\303\\251.txt\" \"b/sp ace \\303\\251.txt\"\n\
             --- \"a/sp ace \\303\\251.txt\"\n\
             +++ \"b/sp ace \\303\\251.txt\"\n\
             @@ -2,1 +2,1 @@\n-b\r\n+B\r\n\
             @@ -9,2 +9,1 @@\n-h\n-i\n\\ No newline at end of file\n+I\n\\ No newline at end of file\n"
        );
        let patch = String::from_utf8(file.subset(&[1], "f")).unwrap();
        assert!(patch.ends_with("@@ -5,0 +6,2 @@\n+x\n+y\n"), "{patch}");
        // A deletion's new side is the row before, shifted the same way.
        let del = &parse_patches(
            b"diff --git a/f b/f\n--- a/f\n+++ b/f\n@@ -1,0 +2,3 @@\n+a\n+b\n+c\n@@ -4 +6,0 @@\n-d\n",
        )[0];
        let patch = String::from_utf8(del.subset(&[1], "f")).unwrap();
        assert!(patch.ends_with("@@ -4,1 +3,0 @@\n-d\n"), "{patch}");
        // A creation keeps git's header.
        let new = &parse_patches(
            b"diff --git a/x b/x\nnew file mode 100755\n--- /dev/null\n+++ b/x\n@@ -0,0 +1 @@\n+n",
        )[0];
        assert_eq!(
            String::from_utf8(new.subset(&[0], "x")).unwrap(),
            "diff --git a/x b/x\nnew file mode 100755\n--- /dev/null\n+++ b/x\n@@ -0,0 +1,1 @@\n+n\n"
        );
    }

    #[test]
    fn quotes_paths() {
        assert_eq!(quote_path("a/b c.rs"), "\"a/b c.rs\"");
        assert_eq!(quote_path("a/\"q\"\\\t"), "\"a/\\\"q\\\"\\\\\\t\"");
        assert_eq!(quote_path("é"), "\"\\303\\251\"");
    }

    #[test]
    fn finds_changes_and_their_staging() {
        // old: a b c d e; new: a x c y z e
        let ops = vec![
            LineOp::Keep(0, 0),
            LineOp::Remove(1),
            LineOp::Add(1),
            LineOp::Keep(2, 2),
            LineOp::Remove(3),
            LineOp::Add(3),
            LineOp::Add(4),
            LineOp::Keep(4, 5),
            LineOp::Add(6),
        ];
        let changes = changes_from_ops(&ops);
        assert_eq!(
            changes,
            vec![
                Change {
                    old: 1..2,
                    new: 1..2
                },
                Change {
                    old: 3..4,
                    new: 3..5
                },
                Change {
                    old: 5..5,
                    new: 6..7
                },
            ]
        );
        assert_eq!(
            changes_from_ops(&[LineOp::Keep(0, 0), LineOp::Remove(1)]),
            vec![Change {
                old: 1..2,
                new: 1..1
            }]
        );
        assert!(ranges_touch(&(1..3), &(2..4)));
        assert!(!ranges_touch(&(1..3), &(3..4)));
        assert!(ranges_touch(&(3..3), &(1..3)), "a place at the end");
        assert!(ranges_touch(&(1..3), &(1..1)), "a place at the start");
        assert!(!ranges_touch(&(4..4), &(1..3)));
        assert!(ranges_touch(&(2..2), &(2..2)));
        assert!(!ranges_touch(&(2..2), &(3..3)));

        let hunk = |old_start, old_len, new_start, new_len| PatchHunk {
            old_start,
            old_len,
            new_start,
            new_len,
            lines: Vec::new(),
        };
        let patch = |hunks| FilePatch {
            header: Vec::new(),
            hunks,
        };
        // HEAD→index changed row 2 (1-based); index→work tree rows 4–5 and 7.
        let diff = IndexDiff {
            staged: Some(patch(vec![hunk(2, 1, 2, 1)])),
            unstaged: Some(patch(vec![hunk(4, 1, 4, 2), hunk(5, 0, 7, 1)])),
            untracked: false,
        };
        assert_eq!(diff.staging(&changes[0]), Some(Staging::Staged));
        assert_eq!(diff.staging(&changes[1]), Some(Staging::Unstaged));
        assert_eq!(diff.unstaged_in(&changes[1].new), vec![0]);
        assert_eq!(diff.staging(&changes[2]), Some(Staging::Unstaged));
        let both = IndexDiff {
            staged: Some(patch(vec![hunk(4, 1, 4, 1)])),
            ..diff.clone()
        };
        assert_eq!(both.staging(&changes[1]), Some(Staging::Partly));
        assert_eq!(IndexDiff::default().staging(&changes[0]), None);
        let untracked = IndexDiff {
            untracked: true,
            ..IndexDiff::default()
        };
        assert_eq!(untracked.staging(&changes[0]), Some(Staging::Unstaged));
    }

    #[test]
    fn checkbox_matches_patch_selection_at_empty_and_touching_boundaries() {
        let patch = parse_patches(
            b"diff --git a/f b/f\n@@ -0,0 +1 @@\n+a\n@@ -3 +4 @@\n-b\n+c\n@@ -6 +6,0 @@\n-d\n",
        )
        .pop()
        .unwrap();
        assert_eq!(patch.hunks.len(), 3);
        let diff = IndexDiff {
            staged: Some(patch.clone()),
            unstaged: Some(patch),
            untracked: false,
        };
        for start in 0..=8 {
            for end in start..=8 {
                let change = Change {
                    old: start..end,
                    new: start..end,
                };
                let state = diff.staging(&change);
                assert_eq!(
                    matches!(state, Some(Staging::Staged | Staging::Partly)),
                    !diff.staged_in(&change.old).is_empty(),
                    "{change:?}"
                );
                assert_eq!(
                    matches!(state, Some(Staging::Unstaged | Staging::Partly)),
                    !diff.unstaged_in(&change.new).is_empty(),
                    "{change:?}"
                );
            }
        }
    }

    #[test]
    fn parses_ahead_behind() {
        assert_eq!(
            parse_ahead_behind("2\t5\n"),
            Some(AheadBehind {
                ahead: 2,
                behind: 5
            })
        );
        assert_eq!(parse_ahead_behind(""), None);
    }

    /// Against the real git, when there is one.
    #[test]
    fn reads_a_repository() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let ok = Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {}", args.join(" "));
        };
        run(&["init", "-q", "-b", "trunk"]);
        let empty = Repo::discover(dir.path()).unwrap();
        assert_eq!(empty.branch().as_deref(), Some("trunk"));
        assert_eq!(empty.push().unwrap_err().to_string(), "no commits to push");
        run(&["config", "user.email", "weep@example.com"]);
        run(&["config", "user.name", "WEEP"]);
        // Windows installs set `core.autocrlf`; the test compares bytes.
        run(&["config", "core.autocrlf", "false"]);
        std::fs::write(dir.path().join("kept.txt"), "a\n").unwrap();
        run(&["add", "kept.txt"]);
        run(&["commit", "-q", "-m", "one"]);
        run(&["checkout", "-q", "--detach"]);
        let id = git(dir.path(), &["rev-parse", "--short", "HEAD"]).unwrap();
        assert_eq!(empty.branch().unwrap(), String::from_utf8_lossy(&id).trim());
        run(&["checkout", "-q", "trunk"]);
        std::fs::write(dir.path().join("kept.txt"), "b\n").unwrap();
        std::fs::write(dir.path().join("new.txt"), "n\n").unwrap();
        let nested = dir.path().join("sub");
        std::fs::create_dir(&nested).unwrap();
        let repo = Repo::discover(&nested).expect("a repository above the folder");
        assert_eq!(
            repo.root.canonicalize().unwrap(),
            dir.path().canonicalize().unwrap()
        );
        assert_eq!(repo.branch().as_deref(), Some("trunk"));
        let s = repo.status().unwrap();
        assert_eq!(s[&repo.root.join("kept.txt")], Status::Modified);
        assert_eq!(s[&repo.root.join("new.txt")], Status::Untracked);
        assert_eq!(repo.commit_count(), 1);
        repo.stage(&[repo.root.join("new.txt")]).unwrap();
        let entries = repo.status_entries().unwrap();
        assert!(entries
            .iter()
            .any(|e| e.path.ends_with("new.txt") && e.staged));
        repo.unstage(&[repo.root.join("new.txt")]).unwrap();
        let entries = repo.status_entries().unwrap();
        assert!(entries
            .iter()
            .any(|e| e.path.ends_with("new.txt") && !e.staged));
        let hunks = repo.line_status(&repo.root.join("kept.txt")).unwrap();
        assert_eq!(
            hunks,
            vec![Hunk {
                row: 0,
                rows: 1,
                kind: HunkKind::Modified,
                old: vec!["a".to_string()],
            }]
        );
        assert!(repo
            .line_status(&repo.root.join("new.txt"))
            .unwrap()
            .is_empty());
        let history = repo.history(None, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, "one");
        assert_eq!(history[0].author, "WEEP");
        let for_file = repo.history(Some(&repo.root.join("kept.txt")), 10).unwrap();
        assert_eq!(for_file, history);
        let blame = repo.blame(&repo.root.join("kept.txt")).unwrap();
        assert_eq!(blame.len(), 1);
        assert!(
            blame[0].uncommitted,
            "the work tree's line is not committed"
        );
        assert_eq!(
            repo.head_text(&repo.root.join("kept.txt")).as_deref(),
            Some("a\n")
        );
        assert_eq!(repo.head_text(&repo.root.join("new.txt")), None);
        assert_eq!(repo.upstream(), None);
        // Revert: the modified file takes HEAD's text back.
        let kept = repo.root.join("kept.txt");
        let entry = repo
            .status_entries()
            .unwrap()
            .into_iter()
            .find(|e| e.path == kept)
            .unwrap();
        repo.revert(&entry).unwrap();
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), "a\n");
        assert!(!repo.status().unwrap().contains_key(&kept));
        std::fs::write(&kept, "b\n").unwrap();
        assert_eq!(repo.ahead_behind(), None, "no upstream yet");
        let branches = repo.branches().unwrap();
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "trunk");
        assert!(branches[0].current);
        assert_eq!(branches[0].upstream, None);

        // A clone has an upstream: one commit behind after the origin moves on.
        let clone_dir = tempfile::tempdir().unwrap();
        let clone_path = clone_dir.path().join("clone");
        let ok = Command::new("git")
            .args([
                "clone",
                "-q",
                &dir.path().to_string_lossy(),
                &clone_path.to_string_lossy(),
            ])
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git clone");
        std::fs::write(dir.path().join("kept.txt"), "c\n").unwrap();
        run(&["commit", "-q", "-am", "two"]);
        let clone = Repo::discover(&clone_path).unwrap();
        assert_eq!(clone.upstream().as_deref(), Some("origin/trunk"));
        clone.fetch().unwrap();
        assert_eq!(
            clone.ahead_behind(),
            Some(AheadBehind {
                ahead: 0,
                behind: 1
            })
        );
        let branches = clone.branches().unwrap();
        assert_eq!(
            branches[0].upstream,
            Some(AheadBehind {
                ahead: 0,
                behind: 1
            })
        );
    }

    pub(super) struct TestRepo {
        _dir: tempfile::TempDir,
        pub(super) repo: Repo,
    }

    impl TestRepo {
        pub(super) fn new(files: &[(&str, &str)]) -> Option<TestRepo> {
            if Command::new("git").arg("--version").output().is_err() {
                return None;
            }
            let dir = tempfile::tempdir().unwrap();
            let repo = Repo {
                root: dir.path().to_path_buf(),
            };
            let t = TestRepo { _dir: dir, repo };
            t.git(&["init", "-q", "-b", "trunk"]);
            t.git(&["config", "user.email", "weep@example.com"]);
            t.git(&["config", "user.name", "WEEP"]);
            t.git(&["config", "core.autocrlf", "false"]);
            for (name, text) in files {
                t.write(name, text);
            }
            t.git(&["add", "-A"]);
            t.git(&["commit", "-q", "-m", "one"]);
            Some(t)
        }

        pub(super) fn git(&self, args: &[&str]) -> String {
            let out = Command::new("git")
                .args(args)
                .current_dir(&self.repo.root)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {}: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8(out.stdout).unwrap()
        }

        pub(super) fn write(&self, name: &str, text: &str) {
            let path = self.repo.root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.repo.root.join(name)).unwrap()
        }

        /// The index's text of `name`.
        fn index(&self, name: &str) -> String {
            self.git(&["show", &format!(":{name}")])
        }

        fn entry(&self, name: &str) -> StatusEntry {
            let path = self.repo.root.join(name);
            self.repo
                .status_entries()
                .unwrap()
                .into_iter()
                .find(|e| e.path == path)
                .unwrap_or_else(|| panic!("{name} has no status"))
        }

        /// The changes the Changed Files tab shows for `name`, paired as it
        /// pairs them: git's hunks against HEAD, else WEEP's own diff.
        fn changes(&self, name: &str) -> (StatusEntry, Vec<Change>) {
            let entry = self.entry(name);
            let repo = &self.repo;
            let old = match entry.status {
                Status::Untracked | Status::Added => None,
                Status::Renamed => entry.old_path.as_deref().and_then(|p| repo.head_text(p)),
                _ => repo.head_text(&entry.path),
            };
            let new = std::fs::read_to_string(&entry.path).ok();
            let hunks = old
                .as_deref()
                .zip(new.as_deref())
                .and_then(|(head, disk)| repo.index_diff(&entry).ok()?.combined_hunks(head, disk))
                .or_else(|| repo.file_diff(&entry).ok());
            let lines = |t: Option<String>| -> Vec<String> {
                t.unwrap_or_default()
                    .split_inclusive('\n')
                    .map(|l| l.trim_end_matches('\n').trim_end_matches('\r').to_string())
                    .collect()
            };
            let (old, new) = (lines(old), lines(new));
            let ops = hunks
                .and_then(|h| ops_from_hunks(&h, old.len(), new.len()))
                .unwrap_or_else(|| diff_lines(&old, &new));
            (entry, changes_from_ops(&ops))
        }

        fn staging(&self, name: &str) -> Vec<Option<Staging>> {
            let (entry, changes) = self.changes(name);
            let diff = self.repo.index_diff(&entry).unwrap();
            changes.iter().map(|c| diff.staging(c)).collect()
        }
    }

    const TEN: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";

    #[test]
    fn a_large_group_stages_and_unstages_only_the_selected_literal_paths() {
        let Some(t) = TestRepo::new(&[("keep", "original\n"), ("before", TEN)]) else {
            return;
        };
        t.write("keep", "staged\n");
        t.git(&["add", "keep"]);
        let before = t.git(&["write-tree"]);
        t.write("keep", "on disk\n");
        t.git(&["mv", "before", "renamed"]);
        // Both the top-level roots and the final paths exceed 32K.
        for n in 0..570 {
            t.write(
                &format!("module_{n:04}_generated_common_serialized_component_entry_tests.rs"),
                "new\n",
            );
        }
        t.write("-отчёт [ab].txt", "selected\n");
        t.write("-отчёт a.txt", "unselected\n");
        #[cfg(unix)]
        t.write("line\n\"quoted\"", "new\n");
        let entries = t.repo.status_entries().unwrap();
        let rows: Vec<_> = entries
            .iter()
            .filter(|e| !e.path.ends_with("keep") && !e.path.ends_with("-отчёт a.txt"))
            .collect();
        t.repo.set_staging(&rows, true).unwrap();
        let staged = t.repo.status_entries().unwrap();
        assert_eq!(staged.len(), entries.len());
        for entry in &staged {
            if entry.path.ends_with("-отчёт a.txt") {
                assert!(!entry.staged);
            } else if !entry.path.ends_with("keep") {
                assert!(entry.fully_staged(), "{entry:?}");
            }
        }
        t.repo.set_staging(&rows, false).unwrap();
        assert_eq!(t.git(&["write-tree"]), before);
        assert_eq!(t.read("keep"), "on disk\n");
        assert_eq!(t.read("renamed"), TEN);
        assert_eq!(t.read("-отчёт [ab].txt"), "selected\n");
    }

    #[test]
    fn a_nul_cannot_split_a_file_name_into_two_pathspecs() {
        assert!(check_file_name("a\0b").is_err());
    }

    #[test]
    fn either_menu_action_can_finish_a_partial_rename_without_touching_other_files() {
        for add in [false, true] {
            let Some(t) = TestRepo::new(&[("a", TEN), ("keep", "first\n")]) else {
                return;
            };
            t.git(&["mv", "a", "b"]);
            t.write("keep", "staged\n");
            t.git(&["add", "keep"]);
            t.write("keep", "on disk\n");
            let changed = format!("{TEN}11\n");
            t.write("b", &changed);
            let row = t.entry("b");
            assert!(row.staged && row.unstaged);
            t.repo.set_staging(&[&row], add).unwrap();
            assert_eq!(t.read("b"), changed);
            assert_eq!(t.index("keep"), "staged\n");
            assert_eq!(t.read("keep"), "on disk\n");
            if add {
                assert_eq!(t.index("b"), changed);
                assert!(t.git(&["ls-files", "a"]).is_empty());
            } else {
                assert_eq!(t.index("a"), TEN);
                assert!(t.git(&["ls-files", "b"]).is_empty());
            }
        }
    }

    #[test]
    fn unchecking_a_rename_unstages_both_paths_and_preserves_the_work_tree() {
        let Some(t) = TestRepo::new(&[("old.txt", TEN), ("keep.txt", "a\n")]) else {
            return;
        };
        t.git(&["mv", "old.txt", "new.txt"]);
        t.write("keep.txt", "b\n");
        t.git(&["add", "keep.txt"]);
        let renamed = t.entry("new.txt");
        t.repo.toggle_staging(&[&renamed]).unwrap();
        assert_eq!(t.git(&["diff", "--cached", "--name-only"]), "keep.txt\n");
        assert_eq!(t.index("old.txt"), TEN);
        assert!(!t.repo.root.join("old.txt").exists());
        assert_eq!(t.read("new.txt"), TEN);
    }

    #[test]
    fn a_rename_cannot_unstage_an_unselected_file_below_its_old_name() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.git(&["mv", "a", "b"]);
        t.write("a/x", "staged\n");
        t.git(&["add", "a/x"]);
        t.write("a/x", "working\n");
        let renamed = t.entry("b");
        assert_eq!(renamed.status, Status::Renamed);
        let before = t.git(&["ls-files", "--stage"]);
        let err = t.repo.toggle_staging(&[&renamed]).unwrap_err();
        assert!(err.to_string().contains("a/x"));
        assert!(t.repo.revert(&renamed).is_err());
        assert_eq!(t.git(&["ls-files", "--stage"]), before);
        assert_eq!(t.index("a/x"), "staged\n");
        assert_eq!(t.read("a/x"), "working\n");
        assert_eq!(t.read("b"), TEN);
    }

    #[test]
    fn a_rename_hunk_cannot_unstage_a_child_of_the_old_path() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.git(&["mv", "a", "b"]);
        let disk = TEN.replacen('1', "one", 1);
        t.write("b", &disk);
        t.write("a/x", "only in the index\n");
        t.git(&["add", "b", "a/x"]);
        t.write("a/x", "on disk\n");
        let (entry, changes) = t.changes("b");
        assert_eq!(entry.status, Status::Renamed);
        let result = t.repo.index_diff(&entry).and_then(|patch| {
            t.repo
                .toggle_hunk(&entry, &changes[0], &patch, Some(TEN), Some(&disk))
        });
        assert_eq!(t.index("a/x"), "only in the index\n");
        assert_eq!(t.read("a/x"), "on disk\n");
        assert!(result.is_err());
    }

    #[test]
    fn an_old_rename_hunk_cannot_unstage_the_new_file() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.git(&["mv", "a", "b"]);
        let disk = TEN.replacen('1', "one", 1);
        let staged = disk.replace('8', "eight");
        t.write("b", &staged);
        t.git(&["add", "b"]);
        t.write("b", &disk);
        let (entry, changes) = t.changes("b");
        assert_eq!(entry.status, Status::Renamed);
        t.git(&[
            "restore",
            "--source=HEAD",
            "--staged",
            "--worktree",
            "--",
            "a",
        ]);
        let result = t.repo.index_diff(&entry).and_then(|patch| {
            t.repo
                .toggle_hunk(&entry, &changes[0], &patch, Some(TEN), Some(&disk))
        });
        assert_eq!(t.index("b"), staged);
        assert_eq!(t.read("b"), disk);
        assert!(result.is_err());
    }

    #[test]
    fn an_old_rename_row_cannot_unstage_a_reused_source() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.git(&["mv", "a", "b"]);
        let renamed = t.entry("b");
        t.write("a", "staged\n");
        t.git(&["add", "a"]);
        t.write("a", "working\n");
        assert!(t.repo.toggle_staging(&[&renamed]).is_err());
        assert_eq!(t.index("a"), "staged\n");
        assert_eq!(t.index("b"), TEN);
        assert_eq!(t.read("a"), "working\n");
    }

    #[test]
    fn replacing_a_file_with_a_directory_requires_selecting_both_paths() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.write("a", "staged\n");
        t.git(&["add", "a"]);
        std::fs::remove_file(t.repo.root.join("a")).unwrap();
        t.write("a/x", "child\n");
        let a = t.entry("a");
        let child = t.entry("a/x");
        for entry in [&a, &child] {
            assert!(t.repo.toggle_staging(&[entry]).is_err());
            assert_eq!(t.index("a"), "staged\n");
        }
        t.repo.toggle_staging(&[&a, &child]).unwrap();
        assert_eq!(t.index("a/x"), "child\n");
        let a = t.entry("a");
        let child = t.entry("a/x");
        assert!(t.repo.toggle_staging(&[&a]).is_err());
        t.repo.toggle_staging(&[&a, &child]).unwrap();
        assert_eq!(t.index("a"), TEN);
        assert_eq!(t.read("a/x"), "child\n");
    }

    #[test]
    fn unstaging_a_child_cannot_drop_its_staged_parent() {
        let Some(t) = TestRepo::new(&[("a/x", TEN)]) else {
            return;
        };
        t.git(&["rm", "a/x"]);
        t.write("a", "staged\n");
        t.git(&["add", "a"]);
        t.write("a", "working\n");
        let child = t.entry("a/x");
        assert!(t.repo.toggle_staging(&[&child]).is_err());
        assert!(t.repo.unstage(&[t.repo.root.join("a")]).is_err());
        assert!(t.repo.revert(&child).is_err());
        assert_eq!(t.index("a"), "staged\n");
        assert_eq!(t.read("a"), "working\n");
    }

    #[test]
    fn revert_preserves_an_index_only_add_or_rename() {
        for rename in [false, true] {
            let Some(t) = TestRepo::new(&[("original", TEN)]) else {
                return;
            };
            if rename {
                t.git(&["mv", "original", "draft"]);
            } else {
                t.write("draft", TEN);
                t.git(&["add", "draft"]);
            }
            let fresh = t.entry("draft");
            let plan = t.repo.prepare_revert(vec![fresh]).unwrap();
            let before = t.git(&["write-tree"]);
            t.write("draft", "edited later");
            assert!(plan.apply().is_err());
            assert!(t.repo.revert(&t.entry("draft")).is_err());
            assert_eq!(t.read("draft"), "edited later");
            std::fs::remove_file(t.repo.root.join("draft")).unwrap();
            assert!(t.repo.revert(&t.entry("draft")).is_err());
            assert_eq!(t.git(&["write-tree"]), before);
            assert_eq!(t.index("draft"), TEN);
            assert_ne!(t.repo.root.join("original").exists(), rename);
        }
    }

    #[test]
    fn reverting_no_files_keeps_unrelated_staged_and_unstaged_edits() {
        let Some(t) = TestRepo::new(&[("a", "base")]) else {
            return;
        };
        t.write("a", "index");
        t.git(&["add", "a"]);
        t.write("a", "worktree");
        t.repo.set_staging(&[], false).unwrap();
        t.repo.prepare_revert(vec![]).unwrap().apply().unwrap();
        t.repo.stage(&[]).unwrap();
        t.repo.unstage(&[]).unwrap();
        assert_eq!(t.index("a"), "index");
        assert_eq!(t.read("a"), "worktree");
    }

    #[test]
    fn a_revert_dialog_checks_content_index_and_head_before_writing_any_file() {
        let Some(t) = TestRepo::new(&[("a", "start"), ("b", "start")]) else {
            return;
        };
        t.write("a", "one");
        t.write("b", "one");
        let plan = || {
            t.repo
                .prepare_revert(vec![t.entry("a"), t.entry("b")])
                .unwrap()
        };
        let pending = plan();
        t.write("b", "two");
        assert!(pending.apply().is_err());
        assert_eq!(t.read("a"), "one");
        assert_eq!(t.read("b"), "two");

        t.git(&["add", "b"]);
        t.write("b", "end");
        let pending = plan();
        t.write("b", "new staged");
        t.git(&["add", "b"]);
        t.write("b", "end");
        assert!(pending.apply().is_err());
        assert_eq!(t.index("b"), "new staged");
        assert_eq!(t.read("b"), "end");

        t.git(&["restore", "--staged", "b"]);
        let pending = plan();
        t.git(&["commit", "--allow-empty", "-m", "advance"]);
        assert!(pending.apply().is_err());
        let pending = plan();
        t.git(&["switch", "-c", "other"]);
        assert!(pending.apply().is_err());
        assert_eq!(t.read("a"), "one");
        assert_eq!(t.read("b"), "end");
        plan().apply().unwrap();
        assert_eq!(t.read("a"), "start");
        assert_eq!(t.read("b"), "start");
    }

    #[test]
    fn a_cached_removal_keeps_the_replacement_and_stages_only_the_whole_file() {
        let Some(t) = TestRepo::new(&[("f", TEN)]) else {
            return;
        };
        t.git(&["rm", "--cached", "f"]);
        let entries = t.repo.status_entries().unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.status, Status::Recreated);
        assert!(entry.staged && entry.unstaged && !entry.fully_staged());
        assert_eq!(t.repo.status().unwrap()[&entry.path], Status::Recreated);
        assert!(t.changes("f").1.is_empty());

        let text = TEN.replace('2', "two");
        t.write("f", &text);
        assert_eq!(
            t.repo.changed_texts(entry).unwrap(),
            (Some(TEN.into()), Some(text.clone()))
        );
        let (_, changes) = t.changes("f");
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].old, 1..2);
        assert_eq!(changes[0].new, 1..2);
        assert!(t.repo.revert(entry).is_err());
        assert!(t.repo.stage_hunk(entry, &changes[0]).is_err());
        assert!(t.repo.unstage_hunk(entry, &changes[0]).is_err());
        assert!(t.repo.revert_hunk(entry, &changes[0]).is_err());
        assert_eq!(t.git(&["ls-files"]), "");
        assert_eq!(t.read("f"), text);

        t.repo.set_staging(&[entry], false).unwrap();
        assert_eq!(t.index("f"), TEN);
        assert_eq!(t.read("f"), text);
        assert_eq!(t.entry("f").status, Status::Modified);
        t.git(&["rm", "--cached", "f"]);
        t.repo.toggle_staging(&[&t.entry("f")]).unwrap();
        assert_eq!(t.index("f"), text);
        assert_eq!(t.read("f"), text);
        assert!(t.entry("f").fully_staged());
    }

    #[test]
    fn reverting_a_staged_deletion_does_not_overwrite_a_recreated_file() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.write("a", "modified\n");
        let stale = t.entry("a");
        std::fs::remove_file(t.repo.root.join("a")).unwrap();
        t.git(&["add", "a"]);
        let (deleted, changes) = t.changes("a");
        let shown = t.repo.index_diff(&deleted).unwrap();
        t.write("a", "replacement\n");
        assert!(t.repo.revert(&stale).is_err());
        assert!(t.repo.revert(&deleted).is_err());
        assert!(t
            .repo
            .toggle_hunk(&deleted, &changes[0], &shown, Some(TEN), None)
            .is_err());
        assert!(t.repo.revert_hunk(&deleted, &changes[0]).is_err());
        assert_eq!(t.git(&["ls-files"]), "");
        t.repo.toggle_staging(&[&deleted]).unwrap();
        assert_eq!(t.index("a"), TEN);
        assert_eq!(t.read("a"), "replacement\n");
    }

    #[test]
    fn an_empty_selection_or_repository_root_cannot_reset_the_index() {
        let Some(t) = TestRepo::new(&[("a", TEN)]) else {
            return;
        };
        t.write("a", "staged\n");
        t.git(&["add", "a"]);
        t.repo.unstage(&[]).unwrap();
        assert!(t.repo.unstage(&[t.repo.root.join(".")]).is_err());
        assert_eq!(t.index("a"), "staged\n");
    }

    #[test]
    fn unchecking_a_group_keeps_changes_to_the_source_of_a_copy_staged() {
        let Some(t) = TestRepo::new(&[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
            return;
        };
        t.git(&["mv", "a.txt", "moved.txt"]);
        t.write("copy.txt", "b\n");
        t.write("b.txt", "B\n");
        t.git(&["add", "b.txt", "copy.txt"]);
        // A copy's source comes as an extra field, just like a rename's.
        let group =
            parse_status_entries(b"C  copy.txt\0b.txt\0R  moved.txt\0a.txt\0", &t.repo.root);
        assert_eq!(group.len(), 2);
        t.repo.toggle_staging(&[&group[0], &group[1]]).unwrap();
        assert_eq!(t.git(&["diff", "--cached", "--name-only"]), "b.txt\n");
        assert_eq!(t.index("b.txt"), "B\n");
        assert_eq!(t.read("copy.txt"), "b\n");
        assert_eq!(t.read("moved.txt"), "a\n");
    }

    #[test]
    fn a_staged_edit_undone_on_disk_still_has_a_checkbox() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        let staged = TEN.replace('2', "two");
        t.write("fruit", &staged);
        t.git(&["add", "fruit"]);
        let disk = TEN.replace('8', "eight");
        t.write("fruit", &disk);
        let (entry, changes) = t.changes("fruit");
        let diff = t.repo.index_diff(&entry).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(
            changes[0],
            Change {
                old: 1..2,
                new: 1..2
            }
        );
        assert_eq!(diff.staging(&changes[0]), Some(Staging::Partly));
        assert_eq!(diff.staging(&changes[1]), Some(Staging::Unstaged));
        t.repo
            .toggle_hunk(&entry, &changes[1], &diff, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("fruit"), staged.replace('8', "eight"));
        let refreshed = t.repo.index_diff(&entry).unwrap();
        t.repo
            .toggle_hunk(&entry, &changes[0], &refreshed, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("fruit"), disk);
        assert_eq!(t.read("fruit"), disk);
    }

    #[test]
    fn a_restored_line_after_an_insertion_uses_the_shifted_index_row() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        t.write("fruit", &format!("pear\n{}", TEN.replace('5', "five")));
        t.git(&["add", "fruit"]);
        let disk = format!("pear\nplum\n{}", TEN.replace('9', "nine"));
        t.write("fruit", &disk);
        let (entry, changes) = t.changes("fruit");
        let diff = t.repo.index_diff(&entry).unwrap();
        assert_eq!(
            changes,
            [
                Change {
                    old: 0..0,
                    new: 0..2
                },
                Change {
                    old: 4..5,
                    new: 6..7
                },
                Change {
                    old: 8..9,
                    new: 10..11
                },
            ]
        );
        assert_eq!(diff.staging(&changes[0]), Some(Staging::Partly));
        t.repo
            .toggle_hunk(&entry, &changes[1], &diff, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("fruit"), format!("pear\n{TEN}"));
        assert_eq!(t.read("fruit"), disk);
    }

    #[test]
    fn staging_rejects_a_patch_read_after_the_displayed_text_changed() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        let displayed = TEN.replace('2', "two");
        t.write("f.txt", &displayed);
        let (entry, changes) = t.changes("f.txt");
        let later = TEN.replace('2', "different");
        t.write("f.txt", &later);
        let patch = t.repo.index_diff(&entry).unwrap();
        let result = t
            .repo
            .toggle_hunk(&entry, &changes[0], &patch, Some(TEN), Some(&displayed));
        assert_eq!(t.index("f.txt"), TEN);
        assert!(result.is_err());
        assert_eq!(t.read("f.txt"), later);
    }

    #[test]
    fn unstaging_requires_the_head_that_the_card_shows() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        let disk = TEN.replace('2', "two");
        t.write("f.txt", &disk);
        t.git(&["add", "f.txt"]);
        let (entry, changes) = t.changes("f.txt");
        t.write("f.txt", &TEN.replace('2', "different"));
        t.git(&["commit", "-m", "Update the base", "--", "f.txt"]);
        t.write("f.txt", &disk);
        t.git(&["add", "f.txt"]);
        let patch = t.repo.index_diff(&entry).unwrap();
        let result = t
            .repo
            .toggle_hunk(&entry, &changes[0], &patch, Some(TEN), Some(&disk));
        assert_eq!(t.index("f.txt"), disk);
        assert!(result.is_err());
    }

    #[test]
    fn staging_a_stale_hunk_does_not_pick_up_replacement_text() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        let disk = TEN.replace('2', "two").replace('8', "eight");
        t.write("f.txt", &disk);
        let (entry, changes) = t.changes("f.txt");
        assert_eq!(changes.len(), 2);
        let diff = t.repo.index_diff(&entry).unwrap();
        t.write(
            "f.txt",
            &TEN.replace('2', "different").replace('8', "eight"),
        );
        let result = t
            .repo
            .toggle_hunk(&entry, &changes[0], &diff, Some(TEN), Some(&disk));
        assert_eq!(t.index("f.txt"), TEN);
        assert!(result.is_err());
    }

    #[test]
    fn toggling_one_hunk_rejects_an_old_index_and_keeps_other_hunks_out() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        let disk = TEN.replace('2', "two").replace('8', "eight");
        t.write("f.txt", &disk);
        let (entry, changes) = t.changes("f.txt");
        let before = t.repo.index_diff(&entry).unwrap();
        let unrelated = Change {
            old: 4..5,
            new: 4..5,
        };
        assert!(t
            .repo
            .toggle_hunk(&entry, &unrelated, &before, Some(TEN), Some(&disk))
            .is_err());
        assert_eq!(t.index("f.txt"), TEN);
        t.repo
            .toggle_hunk(&entry, &changes[1], &before, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("f.txt"), TEN.replace('8', "eight"));
        assert!(t
            .repo
            .toggle_hunk(&entry, &changes[0], &before, Some(TEN), Some(&disk))
            .is_err());
        assert_eq!(t.index("f.txt"), TEN.replace('8', "eight"));
        let now = t.repo.index_diff(&entry).unwrap();
        t.repo
            .toggle_hunk(&entry, &changes[1], &now, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("f.txt"), TEN);
    }

    #[test]
    fn toggling_a_deletion_requires_the_path_to_stay_absent() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        std::fs::remove_file(t.repo.root.join("f.txt")).unwrap();
        let (entry, changes) = t.changes("f.txt");
        let shown = t.repo.index_diff(&entry).unwrap();
        std::fs::create_dir(&entry.path).unwrap();
        assert!(t
            .repo
            .toggle_hunk(&entry, &changes[0], &shown, Some(TEN), None)
            .is_err());
        assert_eq!(t.index("f.txt"), TEN);
        std::fs::remove_dir(&entry.path).unwrap();
        t.repo
            .toggle_hunk(&entry, &changes[0], &shown, Some(TEN), None)
            .unwrap();
        assert_eq!(t.git(&["ls-files"]), "");
        let staged = t.repo.index_diff(&entry).unwrap();
        t.repo
            .toggle_hunk(&entry, &changes[0], &staged, Some(TEN), None)
            .unwrap();
        assert_eq!(t.index("f.txt"), TEN);
    }

    #[test]
    fn toggling_an_untracked_hunk_does_not_overwrite_a_new_index_entry() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        t.write("new.txt", "initial\n");
        let (entry, changes) = t.changes("new.txt");
        let before = t.repo.index_diff(&entry).unwrap();
        let toggle = || {
            t.repo
                .toggle_hunk(&entry, &changes[0], &before, None, Some("initial\n"))
        };
        t.write("new.txt", "replaced\n");
        assert!(toggle().is_err());
        assert_eq!(t.git(&["diff", "--cached", "--name-only"]), "");
        t.write("new.txt", "initial\n");
        toggle().unwrap();
        t.write("new.txt", "later\n");
        assert!(toggle().is_err());
        assert_eq!(t.index("new.txt"), "initial\n");
    }

    #[test]
    fn stages_unstages_and_reverts_one_hunk() {
        let Some(t) = TestRepo::new(&[("f.txt", TEN)]) else {
            return;
        };
        let repo = &t.repo;
        t.write("f.txt", "1\nTWO\n3\n4\n5\n6\n7\nEIGHT\nnine\n9\n10\n");
        let (entry, changes) = t.changes("f.txt");
        assert_eq!(changes.len(), 2);
        assert_eq!(
            t.staging("f.txt"),
            vec![Some(Staging::Unstaged), Some(Staging::Unstaged)]
        );
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(
            t.index("f.txt"),
            "1\n2\n3\n4\n5\n6\n7\nEIGHT\nnine\n9\n10\n"
        );
        assert_eq!(
            t.staging("f.txt"),
            vec![Some(Staging::Unstaged), Some(Staging::Staged)]
        );
        // The staged hunk changed again on disk: partly staged, then whole.
        t.write("f.txt", "1\nTWO\n3\n4\n5\n6\n7\nEIGHT\nNINE\n9\n10\n");
        assert_eq!(
            t.staging("f.txt"),
            vec![Some(Staging::Unstaged), Some(Staging::Partly)]
        );
        let (entry, changes) = t.changes("f.txt");
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(
            t.index("f.txt"),
            "1\n2\n3\n4\n5\n6\n7\nEIGHT\nNINE\n9\n10\n"
        );
        // Unstaging it gives HEAD's rows back to the index, not the disk.
        let (entry, changes) = t.changes("f.txt");
        repo.unstage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("f.txt"), TEN);
        assert_eq!(
            t.read("f.txt"),
            "1\nTWO\n3\n4\n5\n6\n7\nEIGHT\nNINE\n9\n10\n"
        );
        // Reverting the first while it is partly staged clears both sides.
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        t.write("f.txt", "1\nTWO!\n3\n4\n5\n6\n7\nEIGHT\nNINE\n9\n10\n");
        let (entry, changes) = t.changes("f.txt");
        assert_eq!(
            repo.index_diff(&entry).unwrap().staging(&changes[0]),
            Some(Staging::Partly)
        );
        repo.revert_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.read("f.txt"), "1\n2\n3\n4\n5\n6\n7\nEIGHT\nNINE\n9\n10\n");
        assert_eq!(t.index("f.txt"), TEN);
        assert_eq!(t.staging("f.txt"), vec![Some(Staging::Unstaged)]);
    }

    #[test]
    fn unstaging_a_deletion_after_other_insertions_preserves_the_original_position() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        let disk = format!("pear\nplum\n{}", TEN.replace("5\n", ""));
        t.write("fruit", &disk);
        t.git(&["add", "fruit"]);
        let (entry, changes) = t.changes("fruit");
        let diff = t.repo.index_diff(&entry).unwrap();
        assert_eq!(changes.len(), 2);
        t.repo
            .toggle_hunk(&entry, &changes[1], &diff, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("fruit"), format!("pear\nplum\n{TEN}"));
        assert_eq!(t.read("fruit"), disk);
    }

    #[test]
    fn unchecking_a_repeated_line_uses_index_coordinates() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        let disk = format!("pear\nplum\n{}", TEN.replace("5\n", "3\n"));
        t.write("fruit", &disk);
        t.git(&["add", "fruit"]);
        let (entry, changes) = t.changes("fruit");
        assert_eq!(changes.len(), 2);
        t.repo.unstage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("fruit"), format!("pear\nplum\n{TEN}"));
        assert_eq!(t.read("fruit"), disk);
    }

    #[test]
    fn unstaging_multiple_hunks_leaves_the_skipped_deletion_in_place() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        let disk = "one\n2\n4\n5\n6\n6a\n7\n9\n10\n";
        t.write("fruit", disk);
        t.git(&["add", "fruit"]);
        let entry = t.entry("fruit");
        let diff = t.repo.index_diff(&entry).unwrap();
        let change = Change {
            old: 4..9,
            new: 3..8,
        };
        t.repo
            .toggle_hunk(&entry, &change, &diff, Some(TEN), Some(disk))
            .unwrap();
        assert_eq!(t.index("fruit"), "one\n2\n4\n5\n6\n7\n8\n9\n10\n");
        assert_eq!(t.read("fruit"), disk);
    }

    #[test]
    fn user_diff_context_cannot_merge_two_stageable_edits() {
        let Some(t) = TestRepo::new(&[("fruit", TEN)]) else {
            return;
        };
        t.git(&["config", "diff.interHunkContext", "10"]);
        let disk = TEN.replace('2', "pear").replace('8', "plum");
        t.write("fruit", &disk);
        let (entry, changes) = t.changes("fruit");
        assert_eq!(changes.len(), 2);
        let diff = t.repo.index_diff(&entry).unwrap();
        t.repo
            .toggle_hunk(&entry, &changes[1], &diff, Some(TEN), Some(&disk))
            .unwrap();
        assert_eq!(t.index("fruit"), TEN.replace('8', "plum"));
    }

    #[test]
    fn stages_hunks_at_the_ends_of_files() {
        let Some(t) = TestRepo::new(&[("open.txt", "a\nb"), ("closed.txt", "a\nb\nc\n")]) else {
            return;
        };
        let repo = &t.repo;
        // A file with no final newline gains a line at its end and one at the top.
        t.write("open.txt", "top\na\nB\nc");
        let (entry, changes) = t.changes("open.txt");
        assert_eq!(changes.len(), 2);
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("open.txt"), "a\nB\nc");
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index("open.txt"), "top\na\nB\nc");
        repo.unstage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("open.txt"), "top\na\nb");
        // A file loses its final newline, and its first line.
        t.write("closed.txt", "b\nc");
        let (entry, changes) = t.changes("closed.txt");
        assert_eq!(changes.len(), 2);
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("closed.txt"), "a\nb\nc");
        repo.revert_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.read("closed.txt"), "a\nb\nc");
    }

    #[test]
    fn stages_hunks_of_crlf_files_and_odd_names() {
        // Windows forbids a quote in a name.
        let name = if cfg!(windows) {
            "dir é/sp ace 'q'.txt"
        } else {
            "dir é/sp ace \"q\".txt"
        };
        let Some(t) = TestRepo::new(&[("crlf.txt", "a\r\nb\r\nc\r\nd\r\n"), (name, TEN)]) else {
            return;
        };
        let repo = &t.repo;
        t.write("crlf.txt", "A\r\nb\r\nc\r\nD\r\n");
        let (entry, changes) = t.changes("crlf.txt");
        assert_eq!(changes.len(), 2);
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("crlf.txt"), "a\r\nb\r\nc\r\nD\r\n");
        repo.revert_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.read("crlf.txt"), "a\r\nb\r\nc\r\nD\r\n");

        t.write(name, "1\n2\nthree\n4\n5\n6\n7\n8\nnine\n10\n");
        let (entry, changes) = t.changes(name);
        assert_eq!(changes.len(), 2);
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index(name), "1\n2\nthree\n4\n5\n6\n7\n8\n9\n10\n");
        repo.unstage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index(name), TEN);

        // `core.autocrlf`: the index holds LF, the disk CRLF; git's diffs and
        // `git apply` convert between them.
        t.git(&["config", "core.autocrlf", "true"]);
        t.write("auto.txt", "a\r\nb\r\nc\r\nd\r\n");
        t.git(&["add", "auto.txt"]);
        t.git(&["commit", "-q", "-m", "auto"]);
        assert_eq!(t.index("auto.txt"), "a\nb\nc\nd\n");
        t.write("auto.txt", "A\r\nb\r\nc\r\nD\r\n");
        let (entry, changes) = t.changes("auto.txt");
        assert_eq!(changes.len(), 2);
        repo.stage_hunk(&entry, &changes[1]).unwrap();
        assert_eq!(t.index("auto.txt"), "a\nb\nc\nD\n");
        repo.revert_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.read("auto.txt"), "a\r\nb\r\nc\r\nD\r\n");
    }

    /// Names git would read as patterns: `[ab].txt` matches `a.txt`, `[rs].md`
    /// `r.md` (no `*` or `?`: Windows forbids them in names). Each call
    /// touches the one file named.
    #[test]
    fn takes_paths_literally() {
        let Some(t) = TestRepo::new(&[
            ("[ab].txt", "x\n"),
            ("a.txt", "a\n"),
            ("[rs].md", "s\n"),
            ("r.md", "r\n"),
        ]) else {
            return;
        };
        let repo = &t.repo;
        for (name, text) in [
            ("[ab].txt", "X\n"),
            ("a.txt", "A\n"),
            ("[rs].md", "S\n"),
            ("r.md", "R\n"),
        ] {
            t.write(name, text);
        }
        let staged = |name: &str| t.entry(name).staged;
        repo.stage(&[repo.root.join("[ab].txt"), repo.root.join("[rs].md")])
            .unwrap();
        assert!(staged("[ab].txt") && staged("[rs].md"));
        assert!(!staged("a.txt") && !staged("r.md"));
        repo.stage(&[repo.root.join("a.txt"), repo.root.join("r.md")])
            .unwrap();
        repo.unstage(&[repo.root.join("[ab].txt"), repo.root.join("[rs].md")])
            .unwrap();
        assert!(!staged("[ab].txt") && !staged("[rs].md"));
        assert!(staged("a.txt") && staged("r.md"));
        let hunks = repo.file_diff(&t.entry("[ab].txt")).unwrap();
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].old, vec!["x".to_string()]);
        assert_eq!(
            repo.line_status(&repo.root.join("[rs].md")).unwrap().len(),
            1
        );
        repo.revert(&t.entry("[ab].txt")).unwrap();
        repo.revert(&t.entry("[rs].md")).unwrap();
        assert_eq!(t.read("[ab].txt"), "x\n");
        assert_eq!(t.read("[rs].md"), "s\n");
        assert_eq!(t.read("a.txt"), "A\n", "the pattern's match is untouched");
        assert_eq!(t.read("r.md"), "R\n");
        assert!(staged("a.txt") && staged("r.md"));
        // One change of a pattern-named file.
        t.write("[ab].txt", "x\ny\n");
        let (entry, changes) = t.changes("[ab].txt");
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index("[ab].txt"), "x\ny\n");
        assert_eq!(t.index("a.txt"), "A\n");
    }

    #[test]
    fn stages_new_deleted_and_renamed_files_by_hunk() {
        let Some(t) = TestRepo::new(&[("gone.txt", "g\n"), ("old.txt", TEN)]) else {
            return;
        };
        let repo = &t.repo;
        // Untracked: its one change is the file.
        t.write("new.txt", "n\n");
        let (entry, changes) = t.changes("new.txt");
        assert_eq!(changes.len(), 1);
        assert_eq!(t.staging("new.txt"), vec![Some(Staging::Unstaged)]);
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        let (entry, changes) = t.changes("new.txt");
        assert_eq!(entry.status, Status::Added);
        assert_eq!(t.staging("new.txt"), vec![Some(Staging::Staged)]);
        repo.unstage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.entry("new.txt").status, Status::Untracked);

        // Deleted on disk: staged, unstaged, reverted.
        std::fs::remove_file(repo.root.join("gone.txt")).unwrap();
        let (entry, changes) = t.changes("gone.txt");
        assert_eq!(changes.len(), 1);
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        assert!(t.entry("gone.txt").staged);
        assert_eq!(t.git(&["ls-files", "gone.txt"]), "");
        let (entry, changes) = t.changes("gone.txt");
        repo.unstage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index("gone.txt"), "g\n");
        repo.revert_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.read("gone.txt"), "g\n");
        assert!(!repo
            .status()
            .unwrap()
            .contains_key(&repo.root.join("gone.txt")));

        // Renamed with a staged edit: the edit comes out, the rename stays.
        t.git(&["mv", "old.txt", "moved.txt"]);
        t.write("moved.txt", "1\n2\n3\n4\n5\n6\n7\n8\n9\nten\n");
        t.git(&["add", "moved.txt"]);
        let (entry, changes) = t.changes("moved.txt");
        assert_eq!(entry.status, Status::Renamed);
        assert_eq!(changes.len(), 1);
        assert_eq!(t.staging("moved.txt"), vec![Some(Staging::Staged)]);
        repo.unstage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index("moved.txt"), TEN);
        assert_eq!(t.entry("moved.txt").status, Status::Renamed);
        assert_eq!(t.staging("moved.txt"), vec![Some(Staging::Unstaged)]);
        let (entry, changes) = t.changes("moved.txt");
        repo.stage_hunk(&entry, &changes[0]).unwrap();
        assert_eq!(t.index("moved.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\nten\n");
    }

    /// Each change of a line diff reverted alone, by the rows the Changed
    /// Files tab numbers (the empty row after a final newline included).
    #[test]
    fn reverts_one_change_in_a_text() {
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nc\nx\ny\nd\n";
        let split = |t: &str| t.split('\n').map(str::to_string).collect::<Vec<_>>();
        let changes = changes_from_ops(&diff_lines(&split(old), &split(new)));
        assert_eq!(changes.len(), 2);
        assert_eq!(revert_change(old, new, &changes[0]), "a\nb\nc\nx\ny\nd\n");
        assert_eq!(revert_change(old, new, &changes[1]), "a\nB\nc\nd\n");
        // A deletion comes back; an added last line goes, newline and all.
        let deleted = Change {
            old: 1..2,
            new: 1..1,
        };
        assert_eq!(revert_change("a\nb\nc", "a\nc", &deleted), "a\nb\nc");
        let added = Change {
            old: 1..1,
            new: 1..3,
        };
        assert_eq!(revert_change("a", "a\nb\n", &added), "a");
        // CRLF on disk: the document's LF text comes back.
        let crlf = Change {
            old: 1..2,
            new: 1..2,
        };
        assert_eq!(revert_change("a\r\nb\r\n", "a\nB\n", &crlf), "a\nb\n");
    }

    #[test]
    fn parses_name_status() {
        let root = Path::new("/r");
        let e = parse_name_status(b"M\0src/a.rs\0R087\0old.txt\0new.txt\0D\0gone\0", root);
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].status, Status::Modified);
        assert_eq!(e[1].status, Status::Renamed);
        assert_eq!(e[1].path, root.join("new.txt"));
        assert_eq!(e[1].old_path, Some(root.join("old.txt")));
        assert_eq!(e[2].status, Status::Deleted);
    }

    /// "Amend Commit": the last commit's message, then the commit replaced
    /// with the index and a new message (one commit still).
    #[test]
    fn amends_the_last_commit() {
        let Some(t) = TestRepo::new(&[("a.txt", "a\n")]) else {
            return;
        };
        let repo = &t.repo;
        assert_eq!(repo.last_commit_message().as_deref(), Some("one"));
        let head = repo.head_id().unwrap();
        let branch = repo.branch().unwrap();
        assert!(repo.amend_at("other", &head, "wrong branch").is_err());
        assert!(repo.amend_at(&branch, "stale", "wrong commit").is_err());
        assert_eq!(repo.head_id(), Some(head));
        // The root commit's files, for "Changes from HEAD".
        let head = repo.head_changes().unwrap();
        assert_eq!(head.len(), 1);
        assert_eq!(head[0].path, repo.root.join("a.txt"));
        assert_eq!(head[0].status, Status::Added);
        t.write("a.txt", "b\n");
        t.git(&["add", "a.txt"]);
        repo.commit_amend("one, amended\n\nwith a body").unwrap();
        assert_eq!(repo.commit_count(), 1);
        assert_eq!(
            repo.last_commit_message().as_deref(),
            Some("one, amended\n\nwith a body")
        );
        assert_eq!(t.git(&["show", "HEAD:a.txt"]), "b\n");
        assert!(repo.status().unwrap().is_empty());
    }
}
