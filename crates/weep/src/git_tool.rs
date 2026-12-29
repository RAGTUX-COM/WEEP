//! The Git tool and the History tool in the panel (M4, batch 10:
//! `docs/fleet-probe.md`, ninth pass). The Git tool is two stacked blocks:
//! the commit message field, the Commit button, the "Changed files" header
//! with its checkbox and one 26 px row per changed file (status glyph, icon,
//! name, a checkbox for the index), then under a 2 px gap "Unsynced
//! commits", the Push button, the branch chip and the commits. The History
//! tool is a "Search commits" field, a filter row of three chips and the
//! same commit rows. Both read through `weep-git`.

mod commit_list;
mod file_actions;
mod file_row;
mod layout;
mod staging;
mod sync;
use file_row::file_caption;
pub(crate) use file_row::{show_revert, status_mark};
pub(crate) use staging::IndexEdit;
mod history_details;
use crate::assets::{file_icon, icon};
use crate::checkbox::{checkbox, CheckState};
use crate::focus_cycle::{self, FocusNext, FocusPrev};
use crate::input::{InputEvent, TextInput};
use crate::label::fitted;
use crate::scrollbar;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use commit_list::{commit_rows, CommitCursor, CommitList, Lane};
pub(crate) use commit_list::{CommitAction, CommitKey, GitEdit};
use gpui::{
    div, prelude::*, px, App, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, ScrollHandle, SharedString, Window,
};
use history_details::CommitDetails;
use layout::{Layout, Sections, SyncForm};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use weep_git::{Commit, MergeState, PullTarget, Repo, RevisionDiff, Status, StatusEntry};

#[derive(Clone, Debug)]
pub enum GitToolEvent {
    Stage(IndexEdit),
    /// Only the index changed. No file search or project reindex is needed.
    IndexChanged,
    /// A commit, merge or rebase may also have changed the files on disk.
    Changed,
    Diff {
        path: PathBuf,
        preview: bool,
    },
    CheckHead {
        path: PathBuf,
        preview: bool,
    },
    Revert(StatusEntry),
    FileMenu {
        path: PathBuf,
        at: crate::menu::Origin,
    },
    /// The Push button.
    Push,
    Publish(weep_git::BranchRow),
    SelectUpstream(String),
    /// The options button, at this window position: the workspace opens
    /// Fleet's menu ("Group by / Directory", "Amend Commit").
    Options(gpui::Point<gpui::Pixels>),
    /// "Pull & Push" and a branch chip's Pull.
    Pull {
        target: PullTarget,
        then_push: bool,
    },
    /// The branch chip, at this window position: the branches menu.
    Branches(gpui::Point<gpui::Pixels>),
    /// F4 on a row (Fleet's `navigate/edit`): the file itself in the
    /// editor, focused, not its diff (the keyboard probe).
    OpenFile(PathBuf),
}

/// The same directory (including the root) can appear in both trees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileGroup {
    Changes,
    Head,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum NavRow {
    File(FileGroup, PathBuf),
    Folder(FileGroup, PathBuf, Vec<PathBuf>),
}

impl NavRow {
    fn group(&self) -> FileGroup {
        match self {
            Self::File(group, _) | Self::Folder(group, ..) => *group,
        }
    }

    fn preview(&self, changes: &[StatusEntry]) -> Option<(FileGroup, &std::path::Path)> {
        match self {
            Self::Folder(..) => None,
            Self::File(FileGroup::Changes, path)
                if changes
                    .iter()
                    .any(|e| e.status == Status::Conflict && e.path == *path) =>
            {
                None
            }
            Self::File(group, path) => Some((*group, path)),
        }
    }

    fn parent(&self, before: &[Self]) -> Option<usize> {
        before.iter().rposition(|row| match row {
            Self::Folder(group, dir, files) if *group == self.group() => match self {
                Self::File(_, path) => files.contains(path),
                Self::Folder(_, child, _) => child.starts_with(dir),
            },
            _ => false,
        })
    }
}

/// The Git tool's stops besides the field and the list (`focus_cycle.rs`),
/// and where the two that open a menu were last laid out, for hanging the
/// menu under them when a key presses them.
struct GitStops {
    commit: FocusHandle,
    /// Continue, Skip and Abort.
    steps: [FocusHandle; 3],
    options: FocusHandle,
    check_all: FocusHandle,
    sync_toggle: FocusHandle,
    pull_push: FocusHandle,
    local: FocusHandle,
    local_push: FocusHandle,
    remote: FocusHandle,
    remote_pull: FocusHandle,
    push: FocusHandle,
    chip: FocusHandle,
    pull: FocusHandle,
    options_at: crate::list::Anchor,
    chip_at: Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

impl GitStops {
    fn new(cx: &mut App) -> GitStops {
        GitStops {
            commit: cx.focus_handle(),
            steps: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
            options: cx.focus_handle(),
            check_all: cx.focus_handle(),
            sync_toggle: cx.focus_handle(),
            pull_push: cx.focus_handle(),
            local: cx.focus_handle(),
            local_push: cx.focus_handle(),
            remote: cx.focus_handle(),
            remote_pull: cx.focus_handle(),
            push: cx.focus_handle(),
            chip: cx.focus_handle(),
            pull: cx.focus_handle(),
            options_at: crate::list::Anchor::default(),
            chip_at: Rc::default(),
        }
    }
}

/// What a tui stop does when a key presses it.
type Press = Box<dyn Fn(&mut GitTool, &mut Context<GitTool>)>;

/// Under a stop's last bounds, where a menu it opens hangs.
fn under(bounds: gpui::Bounds<gpui::Pixels>) -> gpui::Point<gpui::Pixels> {
    gpui::point(bounds.origin.x, bounds.bottom())
}

/// One row of the changed files grouped by directory (the options menu's
/// "Group by / Directory", M10 diff forms: Fleet's tool-03, tool-05): the
/// repository's folder first, its folders before its files, a chain of
/// folders holding one folder and no file shown as one row (`deep/er`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TreeRow {
    /// A folder: its path from the root (empty for the root), the label,
    /// its depth and the indices of the entries under it.
    Folder {
        dir: PathBuf,
        label: String,
        depth: usize,
        files: Vec<usize>,
    },
    /// An entry (an index into the list given), at its depth.
    File { ix: usize, depth: usize },
}

/// The rows of `entries` grouped by directory, `root` named `root_name`;
/// the folders in `folded` show without what is under them. Names sort
/// alphabetically, folders before files.
pub(crate) fn tree_rows(
    entries: &[&StatusEntry],
    root: &std::path::Path,
    root_name: &str,
    folded: &std::collections::HashSet<PathBuf>,
) -> Vec<TreeRow> {
    use std::collections::BTreeMap;
    // M10: no change, no rows (the root's row read "hunks 0 files").
    if entries.is_empty() {
        return Vec::new();
    }
    #[derive(Default)]
    struct Node {
        dirs: BTreeMap<String, Node>,
        files: Vec<(String, usize)>,
    }
    let mut top = Node::default();
    for (ix, e) in entries.iter().enumerate() {
        let rel = e.path.strip_prefix(root).unwrap_or(&e.path);
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .collect();
        let Some((name, dirs)) = parts.split_last() else {
            continue;
        };
        let mut node = &mut top;
        for d in dirs {
            node = node.dirs.entry(d.clone()).or_default();
        }
        node.files.push((name.clone(), ix));
    }
    fn count(node: &Node) -> Vec<usize> {
        let mut out: Vec<usize> = node.files.iter().map(|(_, ix)| *ix).collect();
        for d in node.dirs.values() {
            out.extend(count(d));
        }
        out
    }
    fn walk(
        node: &Node,
        dir: PathBuf,
        label: String,
        depth: usize,
        folded: &std::collections::HashSet<PathBuf>,
        out: &mut Vec<TreeRow>,
    ) {
        out.push(TreeRow::Folder {
            dir: dir.clone(),
            label,
            depth,
            files: count(node),
        });
        if folded.contains(&dir) {
            return;
        }
        for (name, child) in &node.dirs {
            // A chain of lone folders is one row.
            let (mut label, mut path, mut child) = (name.clone(), dir.join(name), child);
            while child.files.is_empty() && child.dirs.len() == 1 {
                let (next, grand) = child.dirs.iter().next().expect("one folder");
                label = format!("{label}/{next}");
                path = path.join(next);
                child = grand;
            }
            walk(child, path, label, depth + 1, folded, out);
        }
        let mut files = node.files.clone();
        files.sort();
        for (_, ix) in files {
            out.push(TreeRow::File {
                ix,
                depth: depth + 1,
            });
        }
    }
    let mut out = Vec::new();
    walk(
        &top,
        PathBuf::new(),
        root_name.to_string(),
        0,
        folded,
        &mut out,
    );
    out
}

/// "1 file", "3 files": a folder row's count (tool-05).
fn files_label(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

pub struct GitTool {
    repo: Option<Repo>,
    pub message: Entity<TextInput>,
    entries: Vec<StatusEntry>,
    branch: Option<String>,
    /// Display name and configured remote/ref come from the same Git row.
    upstream: Option<String>,
    remote: Option<(String, String)>,
    /// The repository has a remote.
    remotes: Vec<String>,
    /// Commits not on the upstream, or on any known remote before first push.
    unsynced: usize,
    commits: Vec<Commit>,
    /// The commits' parents, read for the tui skin's graph.
    parents: Parents,
    error: Option<String>,
    /// The merge or rebase that stopped (the git probe's merge-02,
    /// rebase-01): Continue and Abort stand in Commit's place, the field
    /// holds the subject of the commit merged or replayed, the conflicted
    /// files are a section of their own, and no checkbox shows while one
    /// is left.
    merge_state: Option<MergeState>,
    /// The row a click selected (Fleet's `git-tool-selected` shot).
    selected: Option<PathBuf>,
    /// A folder's row the keys selected instead (grouped by directory).
    selected_dir: Option<PathBuf>,
    selected_group: FileGroup,
    stops: GitStops,
    /// The options menu's state (M10 diff forms: Fleet's tool-01, -03..-06).
    pub options: GitOptions,
    head_open: Option<gpui::Task<()>>,
    writes: staging::GitWrites,
    file_anchor: crate::list::Anchor,
    /// The upstream side of "Unsynced commits" (tool-02).
    sync: SyncState,
    sections: Sections,
    /// A refresh is reading on the background executor; one asked for
    /// meanwhile runs after it.
    refreshing: bool,
    refresh_again: bool,
    focus_handle: FocusHandle,
    changes_scroll: ScrollHandle,
    scroll: ScrollHandle,
    /// Unsynced commits on a branch without an upstream.
    commits_scroll: ScrollHandle,
    local_cursor: CommitCursor,
    incoming_cursor: CommitCursor,
    focused_commits: Option<Lane>,
    /// The lower block's Pull & Push form, scrolled (Tab reveals its stops).
    sync_scroll: ScrollHandle,
    /// The tui skin's body in whole cells, as last laid out.
    tui_grid: Rc<std::cell::Cell<(usize, usize)>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's first visible row of the changed files and of the
    /// unsynced commits (rule 6: whole rows).
    tui_files: RowScroll,
    tui_commits: RowScroll,
}

impl EventEmitter<GitToolEvent> for GitTool {}

/// The options menu: "Group by / Directory" and "Amend Commit", each a
/// check; neither is kept past the session (estimate).
#[derive(Clone, Debug, Default)]
pub struct GitOptions {
    pub group_by_directory: bool,
    /// The folders closed with their chevron, by path from the root.
    folded: [std::collections::HashSet<PathBuf>; 2],
    amend: Option<AmendDraft>,
    before_operation: Option<String>,
}

#[derive(Clone, Debug)]
struct AmendDraft {
    previous: String,
    branch: String,
    commit: Commit,
    diff: Arc<RevisionDiff>,
    stale: bool,
}

fn check_amend_head(repo: &Repo, branch: &str, id: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        repo.branch().as_deref() == Some(branch)
            && repo.head_id().as_deref() == Some(id)
            && repo.operation().is_none(),
        "Git state changed. Review the current commit."
    );
    Ok(())
}

/// The worktree owns a path even in a folded directory. The explicit
/// "Show Changes From HEAD" action still exposes an overlapping original.
pub(crate) fn amend_only<'a>(
    diff: &RevisionDiff,
    changes: impl Iterator<Item = &'a StatusEntry>,
) -> Vec<usize> {
    let mut paths = std::collections::HashSet::new();
    for change in changes {
        if change.status == Status::Conflict {
            return Vec::new();
        }
        paths.insert(&change.path);
    }
    diff.entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| (!paths.contains(&e.path)).then_some(i))
        .collect()
}

impl GitOptions {
    pub fn amending(&self) -> bool {
        self.amend.is_some() && self.before_operation.is_none()
    }

    fn current_amend(&self) -> Option<&AmendDraft> {
        self.amend
            .as_ref()
            .filter(|draft| !draft.stale && self.before_operation.is_none())
    }

    /// Keep both the edited Amend message and the earlier draft. An abort
    /// can return to the same HEAD, even after several rebase stops.
    fn sync_drafts(
        &mut self,
        branch: Option<&str>,
        id: Option<&str>,
        was: Option<&MergeState>,
        now: Option<&MergeState>,
        typed: &str,
    ) -> Option<String> {
        if let Some(draft) = &mut self.amend {
            draft.stale =
                branch != Some(draft.branch.as_str()) || id != Some(draft.commit.id.as_str());
        }
        if was == now {
            return None;
        }
        if let Some(state) = now {
            self.before_operation
                .get_or_insert_with(|| typed.to_owned());
            Some(state.subject.clone())
        } else {
            self.before_operation.take()
        }
    }

    fn head_files(&self, changes: &[StatusEntry]) -> Vec<&StatusEntry> {
        let Some(draft) = self.current_amend() else {
            return Vec::new();
        };
        amend_only(&draft.diff, changes.iter())
            .into_iter()
            .map(|i| &draft.diff.entries[i])
            .collect()
    }

    fn tui_sections<'a>(
        &'a self,
        changes: &'a [StatusEntry],
    ) -> [(FileGroup, Vec<&'a StatusEntry>); 4] {
        let mut sections = [
            (FileGroup::Changes, Vec::new()),
            (FileGroup::Changes, Vec::new()),
            (FileGroup::Changes, Vec::new()),
            (FileGroup::Head, self.head_files(changes)),
        ];
        for entry in changes {
            sections[tui_section(entry)].1.push(entry);
        }
        sections
    }

    fn navigation(
        &self,
        changes: &[StatusEntry],
        root: &std::path::Path,
        skin: Skin,
    ) -> Vec<NavRow> {
        if skin == Skin::Tui {
            return self
                .tui_sections(changes)
                .into_iter()
                .flat_map(|(group, entries)| {
                    entries
                        .into_iter()
                        .map(move |e| NavRow::File(group, e.path.clone()))
                })
                .collect();
        }
        let shown: Vec<_> = changes.iter().collect();
        let grouped =
            self.group_by_directory && !shown.first().is_some_and(|e| e.status == Status::Conflict);
        let mut rows = Vec::new();
        for (group, entries) in [
            (FileGroup::Changes, shown),
            (FileGroup::Head, self.head_files(changes)),
        ] {
            if !grouped {
                rows.extend(entries.iter().map(|e| NavRow::File(group, e.path.clone())));
                continue;
            }
            let folded = &self.folded[group as usize];
            rows.extend(
                tree_rows(&entries, root, "", folded)
                    .into_iter()
                    .map(|row| match row {
                        TreeRow::Folder { dir, files, .. } => NavRow::Folder(
                            group,
                            dir,
                            files.into_iter().map(|i| entries[i].path.clone()).collect(),
                        ),
                        TreeRow::File { ix, .. } => NavRow::File(group, entries[ix].path.clone()),
                    }),
            );
        }
        rows
    }
}

/// "Unsynced commits" with an upstream (Fleet's tool-02): the commits HEAD
/// has that the upstream lacks under the local branch's chip, and those
/// it lacks under the upstream's; each chip opens and closes its list.
#[derive(Clone, Debug, Default)]
struct SyncState {
    publish: Option<weep_git::BranchRow>,
    behind: usize,
    push_elsewhere: bool,
    outgoing: Vec<Commit>,
    incoming: Vec<Commit>,
    /// The upstream's chip open (the local one starts open, it closed).
    closed_local: bool,
    open_remote: bool,
}

/// What the Git tool reads through `weep-git`: gathered off the UI thread,
/// as each `git` call takes seconds on a network share.
struct GitToolData {
    publish: Option<weep_git::BranchRow>,
    entries: Vec<StatusEntry>,
    branch: Option<String>,
    upstream: Option<String>,
    remote: Option<(String, String)>,
    push_elsewhere: bool,
    remotes: Vec<String>,
    unsynced: usize,
    commits: Vec<Commit>,
    /// Each commit's parents, for the tui skin's graph.
    parents: Parents,
    /// The merge or rebase that stopped.
    state: Option<MergeState>,
    behind: usize,
    outgoing: Vec<Commit>,
    incoming: Vec<Commit>,
}

pub(crate) fn sort_changes(entries: &mut [StatusEntry], root: &std::path::Path) {
    entries.sort_by_cached_key(|e| {
        let path = e.path.strip_prefix(root).unwrap_or(&e.path);
        (
            e.status != Status::Conflict,
            path.to_string_lossy().to_lowercase(),
        )
    });
}

impl GitToolData {
    fn load(repo: &Repo) -> GitToolData {
        let branch = repo.branch();
        let row = branch
            .as_deref()
            .and_then(|name| repo.current_branch_row(name));
        let ahead_behind = row.as_ref().and_then(|r| r.counts);
        let push_elsewhere = row.as_ref().is_some_and(|r| r.push_elsewhere);
        // A missing upstream has a configured name but no tracking counts.
        let remote = row.as_ref().and_then(|r| r.remote.clone());
        let upstream = row
            .as_ref()
            .filter(|r| r.counts.is_some())
            .and_then(|r| r.upstream.clone());
        let range = |r: &str| {
            upstream
                .as_ref()
                .and_then(|_| repo.history_of(Some(r), None, HISTORY_LIMIT).ok())
                .unwrap_or_default()
        };
        let commits = repo.history(None, HISTORY_LIMIT).unwrap_or_default();
        let remotes = repo.remote_names().unwrap_or_default();
        let publish = row.filter(|r| {
            !remotes.is_empty() && r.upstream.is_none() && r.remote.is_none() && !commits.is_empty()
        });
        let (unsynced, outgoing) = if let Some(ab) = ahead_behind {
            (ab.ahead, range("@{upstream}..HEAD"))
        } else if publish.is_some() {
            repo.unpublished_commits(HISTORY_LIMIT).unwrap_or_default()
        } else {
            (repo.commit_count(), Vec::new())
        };
        let incoming = range("HEAD..@{upstream}");
        let parents = parents_of(&commits);
        let mut entries = repo.status_entries().unwrap_or_default();
        sort_changes(&mut entries, &repo.root);
        GitToolData {
            publish,
            entries,
            branch,
            upstream,
            remote,
            push_elsewhere,
            remotes,
            unsynced,
            behind: ahead_behind.map_or(0, |ab| ab.behind),
            outgoing,
            incoming,
            commits,
            parents,
            state: repo.merge_state(),
        }
    }
}

impl Focusable for GitTool {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.message.read(cx).focus_handle(cx)
    }
}

/// The commits the History tool lists at most.
pub(crate) const HISTORY_LIMIT: usize = 200;

impl GitTool {
    pub fn new(repo: Option<Repo>, cx: &mut Context<Self>) -> Self {
        // Fleet's placeholder names its secondary Enter: Ctrl on Windows and
        // Linux, Command on macOS.
        let chord = crate::keymap::chord_text("Ctrl+Enter", "cmd-return");
        let placeholder = format!("Commit message, press {chord} to commit");
        let message = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx)
                .short_hints([
                    format!("Commit message ({chord})").into(),
                    "Commit message".into(),
                    "Message".into(),
                ])
                .multiline();
            input.pass_tab = true;
            input
        });
        cx.subscribe(&message, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Submit { .. } = event {
                this.commit(cx);
            }
        })
        .detach();
        cx.observe(&message, |_, _, cx| cx.notify()).detach();
        let mut tool = GitTool {
            repo,
            message,
            entries: Vec::new(),
            branch: None,
            upstream: None,
            remote: None,
            remotes: Vec::new(),
            unsynced: 0,
            commits: Vec::new(),
            parents: Parents::new(),
            error: None,
            merge_state: None,
            selected: None,
            selected_dir: None,
            selected_group: FileGroup::Changes,
            stops: GitStops::new(cx),
            options: GitOptions::default(),
            head_open: None,
            writes: Default::default(),
            file_anchor: Default::default(),
            sync: SyncState::default(),
            sections: Sections::default(),
            refreshing: false,
            refresh_again: false,
            focus_handle: cx.focus_handle(),
            changes_scroll: ScrollHandle::new(),
            scroll: ScrollHandle::new(),
            commits_scroll: ScrollHandle::new(),
            local_cursor: CommitCursor::new(cx),
            incoming_cursor: CommitCursor::new(cx),
            focused_commits: None,
            sync_scroll: ScrollHandle::new(),
            tui_grid: Rc::default(),
            tui_bars: Default::default(),
            tui_files: RowScroll::default(),
            tui_commits: RowScroll::default(),
        };
        tool.refresh(cx);
        tool
    }

    /// Reads the status, the branch, the unsynced count and the commits
    /// again, on the background executor; the tool shows them once they
    /// have landed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.refreshing {
            self.refresh_again = true;
            return;
        }
        if self.writing() {
            return;
        }
        let generation = self.writes.generation;
        self.refreshing = true;
        cx.spawn(async move |this, cx| {
            let data = cx
                .background_spawn(async move { GitToolData::load(&repo) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if generation == this.writes.generation {
                    this.apply(data, cx);
                } else {
                    this.refreshing = false;
                    this.refresh_again = false;
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn apply(&mut self, data: GitToolData, cx: &mut Context<Self>) {
        // The entries replaced are freed off the main thread: with an
        // untracked build folder they are every file in it.
        let old = std::mem::replace(&mut self.entries, data.entries);
        cx.background_spawn(async move { drop(old) }).detach();
        if self.branch != data.branch || self.upstream != data.upstream {
            self.local_cursor.id = None;
            self.incoming_cursor.id = None;
            self.sync.closed_local = false;
            self.sync.open_remote = false;
        }
        self.sync.publish = data.publish;
        self.branch = data.branch;
        self.upstream = data.upstream;
        self.remote = data.remote;
        self.sync.push_elsewhere = data.push_elsewhere;
        self.remotes = data.remotes;
        self.unsynced = data.unsynced;
        self.commits = data.commits;
        self.parents = data.parents;
        self.sync.behind = data.behind;
        self.sync.outgoing = data.outgoing;
        self.sync.incoming = data.incoming;
        if let Some(text) = self.options.sync_drafts(
            self.branch.as_deref(),
            self.commits.first().map(|c| c.id.as_str()),
            self.merge_state.as_ref(),
            data.state.as_ref(),
            self.message.read(cx).text(),
        ) {
            self.message
                .update(cx, |m, cx| m.set_text_at_end(&text, cx));
        }
        self.merge_state = data.state;
        if self
            .selected
            .as_ref()
            .is_some_and(|s| !self.contains_file(self.selected_group, s))
        {
            self.selected = None;
        }
        self.refreshing = false;
        if std::mem::take(&mut self.refresh_again) {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// "Group by / Directory".
    pub fn set_group_by_directory(&mut self, on: bool, cx: &mut Context<Self>) {
        self.options.group_by_directory = on;
        cx.notify();
    }

    pub(crate) fn amend_diff(&self) -> Option<&Arc<RevisionDiff>> {
        Some(&self.options.current_amend()?.diff)
    }

    fn status_error(&self) -> Option<&str> {
        self.error.as_deref().or_else(|| {
            (self.options.amending() && self.amend_diff().is_none())
                .then_some("HEAD changed. Turn Amend Commit off and review the current commit.")
        })
    }

    pub(crate) fn cancel_head_check(&mut self) {
        self.head_open = None;
    }

    pub fn can_toggle_amend(&self) -> bool {
        !self.writing()
            && self.merge_state.is_none()
            && (self.options.amending() || (!self.commits.is_empty() && self.branch.is_some()))
    }

    pub fn set_amend(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.options.amending() || !self.can_toggle_amend() {
            return;
        }
        if let Some(draft) = self.options.amend.take() {
            self.message
                .update(cx, |m, cx| m.set_text_at_end(&draft.previous, cx));
            self.error = None;
            cx.notify();
            return;
        }
        let (Some(repo), Some(branch), Some(commit)) = (
            self.repo.clone(),
            self.branch.clone(),
            self.commits.first().cloned(),
        ) else {
            return;
        };
        let previous = self.message.read(cx).text().to_owned();
        if !self.begin_exclusive(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let id = commit.id.clone();
            let result = cx
                .background_spawn(async move {
                    let diff = Arc::new(repo.commit_diff(&id)?);
                    let message = repo
                        .last_commit_message()
                        .ok_or_else(|| anyhow::anyhow!("Cannot read the last commit message"))?;
                    check_amend_head(&repo, &branch, &id)?;
                    Ok::<_, anyhow::Error>((diff, message, branch))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_exclusive(cx);
                match result {
                    Ok(_) if this.message.read(cx).text() != previous => {
                        this.error =
                            Some("Message edited. Reopen Amend Commit to continue.".into());
                    }
                    Ok((diff, message, branch))
                        if this.branch.as_ref() == Some(&branch)
                            && this.commits.first().map(|c| &c.id) == Some(&commit.id)
                            && this.merge_state.is_none() =>
                    {
                        this.options.amend = Some(AmendDraft {
                            previous,
                            branch,
                            commit,
                            diff,
                            stale: false,
                        });
                        this.message
                            .update(cx, |m, cx| m.set_text_at_end(&message, cx));
                        this.error = None;
                    }
                    Ok(_) => this.error = Some("HEAD changed. Reopen Amend Commit.".into()),
                    Err(error) => {
                        this.fail(error, cx);
                        this.refresh(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_folder(&mut self, group: FileGroup, dir: PathBuf, cx: &mut Context<Self>) {
        self.cancel_head_check();
        let folded = &mut self.options.folded[group as usize];
        if !folded.remove(&dir) {
            folded.insert(dir);
        }
        cx.notify();
    }

    /// A folder row's checkbox: every file under it staged, or unstaged
    /// when all are.
    fn toggle_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.conflicts() > 0 {
            return;
        }
        let paths: std::collections::HashSet<_> = paths.into_iter().collect();
        let entries: Vec<_> = self
            .entries
            .iter()
            .filter(|e| paths.contains(&e.path))
            .cloned()
            .collect();
        if !entries.is_empty() {
            cx.emit(GitToolEvent::Stage(IndexEdit::toggle(entries)));
        }
    }

    pub fn needs_first_commit(&self) -> bool {
        self.branch.is_some() && self.upstream.is_none() && self.commits.is_empty()
    }

    /// Shows what a push or pull reported, or failed with.
    pub fn report(&mut self, result: Result<String, String>, cx: &mut Context<Self>) {
        self.error = result.err();
        cx.notify();
    }

    fn fail(&mut self, e: anyhow::Error, cx: &mut Context<Self>) {
        self.error = Some(format!("{e:#}"));
        cx.notify();
    }

    fn toggle(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter().find(|e| e.path == path) else {
            return;
        };
        if entry.status == Status::Conflict {
            self.open_git_file(FileGroup::Changes, path, false, cx);
        } else if self.conflicts() == 0 {
            cx.emit(GitToolEvent::Stage(IndexEdit::toggle(vec![entry.clone()])));
        }
    }

    fn toggle_all(&mut self, cx: &mut Context<Self>) {
        if self.conflicts() == 0 && !self.entries.is_empty() {
            cx.emit(GitToolEvent::Stage(IndexEdit::toggle(self.entries.clone())));
        }
    }

    /// How many files are conflicted still.
    fn conflicts(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.status == Status::Conflict)
            .count()
    }

    /// Fleet's Continue, Skip and Abort, each at once with no dialog
    /// (merge-19, merge-22, rebase-04). Continue commits a merge with the
    /// field's text.
    fn step(&mut self, step: Step, cx: &mut Context<Self>) {
        let (Some(repo), Some(state)) = (self.repo.clone(), self.merge_state.clone()) else {
            return;
        };
        if !self.steps().contains(&(step, true)) || !self.begin_exclusive(cx) {
            return;
        }
        let message = self.message.read(cx).text().trim().to_string();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    anyhow::ensure!(
                        repo.merge_state() == Some(state),
                        "The Git operation changed. Review it and try again."
                    );
                    match step {
                        Step::Continue => repo.continue_operation(&message),
                        Step::Skip => repo.skip_operation(),
                        Step::Abort => repo.abort_operation(),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_exclusive(cx);
                match result {
                    Ok(_) => this.error = None,
                    Err(e) => this.fail(e, cx),
                }
                cx.emit(GitToolEvent::Changed);
            });
        })
        .detach();
    }

    /// The buttons of a stopped operation with whether each is enabled:
    /// Continue (not while a conflict is left), Skip in a rebase, Abort.
    fn steps(&self) -> Vec<(Step, bool)> {
        let Some(state) = &self.merge_state else {
            return Vec::new();
        };
        let mut steps = vec![(Step::Continue, self.conflicts() == 0)];
        if state.can_skip() {
            steps.push((Step::Skip, true));
        }
        steps.push((Step::Abort, true));
        steps
    }

    /// The field holds a message and the index a change (amending, the
    /// message alone).
    fn can_commit(&self, cx: &App) -> bool {
        !self.writing()
            && self.merge_state.is_none()
            && self.conflicts() == 0
            && !self.message.read(cx).text().trim().is_empty()
            && match &self.options.amend {
                Some(_) => self.amend_diff().is_some(),
                None => self.entries.iter().any(|e| e.staged),
            }
    }

    /// The commit button's word.
    fn commit_label(&self) -> &'static str {
        if self.options.amending() {
            "Amend Commit"
        } else {
            "Commit"
        }
    }

    /// A rebase in progress hides "Unsynced commits" (the git probe's
    /// rebase-01).
    fn rebasing(&self) -> bool {
        self.merge_state
            .as_ref()
            .is_some_and(|s| s.operation == weep_git::Operation::Rebase)
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let draft = self.message.read(cx).text().to_owned();
        let message = draft.trim().to_owned();
        let amend = self
            .options
            .amend
            .as_ref()
            .map(|draft| (draft.branch.clone(), draft.commit.id.clone()));
        if !self.begin_exclusive(cx) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    anyhow::ensure!(
                        repo.operation().is_none(),
                        "A Git operation started. Review it before committing."
                    );
                    match amend {
                        Some((branch, id)) => repo.amend_at(&branch, &id, &message),
                        None => repo.commit(&message),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.end_exclusive(cx);
                match result {
                    Ok(()) => {
                        let amended = this.options.amend.take();
                        if this.message.read(cx).text() == draft {
                            let next = amended.map(|d| d.previous).unwrap_or_default();
                            this.message
                                .update(cx, |m, cx| m.set_text_at_end(&next, cx));
                        }
                        this.error = None;
                        cx.emit(GitToolEvent::Changed);
                    }
                    Err(e) => {
                        this.fail(e, cx);
                        this.refresh(cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// A button of a stopped merge or rebase, with Fleet's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Continue,
    Skip,
    Abort,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Continue => "Continue",
            Step::Skip => "Skip",
            Step::Abort => "Abort",
        }
    }
}

/// The tui skin's section of a changed file: the conflicts, the changes,
/// the unversioned files.
fn tui_section(entry: &StatusEntry) -> usize {
    match entry.status {
        Status::Conflict => 0,
        Status::Untracked => 2,
        _ => 1,
    }
}

/// The glyph and colour Fleet puts before a changed file's name.
pub(crate) fn status_glyph(status: Status, theme: &Theme) -> (&'static str, gpui::Hsla) {
    match status {
        Status::Added => ("+", theme.icon_green),
        Status::Untracked => ("?", theme.icon_green),
        Status::Modified | Status::Renamed => ("●", theme.icon_blue),
        Status::Deleted => ("−", theme.icon_red),
        Status::Recreated => ("±", theme.icon_yellow),
        Status::Conflict => ("!", theme.icon_yellow),
        Status::Ignored => ("", theme.text_secondary),
    }
}

pub(crate) fn status_text_color(status: Status, theme: &Theme, skin: Skin) -> gpui::Hsla {
    match status {
        Status::Added | Status::Untracked => theme.git_added_text,
        Status::Modified | Status::Renamed | Status::Recreated => theme.git_modified_text,
        Status::Deleted if skin == Skin::Fleet => theme.text_primary,
        Status::Deleted => theme.git_deleted_text,
        Status::Conflict => theme.git_conflict_text,
        Status::Ignored => theme.text_secondary,
    }
}

impl CheckState {
    /// The checkbox of these files (one row, or a header over several):
    /// checked when the index holds all of their changes, empty when none,
    /// half when part. A file with single changes staged is part (seen on
    /// a screen: it showed checked, and a click unstaged it all).
    pub(crate) fn of<'a>(entries: impl IntoIterator<Item = &'a StatusEntry>) -> CheckState {
        let (mut any, mut full, mut n) = (false, true, 0);
        for e in entries {
            any |= e.staged;
            full &= e.fully_staged();
            n += 1;
        }
        match (any, full) {
            _ if n == 0 => CheckState::Off,
            (_, true) => CheckState::All,
            (true, false) => CheckState::Some,
            (false, false) => CheckState::Off,
        }
    }

    /// The tui skin's mark.
    pub(crate) fn mark(self) -> &'static str {
        match self {
            CheckState::Off => "[ ]",
            CheckState::Some => "[-]",
            CheckState::All => "[x]",
        }
    }
}

impl GitTool {
    /// The repository folder's name, the grouped tree's root row.
    fn root_name(&self) -> String {
        self.repo
            .as_ref()
            .and_then(|r| r.root.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    fn contains_file(&self, group: FileGroup, path: &std::path::Path) -> bool {
        match group {
            FileGroup::Changes => self.entries.iter().any(|e| e.path == path),
            FileGroup::Head => self
                .options
                .head_files(&self.entries)
                .iter()
                .any(|e| e.path == path),
        }
    }

    fn nav_rows(&self, cx: &App) -> Vec<NavRow> {
        let root = self
            .repo
            .as_ref()
            .map(|r| r.root.as_path())
            .unwrap_or_else(|| std::path::Path::new(""));
        self.options
            .navigation(&self.entries, root, Skin::current(cx))
    }

    fn selected_row(&self, cx: &App) -> Option<NavRow> {
        let rows = self.nav_rows(cx);
        let ix = self.nav_cursor(&rows)?;
        rows.into_iter().nth(ix)
    }

    fn nav_cursor(&self, rows: &[NavRow]) -> Option<usize> {
        rows.iter().position(|r| {
            r.group() == self.selected_group
                && match r {
                    NavRow::File(_, p) => self.selected.as_ref() == Some(p),
                    NavRow::Folder(_, d, _) => self.selected_dir.as_ref() == Some(d),
                }
        })
    }

    fn tui_heights(&self, cx: &App) -> (usize, usize) {
        tui_list_heights(
            self.tui_grid.get().1,
            self.message.read(cx).visible_lines(),
            self.status_error().is_some(),
        )
    }

    /// The stops Tab walks, in Fleet's order (the keyboard probe's
    /// `v-gtabs`): the field, Commit when it can commit (Continue, Skip,
    /// Abort when enabled), the options button, the list, the header's
    /// check box, then the lower block's chips and buttons. Fleet's AI
    /// icon has no WEEP counterpart. The tui skin's own order follows its
    /// rows: the field, its buttons, the options, the list, the chip.
    fn focus_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let st = &self.stops;
        let mut out = vec![self.message.read(cx).focus_handle(cx)];
        let steps = self.steps();
        if steps.is_empty() {
            if self.can_commit(cx) {
                out.push(st.commit.clone());
            }
        } else {
            for (step, enabled) in steps {
                if enabled {
                    out.push(st.steps[step as usize].clone());
                }
            }
        }
        let rebasing = self.rebasing();
        if Skin::current(cx) == Skin::Tui {
            if self.can_push() && !self.needs_first_commit() {
                out.push(st.push.clone());
            }
            if self.upstream.is_some() && !rebasing {
                out.push(st.pull.clone());
            }
            out.push(st.options.clone());
            out.push(self.focus_handle.clone());
            out.push(st.chip.clone());
            if !self.commits.is_empty() {
                out.push(self.local_cursor.focus.clone());
            }
            return out;
        }
        out.push(st.options.clone());
        out.push(self.focus_handle.clone());
        if self.conflicts() == 0 && !self.entries.is_empty() {
            out.push(st.check_all.clone());
        }
        if rebasing {
            return out;
        }
        match self.sections {
            Sections::All => {}
            Sections::Changes => {
                out.push(st.sync_toggle.clone());
                return out;
            }
            Sections::Commits => out = vec![st.sync_toggle.clone()],
        }
        out.extend(self.sync_stops());
        out
    }

    fn sync_stops(&self) -> Vec<FocusHandle> {
        let st = &self.stops;
        let mut out = Vec::new();
        if self.upstream.is_some() {
            out.push(st.pull_push.clone());
            if !self.sync.outgoing.is_empty() {
                out.push(st.local.clone());
            }
            if self.can_push() {
                out.push(st.local_push.clone());
            }
            if !self.sync.visible(Lane::Outgoing).is_empty() {
                out.push(self.local_cursor.focus.clone());
            }
            if !self.sync.incoming.is_empty() {
                out.push(st.remote.clone());
            }
            out.push(st.remote_pull.clone());
            if !self.sync.visible(Lane::Incoming).is_empty() {
                out.push(self.incoming_cursor.focus.clone());
            }
        } else if self.sync.publish.is_some() {
            out.push(st.remote.clone());
            out.push(st.push.clone());
            if !self.sync.outgoing.is_empty() {
                out.push(st.local.clone());
            }
            if !self.sync.visible(Lane::Outgoing).is_empty() {
                out.push(self.local_cursor.focus.clone());
            }
        } else {
            out.push(st.push.clone());
            out.push(st.chip.clone());
            if !self.commits.is_empty() {
                out.push(self.local_cursor.focus.clone());
            }
        }
        out
    }

    fn step_focus(&self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        focus_cycle::step(&self.focus_stops(cx), forward, window, cx);
        if self.changes_scroll.max_offset().y > px(0.)
            && (self.focus_handle.is_focused(window) || self.stops.check_all.is_focused(window))
        {
            self.changes_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn focus_next(&mut self, _: &FocusNext, window: &mut Window, cx: &mut Context<Self>) {
        self.step_focus(true, window, cx);
    }

    fn focus_prev(&mut self, _: &FocusPrev, window: &mut Window, cx: &mut Context<Self>) {
        self.step_focus(false, window, cx);
    }

    pub fn options_anchor(&self) -> crate::list::Anchor {
        self.stops.options_at.clone()
    }

    fn press_options(&mut self, cx: &mut Context<Self>) {
        let at = self.stops.options_at.at(Default::default());
        cx.emit(GitToolEvent::Options(at));
    }

    /// The branch chip pressed by a key: its menu under it.
    fn press_chip(&mut self, cx: &mut Context<Self>) {
        let at = under(self.stops.chip_at.get());
        cx.emit(GitToolEvent::Branches(at));
    }
}

/// There is always a first header, even when only HEAD has files.
fn changed_file_item(ix: usize, conflicts: usize, group: FileGroup) -> usize {
    ix + 1 + usize::from(group == FileGroup::Head || (conflicts > 0 && ix >= conflicts))
}

fn file_height(m: &Metrics) -> f32 {
    m.git_row - m.git_rows_gap
}

fn compact_caption(ix: usize, file: &StatusEntry, theme: &Theme, m: &Metrics) -> gpui::AnyElement {
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    let description = match &file.old_path {
        Some(old) => format!("{} ({})", file.path.display(), old.display()),
        None if file.status == Status::Recreated => {
            format!("{} · Deletion staged", file.path.display())
        }
        None => file.path.display().to_string(),
    };
    div()
        .id(("git-caption", ix))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(m.git_rows_gap))
        .overflow_hidden()
        .tooltip(crate::tooltip::Tooltip::text(description))
        .child(status_mark(file.status, theme, m).w(px(m.icon_size)))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_color(status_text_color(file.status, theme, Skin::Fleet))
                .child(fitted(name.into_owned())),
        )
        .into_any_element()
}

fn git_row_shift(top: f32, row: f32, height: f32) -> f32 {
    let margin = if height >= 4. * row { 2. * row } else { 0. };
    focus_cycle::reveal_shift(top - margin, top + row + margin, 0., height)
}

fn reveal_git_row(scroll: &ScrollHandle, ix: usize) {
    if let Some(row) = scroll.bounds_for_item(ix) {
        let viewport = scroll.bounds();
        let mut offset = scroll.offset();
        let top = row.top() + offset.y - viewport.top();
        let shift = git_row_shift(
            top.into(),
            row.size.height.into(),
            viewport.size.height.into(),
        );
        offset.y = (offset.y + px(shift)).clamp(-scroll.max_offset().y, px(0.));
        scroll.set_offset(offset);
    }
    scroll.scroll_to_item(ix);
}

fn tui_list_heights(height: usize, message: usize, error: bool) -> (usize, usize) {
    let rows = height.saturating_sub(2 + message + usize::from(error));
    (rows.div_ceil(2), rows / 2)
}

fn tui_file_item(ix: usize, counts: impl Iterator<Item = usize>) -> (usize, usize) {
    let (mut row, mut total, mut files) = (ix, 0, 0);
    for count in counts.filter(|&n| n != 0) {
        row += usize::from(files <= ix);
        total += count + 1;
        files += count;
    }
    (row, total)
}

impl crate::list::ListKeys for GitTool {
    fn list_focus(&self) -> Option<FocusHandle> {
        Some(match self.focused_commits {
            Some(lane) => self.cursor(lane).focus.clone(),
            None => self.focus_handle.clone(),
        })
    }

    fn list_step(
        &self,
        at: Option<usize>,
        len: usize,
        mv: crate::list::Move,
        page: usize,
    ) -> Option<usize> {
        self.active_lane().step(at, len, mv, page)
    }

    fn list_len(&mut self, cx: &mut Context<Self>) -> usize {
        if self.focused_commits.is_some() {
            return self.visible_commits(cx).len();
        }
        self.nav_rows(cx).len()
    }
    fn list_page(&self, window: &Window, cx: &App) -> usize {
        if Skin::current(cx) == Skin::Tui {
            let (files, commits) = self.tui_heights(cx);
            return if self.focused_commits.is_some() {
                commits
            } else {
                files
            }
            .max(1);
        }
        let m = Metrics::for_window(window, cx);
        if self.focused_commits.is_none() {
            return crate::list::page_rows(self.scroll.bounds().size.height, file_height(&m));
        }
        let scroll = if self.has_sync_rows() {
            &self.sync_scroll
        } else {
            &self.commits_scroll
        };
        crate::list::page_rows(scroll.bounds().size.height, m.history_commit_height)
    }
    fn list_cursor(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        if self.focused_commits.is_some() {
            let id = self.selected_id()?;
            return self.visible_commits(cx).iter().position(|c| c.id == id);
        }
        let rows = self.nav_rows(cx);
        self.nav_cursor(&rows)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return self.move_commit(ix, cx);
        }
        let rows = self.nav_rows(cx);
        let Some(row) = rows.get(ix) else {
            return;
        };
        if self.nav_cursor(&rows) != Some(ix) {
            self.head_open = None;
            if let Some((group, path)) = row.preview(&self.entries) {
                self.open_git_file(group, path.to_owned(), true, cx);
            }
        }
        self.selected_group = row.group();
        match row {
            NavRow::File(_, p) => {
                self.selected = Some(p.clone());
                self.selected_dir = None;
            }
            NavRow::Folder(_, d, _) => {
                self.selected = None;
                self.selected_dir = Some(d.clone());
            }
        }
        if Skin::current(cx) == Skin::Tui {
            let sections = self.options.tui_sections(&self.entries);
            let (row, total) = tui_file_item(ix, sections.iter().map(|(_, files)| files.len()));
            let (visible, _) = self.tui_heights(cx);
            crate::file_tree::reveal_rows(&mut self.tui_files, Some(row), total, visible);
        } else {
            reveal_git_row(
                &self.scroll,
                changed_file_item(ix, self.conflicts(), row.group()),
            );
        }
        cx.notify();
    }
    /// Left closes a folder's row, or goes up to its folder.
    fn list_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return;
        }
        let rows = self.nav_rows(cx);
        let Some(ix) = self.nav_cursor(&rows) else {
            return;
        };
        if let NavRow::Folder(group, dir, _) = &rows[ix] {
            if !self.options.folded[*group as usize].contains(dir) {
                self.toggle_folder(*group, dir.clone(), cx);
                return;
            }
        }
        if let Some(at) = rows[ix].parent(&rows[..ix]) {
            self.list_set_cursor(at, window, cx);
        }
    }
    /// Right opens a folder's row.
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return;
        }
        if let Some(NavRow::Folder(group, dir, _)) = self.selected_row(cx) {
            if self.options.folded[group as usize].contains(&dir) {
                self.toggle_folder(group, dir, cx);
            }
        }
    }
    /// Enter: the Changed Files tab on the file, focused (Fleet's Enter,
    /// `fixes/f23-git-enter.png`); a folder opens or closes.
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return self.open_selected(true, cx);
        }
        match self.selected_row(cx) {
            Some(NavRow::File(group, path)) => self.open_git_file(group, path, false, cx),
            Some(NavRow::Folder(group, dir, _)) => self.toggle_folder(group, dir, cx),
            None => {}
        }
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            self.commit_menu(window, cx);
        } else if let Some(NavRow::File(FileGroup::Changes, path)) = self.selected_row(cx) {
            self.keyboard_file_menu(path, window, cx);
        } else {
            cx.propagate();
        }
    }
    fn list_open_in_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_confirm(window, cx);
    }
    fn list_select(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            self.open_selected(false, cx);
        } else {
            cx.propagate();
        }
    }
    /// Space stages the file or unstages it (the keyboard probe), a
    /// folder's files all at once.
    fn list_toggle(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return self.open_selected(false, cx);
        }
        if self.conflicts() > 0 {
            return;
        }
        match self.selected_row(cx) {
            Some(NavRow::File(FileGroup::Changes, path)) => self.toggle(path, cx),
            Some(NavRow::Folder(FileGroup::Changes, _, paths)) => self.toggle_files(paths, cx),
            _ => {}
        }
    }
    /// F4 opens the file itself, not its diff (the keyboard probe).
    fn list_navigate_edit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.focused_commits.is_some() {
            return self.open_selected(true, cx);
        }
        if let Some(NavRow::File(group, path)) = self.selected_row(cx) {
            self.head_open = None;
            match group {
                FileGroup::Changes => cx.emit(GitToolEvent::OpenFile(path)),
                FileGroup::Head => cx.emit(CommitAction::Edit(GitEdit::Working(path))),
            }
        }
    }
}

/// GPUI otherwise multiplies line events by the text line height. Pixel
/// deltas (precision trackpads) keep their native distance.
fn git_wheel_offset(delta: &gpui::ScrollDelta, y: f32, max: f32) -> Option<f32> {
    let gpui::ScrollDelta::Lines(lines) = delta else {
        return None;
    };
    if lines.y == 0. || max <= 0. {
        return None;
    }
    Some((y + lines.y * crate::theme::metrics::GIT_WHEEL_LINE).clamp(-max, 0.))
}

fn git_panel(theme: &Theme) -> gpui::Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .map(|d| theme.ui_text(d))
}

// Split the available height between whole sections. A multiline message
// or error shortens its list without pushing the other section down.
fn git_section(id: &'static str, outline: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        // Let the first field's focus ring extend above the scroll viewport.
        .pt(px(outline))
        .mt(px(-outline))
        .overflow_y_scroll()
}

pub(crate) fn with_git_wheel(list: gpui::Div, handle: &ScrollHandle) -> gpui::Div {
    list.when(cfg!(target_os = "windows"), |list| {
        // A sibling hears the wheel before the built-in scroll handler.
        let scroll = handle.clone();
        list.child(
            div()
                .absolute()
                .inset_0()
                .on_scroll(move |event, window, cx| {
                    let mut offset = scroll.offset();
                    if let Some(y) = git_wheel_offset(
                        &event.delta,
                        offset.y.into(),
                        scroll.max_offset().y.into(),
                    ) {
                        offset.y = px(y);
                        scroll.set_offset(offset);
                        window.refresh();
                        cx.stop_propagation();
                    }
                }),
        )
    })
}

/// The fade and thumb stay over the viewport, outside the rows that
/// keyboard navigation indexes and scrolls into view.
fn git_list(
    list: gpui::Stateful<gpui::Div>,
    bar: &'static str,
    handle: &ScrollHandle,
    theme: &Theme,
    m: &Metrics,
) -> gpui::Div {
    let rows = list.flex_1().px(px(m.panel_pad_x)).flex().flex_col();
    scrollbar::scrolling_list(rows, handle)
        .flex_1()
        .map(|list| with_git_wheel(list, handle))
        .child(scrollbar::list_fades(
            handle,
            theme,
            m,
            Some(px(m.panel_pad_x)),
        ))
        .child(scrollbar::scrollbar(
            bar,
            handle,
            m.scrollbar_thumb,
            theme,
            m,
        ))
}

impl Render for GitTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tui = Skin::current(cx) == Skin::Tui;
        self.focused_commits = if self.local_cursor.focus.is_focused(window) {
            Some(if !tui && self.has_sync_rows() {
                Lane::Outgoing
            } else {
                Lane::Local
            })
        } else if self.incoming_cursor.focus.is_focused(window) && !tui {
            Some(Lane::Incoming)
        } else {
            None
        };
        if tui {
            return self.render_tui(window, cx);
        }
        let tool = cx.entity();
        gpui::container_query(move |size, window, cx| {
            tool.update(cx, |this, cx| this.render_fleet(size, window, cx))
        })
        .size_full()
        .into_any_element()
    }
}

impl GitTool {
    fn render_fleet(
        &mut self,
        size: gpui::Size<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = cx.global::<Theme>().clone();
        let mut m = Metrics::for_git(window, cx);
        let form = if self.rebasing() {
            SyncForm::Rebase
        } else if self.sync.publish.is_some() {
            SyncForm::Publish
        } else if self.upstream.is_some() {
            SyncForm::Upstream
        } else {
            SyncForm::Local
        };
        let steps = self.steps();
        let widths: Vec<_> = steps
            .iter()
            .map(|(step, _)| theme.ui_text_width(step.label(), window).ceil())
            .collect();
        let layout = Layout::fit(
            size,
            form,
            &widths,
            self.entries.is_empty() && self.amend_diff().is_some_and(|d| !d.entries.is_empty()),
            self.status_error().is_some(),
            &mut m,
        );
        self.sections = match (layout.sections, self.sections) {
            (Sections::Changes, Sections::Commits) if !self.message.read(cx).is_focused(window) => {
                Sections::Commits
            }
            (Sections::Changes, Sections::All)
                if self.sync_stops().iter().any(|stop| stop.is_focused(window)) =>
            {
                Sections::Commits
            }
            _ => layout.sections,
        };
        if self.sections == Sections::All && self.stops.sync_toggle.is_focused(window) {
            self.focus_handle.focus(window, cx);
        }
        let mut panel = git_panel(&theme)
            .key_context("GitTool")
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev));
        if self.sections != Sections::Commits {
            panel = panel.child(self.render_changes(&layout, &steps, &theme, &m, window, cx));
        }
        if form == SyncForm::Rebase {
            return panel;
        }
        let divider = div()
            .h(px(m.git_split_gap))
            .mx(px(m.panel_pad_x))
            .flex_shrink_0()
            .bg(theme.background_primary);
        if self.sections != Sections::All {
            let toggle = self.sync_toggle(&theme, &m, window, cx);
            if self.sections == Sections::Changes {
                return panel.child(divider).child(toggle);
            }
            panel = panel.child(toggle);
        }
        let sync = if form == SyncForm::Local {
            self.render_publish(&theme, &m, window, cx)
        } else {
            self.render_sync(&theme, &m, &layout, window, cx)
        };
        panel
            .child(divider)
            .child(sync.when(self.sections == Sections::All, |s| s.min_h(px(layout.sync))))
    }

    fn render_changes(
        &self,
        layout: &Layout,
        steps: &[(Step, bool)],
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let entity = cx.entity();
        let input = self.message.read(cx);
        let focused = input.is_focused(window);
        let message_focus = input.focus_handle(cx);
        let field_height = layout.message_height(input.visible_lines(), m);
        let can_commit = self.can_commit(cx);
        let commit_label = if layout.narrow && self.options.amending() {
            "Amend"
        } else {
            self.commit_label()
        };
        let all = CheckState::of(&self.entries);
        let check_right = layout.check_right;
        let selected = self.selected.clone();
        let selection = if self.focus_handle.is_focused(window) {
            theme.list_bg_focused
        } else {
            theme.list_bg_selected
        };
        // The conflicted files first, a section of their own.
        let shown: Vec<&StatusEntry> = self.entries.iter().collect();
        let conflict_rows = self.conflicts();
        let merging = conflict_rows > 0;
        let indent = |depth: usize| px((depth as f32 * m.git_tree_indent).min(layout.indent_limit));
        // One changed file's row, `depth` folders in when grouped; the
        // last commit's files ("Changes from HEAD") have no checkbox.
        let file_row = |ix: usize, e: &StatusEntry, depth: usize, group: FileGroup| {
            {
                let with_box = group == FileGroup::Changes;
                let is_conflict = e.status == Status::Conflict;
                let path = e.path.clone();
                let toggle_path = e.path.clone();
                let open = entity.clone();
                let toggle = entity.clone();
                let is_selected =
                    self.selected_group == group && selected.as_ref() == Some(&e.path);
                div()
                    .id(ElementId::NamedInteger("git-row".into(), ix as u64))
                    .group("git-file")
                    .when(!merging && with_box, |row| {
                        self.with_file_menu(row, e, is_selected, cx)
                    })
                    .h(px(file_height(m)))
                    .mb(px(m.git_rows_gap))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .pl(indent(depth))
                    .rounded(px(m.popup_row_radius))
                    .when(is_selected, |d| d.bg(selection))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |event, window, cx| {
                        open.update(cx, |this, cx| {
                            this.selected_group = group;
                            this.selected = Some(path.clone());
                            this.selected_dir = None;
                            // M10: the row's tool takes the keys (Enter).
                            this.focus_handle.focus(window, cx);
                            this.open_git_file(
                                group,
                                path.clone(),
                                event.click_count() == 1 && !is_conflict,
                                cx,
                            );
                            cx.notify();
                        });
                    })
                    .child(if layout.narrow && !merging && with_box {
                        compact_caption(ix, e, theme, m)
                    } else {
                        file_caption(e, theme, m).into_any_element()
                    })
                    .when(!merging && with_box, |d| {
                        d.child(
                            self.row_actions(ix, e, layout.narrow, theme, m, cx)
                                .when(!is_selected, |d| {
                                    d.invisible().group_hover("git-file", |s| s.visible())
                                }),
                        )
                    })
                    .when(!merging && with_box, |d| {
                        d.child(
                            div().flex_shrink_0().pr(px(check_right)).child(
                                checkbox(
                                    ElementId::NamedInteger("git-check".into(), ix as u64),
                                    CheckState::of([e]),
                                    theme,
                                    m,
                                )
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    toggle
                                        .update(cx, |this, cx| this.toggle(toggle_path.clone(), cx))
                                }),
                            ),
                        )
                    })
                    .into_any_element()
            }
        };
        // A folder's row when grouped by directory (tool-05): a chevron
        // in the status glyph's place, the name, "N files" in secondary
        // text, and a checkbox over the files under it.
        let folder_row = |key: usize,
                          dir: PathBuf,
                          label: String,
                          depth: usize,
                          files: Vec<&StatusEntry>,
                          group: FileGroup| {
            let with_box = group == FileGroup::Changes;
            let open = !self.options.folded[group as usize].contains(&dir);
            let is_selected =
                self.selected_group == group && self.selected_dir.as_ref() == Some(&dir);
            let fold = entity.clone();
            let stage = entity.clone();
            let paths: Vec<PathBuf> = files.iter().map(|e| e.path.clone()).collect();
            let state = CheckState::of(files.iter().copied());
            div()
                .id(ElementId::NamedInteger("git-folder".into(), key as u64))
                .h(px(file_height(m)))
                .mb(px(m.git_rows_gap))
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(indent(depth))
                .rounded(px(m.popup_row_radius))
                .when(is_selected, |d| d.bg(selection))
                .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                .on_click(move |_, window, cx| {
                    fold.update(cx, |this, cx| {
                        this.selected_group = group;
                        this.selected = None;
                        this.selected_dir = Some(dir.clone());
                        this.focus_handle.focus(window, cx);
                        this.toggle_folder(group, dir.clone(), cx);
                    });
                })
                .child(
                    div()
                        .w(px(m.git_glyph_x + m.git_folder_chevron_shift))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .child(icon(
                            if open {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            theme.icon_primary,
                        )),
                )
                .child(
                    crate::label::name_and_detail(
                        label,
                        Some(fitted(files_label(files.len())).vanishing()),
                        false,
                        m.git_count_gap,
                        theme,
                    )
                    .ml(px(m.git_folder_name_gap)),
                )
                .when(!merging && with_box, |d| {
                    d.child(
                        div().flex_shrink_0().pr(px(check_right)).child(
                            checkbox(
                                ElementId::NamedInteger("git-folder-check".into(), key as u64),
                                state,
                                theme,
                                m,
                            )
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                let paths = paths.clone();
                                stage.update(cx, |this, cx| this.toggle_files(paths, cx));
                            }),
                        ),
                    )
                })
                .into_any_element()
        };
        let root_name = self.root_name();
        // A list of files as rows: grouped when the option is on (not
        // while a conflict is left: those stay a flat section of their own).
        let list = |entries: &[&StatusEntry], key: usize, group: FileGroup| {
            if !self.options.group_by_directory || merging {
                return entries
                    .iter()
                    .enumerate()
                    .map(|(ix, e)| file_row(key + ix, e, 0, group))
                    .collect::<Vec<_>>();
            }
            let root = self
                .repo
                .as_ref()
                .map(|r| r.root.clone())
                .unwrap_or_default();
            tree_rows(
                entries,
                &root,
                &root_name,
                &self.options.folded[group as usize],
            )
            .into_iter()
            .enumerate()
            .map(|(r, row)| match row {
                TreeRow::Folder {
                    dir,
                    label,
                    depth,
                    files,
                } => {
                    let files = files.iter().map(|&i| entries[i]).collect();
                    folder_row(key + r, dir, label, depth, files, group)
                }
                TreeRow::File { ix, depth } => file_row(key + ix, entries[ix], depth, group),
            })
            .collect()
        };
        let rows = list(&shown, 0, FileGroup::Changes);
        // A section's header: a 24 px row; "Resolve conflicts" has
        // Fleet's 12 px red circle with a white "!" before it.
        let section = |title: &'static str, short: &'static str, count: usize, alarm: bool| {
            div()
                .flex_shrink_0()
                .h(px(m.git_header_height))
                .pl(px(m.git_header_pad_x))
                .flex()
                .items_center()
                .rounded(px(m.popup_row_radius))
                .when(alarm, |d| {
                    d.child(
                        div()
                            .size(px(12. * m.zoom))
                            .mr(px(m.git_count_gap))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(theme.icon_red)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(9. * m.zoom))
                            .line_height(px(12. * m.zoom))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::white())
                            .child("!"),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_color(theme.text_primary)
                        .child(fitted(title).compact(Some(short.into()))),
                )
                .child(
                    div()
                        .ml(px(m.git_count_gap))
                        .flex_shrink_0()
                        .max_w(px(3. * m.icon_size))
                        .overflow_hidden()
                        .text_color(theme.text_secondary)
                        .child(fitted(count.to_string())),
                )
        };
        // While a conflict is left: its rows, then "Changed files" as a
        // second header in the list.
        let mut rows = rows;
        if merging {
            let others = rows.len() - conflict_rows;
            rows.insert(
                conflict_rows,
                section("Changed files", "Changes", others, false).into_any_element(),
            );
        }
        // Amending: "Changes from HEAD" and the last commit's files under
        // the changed ones, without checkboxes (tool-04).
        let head = self.options.head_files(&self.entries);
        if !head.is_empty() {
            rows.push(section("Changes from HEAD", "HEAD", head.len(), false).into_any_element());
            rows.extend(list(&head, rows.len().max(shown.len()), FileGroup::Head));
        }
        let count = self.entries.len();
        let commit_entity = entity.clone();
        let st = &self.stops;
        let options_focused = st.options.is_focused(window);
        let check_all_focused = st.check_all.is_focused(window);
        let options_at = st.options_at.clone();
        let options_entity = entity.clone();
        let header = if merging {
            section("Resolve conflicts", "Conflicts", conflict_rows, true)
        } else {
            let all_entity = entity.clone();
            let all_press = entity.clone();
            let check = focus_cycle::stop(
                checkbox("git-check-all", all, theme, m).on_click(move |_, _, cx| {
                    all_entity.update(cx, |this, cx| this.toggle_all(cx))
                }),
                &st.check_all,
                move |_, cx| all_press.update(cx, |this, cx| this.toggle_all(cx)),
            );
            section("Changed files", "Changes", count, false)
                .child(focus_cycle::reveal(&st.check_all))
                .child(div().flex_1())
                .child(
                    div()
                        .flex_shrink_0()
                        .ml(px(m.git_count_gap))
                        .pr(px(check_right))
                        .child(focus_cycle::check_ring(
                            check,
                            check_all_focused,
                            all != CheckState::Off,
                            theme,
                            m,
                        )),
                )
        };
        let rows_list = div()
            .id("git-rows")
            .track_focus(&self.focus_handle)
            .when(!check_all_focused, |d| {
                crate::list::keys(d.key_context(crate::list::context("GitChangedFiles")), cx)
            })
            .child(header.mb(px(m.git_rows_gap)).when(
                check_all_focused || (self.selected.is_none() && self.selected_dir.is_none()),
                |d| d.bg(theme.list_bg_selected),
            ))
            .children(rows);
        let rows_list = git_list(rows_list, "git-rows-bar", &self.scroll, theme, m)
            .flex_basis(px(0.))
            .min_h(px(layout.files))
            .mt(px(m.git_header_gap));
        let commit_press = entity.clone();
        let options_press = entity.clone();
        git_section("git-changes-section", m.focus_outline)
            .track_scroll(&self.changes_scroll)
            .when(self.sections == Sections::All && !self.rebasing(), |s| {
                s.min_h(px(layout.changes + m.focus_outline))
            })
            .child(focus_cycle::scrolls(&self.changes_scroll))
            .child(
                div()
                    .h(px(field_height))
                    .min_h(px(m.git_field_height))
                    .mt(px(m.git_field_top))
                    .px(px(m.panel_pad_x))
                    .child(focus_cycle::reveal(&message_focus))
                    .child(
                        crate::search_tool::frame(focused, window, theme, m)
                            .h_full()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .child(self.message.clone()),
                            ),
                    ),
            )
            // Commit and the filter button.
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.git_button_gap))
                    .px(px(m.panel_pad_x))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(layout.actions.gap))
                    .when(steps.is_empty(), |d| {
                        // Keep both states the same width when the stroke grows.
                        let pad = px(m.text_button_pad_x);
                        if !can_commit {
                            return d.child(
                                crate::dialog::disabled_button(
                                    "git-commit",
                                    commit_label.into(),
                                    theme,
                                    m,
                                )
                                .px(pad),
                            );
                        }
                        d.child(focus_cycle::stop(
                            crate::dialog::button(
                                "git-commit",
                                commit_label.into(),
                                crate::dialog::ButtonKind::Secondary,
                                st.commit.is_focused(window),
                                theme,
                                m,
                            )
                            .px(pad)
                            .active(move |s| s.bg(theme.button_secondary_bg_pressed))
                            .on_click(move |_, _, cx| {
                                commit_entity.update(cx, |this, cx| this.commit(cx))
                            }),
                            &st.commit,
                            move |_, cx| commit_press.update(cx, |this, cx| this.commit(cx)),
                        ))
                    })
                    // A stopped merge or rebase: Continue, Skip, Abort; a
                    // disabled one is its border alone.
                    .children(steps.iter().map(|&(step, enabled)| {
                        let entity = entity.clone();
                        let id = ElementId::Name(format!("git-{}", step.label()).into());
                        if !enabled {
                            return crate::dialog::disabled_button(
                                id,
                                step.label().into(),
                                theme,
                                m,
                            )
                            .px(px(layout.actions.pad));
                        }
                        let handle = &st.steps[step as usize];
                        let press = entity.clone();
                        focus_cycle::stop(
                            crate::dialog::button(
                                id,
                                step.label().into(),
                                crate::dialog::ButtonKind::Secondary,
                                handle.is_focused(window),
                                theme,
                                m,
                            )
                            .px(px(layout.actions.pad))
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |this, cx| this.step(step, cx))
                            }),
                            handle,
                            move |_, cx| press.update(cx, |this, cx| this.step(step, cx)),
                        )
                    }))
                    // The options button: Fleet's sliders (tool-01).
                    .child(focus_cycle::ring(
                        focus_cycle::stop(
                            div()
                                .id("git-options")
                                .relative()
                                .size(px(m.search_sliders_button))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(m.button_radius))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.ghost_hovered))
                                .on_click(move |event, _, cx| {
                                    let at = event.position();
                                    options_entity
                                        .update(cx, |_, cx| cx.emit(GitToolEvent::Options(at)));
                                })
                                .child(options_at.child())
                                .child(icon("weep/sliders", m.icon_size, theme.icon_primary)),
                            &st.options,
                            move |_, cx| {
                                options_press.update(cx, |this, cx| this.press_options(cx))
                            },
                        ),
                        options_focused,
                        m.button_radius,
                        theme,
                        m,
                    )),
            )
            .children(self.status_error().map(|e| {
                let message = SharedString::from(e.to_owned());
                div()
                    .id("git-error")
                    .flex_shrink_0()
                    .px(px(m.panel_pad_x))
                    .mt(px(m.git_button_gap))
                    .line_height(px(m.git_publish_line))
                    .text_color(theme.text_dangerous)
                    .min_w_0()
                    .overflow_hidden()
                    .tooltip(crate::tooltip::Tooltip::with_detail("Git", message.clone()))
                    .child(crate::label::wrapped(message, Some(2)))
            }))
            .child(focus_cycle::scrolls_end())
            .child(focus_cycle::scrolls(&self.scroll))
            .child(rows_list)
            .child(focus_cycle::scrolls_end())
    }
}

// ---- the History tool --------------------------------------------------------

impl GitTool {
    fn has_sync_rows(&self) -> bool {
        self.upstream.is_some() || self.sync.publish.is_some()
    }

    pub(crate) fn remotes(&self) -> &[String] {
        &self.remotes
    }

    pub(crate) fn publish_branch(&self) -> Option<&weep_git::BranchRow> {
        self.sync.publish.as_ref()
    }

    pub(crate) fn sync_branch(&self) -> Option<String> {
        self.branch.clone()
    }

    pub(crate) fn pull_target(&self) -> PullTarget {
        PullTarget {
            branch: self.branch.clone().unwrap_or_default(),
            remote: self.remote.clone(),
        }
    }

    fn pull_event(&self, then_push: bool) -> GitToolEvent {
        GitToolEvent::Pull {
            target: self.pull_target(),
            then_push,
        }
    }

    /// Upstream counts do not measure outstanding commits on a separate fork.
    pub fn can_push(&self) -> bool {
        self.upstream.is_none()
            || self.sync.push_elsewhere
            || self.unsynced > 0
            || !self.sync.outgoing.is_empty()
    }

    /// The repository again (after "Create Git Repository...").
    pub fn set_repo(&mut self, repo: Option<Repo>, cx: &mut Context<Self>) {
        self.repo = repo;
        self.refresh(cx);
    }
}

/// Which of the History tool's three filter chips was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryChip {
    Branch,
    Scope,
    Author,
}

#[derive(Clone, Debug)]
pub enum HistoryToolEvent {
    /// A chip was clicked: the workspace opens its menu with its top-left
    /// corner at this window position (under the chip, M10 git pass).
    Chip(HistoryChip, gpui::Point<gpui::Pixels>),
}

/// The author chip's choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorFilter {
    /// "me": the commits of `user.name` (history-04).
    Me(String),
    Named(String),
}

impl AuthorFilter {
    fn name(&self) -> &str {
        match self {
            AuthorFilter::Me(name) | AuthorFilter::Named(name) => name,
        }
    }

    /// The chip's label.
    fn label(&self) -> String {
        match self {
            AuthorFilter::Me(_) => "me".to_string(),
            AuthorFilter::Named(name) => name.clone(),
        }
    }
}

/// The path chip's recent scopes: `scope` first, once, at most ten.
fn remember_scope(recent: &mut Vec<Option<PathBuf>>, scope: Option<PathBuf>) {
    recent.retain(|s| *s != scope);
    recent.insert(0, scope);
    if recent.len() > 10 {
        // The root is the only way to clear the path filter.
        if let Some(oldest) = recent.iter().rposition(Option::is_some) {
            recent.remove(oldest);
        }
    }
}

fn branch_label(reference: &str) -> &str {
    reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/remotes/"))
        .unwrap_or(reference)
}

/// The path chip's label for the whole repository: `hunks (git root)`
/// (history-01).
pub fn git_root_label(root: &std::path::Path) -> String {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    format!("{name} (git root)")
}

pub struct HistoryTool {
    repo: Option<Repo>,
    pub search: Entity<TextInput>,
    /// `git/file-history`: only this file's commits.
    file: Option<PathBuf>,
    /// The checked-out branch, and the one the branch chip chose instead.
    branch: Option<String>,
    chosen_branch: Option<String>,
    /// The author chip's choice; None is "all users".
    author: Option<AuthorFilter>,
    /// The chip whose menu is open (drawn pressed, its chevron up).
    open_chip: Option<HistoryChip>,
    /// The path chip's "Recent" scopes, newest first; None is the whole
    /// repository, there from the start.
    recent_scopes: Vec<Option<PathBuf>>,
    /// Where each chip was last laid out (branch, path, author), for
    /// hanging its menu under it.
    chip_bounds: Rc<std::cell::Cell<[gpui::Bounds<gpui::Pixels>; 3]>>,
    log: weep_git::CommitLog,
    /// The commits' parents, read for the tui skin's graph.
    parents: Parents,
    /// A refresh is reading on the background executor; one asked for
    /// meanwhile runs after it.
    refreshing: bool,
    refresh_again: bool,
    cursor: CommitCursor,
    scroll: ScrollHandle,
    /// The tui skin's body in whole cells, as last laid out.
    tui_grid: Rc<std::cell::Cell<(usize, usize)>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's first visible commit (rule 6: whole rows).
    tui_scroll: RowScroll,
    details: Option<Entity<CommitDetails>>,
    details_grouped: bool,
    reveal_pending: bool,
    /// M12: the next list read reveals its first commit (a branch's tip).
    reveal_tip: bool,
    limit: usize,
    /// The three chips as stops (branch, path, author).
    chip_focus: [FocusHandle; 3],
}

impl EventEmitter<HistoryToolEvent> for HistoryTool {}

impl Focusable for HistoryTool {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

impl HistoryTool {
    pub fn new(repo: Option<Repo>, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new("Search commits", cx);
            input.pass_tab = true;
            input
        });
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Changed => this.filter_changed(cx),
            InputEvent::Submit { .. } => this.open_selected(false, cx),
            _ => {}
        })
        .detach();
        let mut tool = HistoryTool {
            repo,
            search,
            file: None,
            branch: None,
            chosen_branch: None,
            author: None,
            open_chip: None,
            recent_scopes: vec![None],
            chip_bounds: Rc::default(),
            log: Default::default(),
            parents: Parents::new(),
            refreshing: false,
            refresh_again: false,
            cursor: CommitCursor::new(cx),
            scroll: ScrollHandle::new(),
            tui_grid: Rc::default(),
            tui_bars: Default::default(),
            tui_scroll: RowScroll::default(),
            details: None,
            details_grouped: false,
            reveal_pending: false,
            reveal_tip: false,
            limit: HISTORY_LIMIT,
            chip_focus: [cx.focus_handle(), cx.focus_handle(), cx.focus_handle()],
        };
        tool.refresh(cx);
        tool
    }

    /// M12, Goto's commit rows: the whole repository's history on the
    /// checked-out branch, no search or author, read down to the commit
    /// (`index` is its place in HEAD's log), the commit washed and scrolled
    /// to. The row can then be opened from History.
    pub fn reveal_commit(&mut self, id: String, index: usize, cx: &mut Context<Self>) {
        self.unfilter(None, cx);
        self.limit = HISTORY_LIMIT.max(index + 1);
        self.cursor.id = Some(id);
        self.reveal_pending = true;
        self.refresh(cx);
    }

    /// M12, Goto's branch rows: the branch's log (the branch chip set to
    /// it), its tip washed, the branch never checked out (both IDEs'
    /// Search Everywhere, the live pass of 2026-12-07).
    pub fn reveal_branch(&mut self, branch: String, cx: &mut Context<Self>) {
        self.unfilter(Some(branch), cx);
        self.reveal_pending = true;
        self.reveal_tip = true;
        self.refresh(cx);
    }

    /// Once the chips change, even Enter during a slow log must not open
    /// a commit from the previous branch or file.
    fn reset_log(&mut self, cx: &mut Context<Self>) {
        self.log = Default::default();
        self.parents.clear();
        self.reveal_tip = false;
        self.limit = HISTORY_LIMIT;
        self.filter_changed(cx);
    }

    /// The whole repository on `branch` (None: the checked-out one), no
    /// search and no author.
    fn unfilter(&mut self, branch: Option<String>, cx: &mut Context<Self>) {
        self.reset_log(cx);
        self.search.update(cx, |s, cx| s.set_text("", cx));
        self.author = None;
        self.chosen_branch = branch;
        if self.file.is_some() {
            remember_scope(&mut self.recent_scopes, None);
            self.file = None;
        }
    }

    /// Where the revealed commit is among `ids` (the rows shown), and
    /// whether the list still has to scroll there (once only).
    fn reveal_target<'a>(
        revealed: Option<&str>,
        pending: &mut bool,
        mut ids: impl Iterator<Item = &'a str>,
    ) -> (Option<usize>, bool) {
        let Some(id) = revealed else {
            return (None, false);
        };
        let at = ids.position(|c| c == id);
        let scroll = at.is_some() && *pending;
        if scroll {
            *pending = false;
        }
        (at, scroll)
    }

    pub fn set_file(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        remember_scope(&mut self.recent_scopes, file.clone());
        if self.file != file {
            self.file = file;
            self.reset_log(cx);
        }
        self.refresh(cx);
    }

    /// The path chip's "Recent" section, newest first.
    pub fn recent_scopes(&self) -> &[Option<PathBuf>] {
        &self.recent_scopes
    }

    pub fn chosen_branch(&self) -> Option<&str> {
        self.chosen_branch.as_deref()
    }

    /// The branch chip's choice; None goes back to the checked-out branch.
    pub fn set_branch(&mut self, branch: Option<String>, cx: &mut Context<Self>) {
        if self.chosen_branch != branch {
            self.chosen_branch = branch;
            self.reset_log(cx);
        }
        self.refresh(cx);
    }

    /// The author chip's choice; None is every author.
    pub fn set_author(&mut self, author: Option<AuthorFilter>, cx: &mut Context<Self>) {
        self.author = author;
        self.filter_changed(cx);
    }

    /// The chip whose menu is open, or None once it closed.
    pub fn set_open_chip(&mut self, chip: Option<HistoryChip>, cx: &mut Context<Self>) {
        if self.open_chip != chip {
            self.open_chip = chip;
            cx.notify();
        }
    }

    /// The repository again (after "Create Git Repository...").
    pub fn set_repo(&mut self, repo: Option<Repo>, cx: &mut Context<Self>) {
        if self.repo.as_ref().map(|r| &r.root) != repo.as_ref().map(|r| &r.root) {
            self.unfilter(None, cx);
            self.branch = None;
            self.recent_scopes = vec![None];
        }
        self.repo = repo;
        self.refresh(cx);
    }

    /// Where a chip's menu hangs: its left edge under the chip's, 0.5
    /// under it (history-02..04).
    fn menu_anchor(&self, which: HistoryChip, cx: &App) -> Option<gpui::Point<gpui::Pixels>> {
        let ix = which as usize;
        let bounds = self.chip_bounds.get()[ix];
        if bounds.size.width <= px(0.) {
            return None;
        }
        let m = cx.global::<Metrics>();
        Some(gpui::point(
            bounds.origin.x,
            bounds.bottom() + px(m.filter_menu_top_gap),
        ))
    }

    /// Every author among the listed commits, for the chip's menu.
    pub fn authors(&self) -> Vec<String> {
        let mut authors: Vec<String> = self.log.commits.iter().map(|c| c.author.clone()).collect();
        authors.sort();
        authors.dedup();
        authors
    }

    /// Coalesce periodic refreshes without starving a slow file log. Only
    /// a different repository, branch, path or limit invalidates the reply.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        if self.refreshing {
            self.refresh_again = true;
            return;
        }
        self.refreshing = true;
        let chosen_branch = self.chosen_branch.clone();
        let file = self.file.clone();
        let limit = self.limit;
        let root = repo.root.clone();
        // A file's history (`--follow`) is drawn as one lane.
        let graph = file.is_none();
        cx.spawn(async move |this, cx| {
            let (chosen_branch, file, branch, log, parents) = cx
                .background_spawn(async move {
                    let branch = repo.branch();
                    let log = repo
                        .commit_log(chosen_branch.as_deref(), file.as_deref(), limit)
                        .unwrap_or_default();
                    let parents = if graph {
                        parents_of(&log.commits)
                    } else {
                        Parents::new()
                    };
                    (chosen_branch, file, branch, log, parents)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.refreshing = false;
                let again = std::mem::take(&mut this.refresh_again);
                if this.chosen_branch != chosen_branch
                    || this.file != file
                    || this.limit != limit
                    || this.repo.as_ref().is_none_or(|r| r.root != root)
                {
                    this.refresh(cx);
                    return;
                }
                this.branch = branch;
                if std::mem::take(&mut this.reveal_tip) {
                    this.cursor.id = log.commits.first().map(|c| c.id.clone());
                }
                this.log = log;
                this.parents = parents;
                this.clear_hidden_selection(cx);
                if again {
                    this.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl HistoryTool {
    /// The commits the search and the author chip leave.
    fn shown(&self, cx: &App) -> Vec<&Commit> {
        let query = self.search.read(cx).text().trim().to_lowercase();
        self.log
            .commits
            .iter()
            .filter(|c| commit_list::matches(c, &query, self.author.as_ref()))
            .collect()
    }

    /// Tab's stops: the field, the three chips, the commits.
    fn focus_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut out = vec![self.search.read(cx).focus_handle(cx)];
        out.extend(self.chip_focus.iter().cloned());
        out.push(self.cursor.focus.clone());
        if let Some(details) = self
            .details
            .as_ref()
            .filter(|_| Skin::current(cx) != Skin::Tui)
        {
            out.extend(details.read(cx).focus_stops());
        }
        out
    }

    fn branch_text(&self) -> &str {
        self.chosen_branch
            .as_deref()
            .map(branch_label)
            .or(self.branch.as_deref())
            .unwrap_or_default()
    }

    fn search_field(&self, cx: &mut Context<Self>) -> gpui::Div {
        crate::list::keys(
            div()
                .key_context(crate::list::context("HistorySearch"))
                .flex_1()
                .min_w_0()
                .h_full()
                .child(self.search.clone()),
            cx,
        )
    }

    fn focus_next(&mut self, _: &FocusNext, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.focus_stops(cx);
        focus_cycle::step(&stops, true, window, cx);
        cx.notify();
    }

    fn focus_prev(&mut self, _: &FocusPrev, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.focus_stops(cx);
        focus_cycle::step(&stops, false, window, cx);
        cx.notify();
    }

    /// A chip pressed by a key: its menu under it.
    fn press_chip(&mut self, which: HistoryChip, cx: &mut Context<Self>) {
        if let Some(at) = self.menu_anchor(which, cx) {
            cx.emit(HistoryToolEvent::Chip(which, at));
        }
    }
}

impl crate::list::ListKeys for HistoryTool {
    fn list_len(&mut self, cx: &mut Context<Self>) -> usize {
        self.shown(cx).len()
    }
    fn list_page(&self, window: &Window, cx: &App) -> usize {
        if Skin::current(cx) == Skin::Tui {
            return self.tui_visible_commits().max(1);
        }
        crate::list::page_rows(
            self.scroll.bounds().size.height,
            Metrics::for_window(window, cx).history_commit_height,
        )
    }
    fn list_cursor(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let id = self.cursor.id.as_deref()?;
        self.shown(cx).iter().position(|c| c.id == id)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.move_commit(ix, cx);
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_selected(true, cx);
    }
    fn list_open_in_tab(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_selected(true, cx);
    }
    fn list_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Space belongs to a multi-word query while the search field has focus.
        if self.search.read(cx).is_focused(window) {
            cx.propagate();
        } else {
            self.open_selected(false, cx);
        }
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_menu(window, cx);
    }
}

impl Render for HistoryTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_git(window, cx);
        let entity = cx.entity();
        let focused = self.search.read(cx).is_focused(window);
        let mut pending = std::mem::take(&mut self.reveal_pending);
        let shown = self.shown(cx);
        // M12: the commit Goto chose, washed as a selected row.
        let (revealed, scroll_to) = Self::reveal_target(
            self.cursor.id.as_deref(),
            &mut pending,
            shown.iter().map(|c| c.id.as_str()),
        );
        if let (Some(ix), true) = (revealed, scroll_to) {
            self.scroll.scroll_to_item(ix);
        }
        let commits = commit_rows(
            self,
            Lane::History,
            shown.into_iter(),
            &theme,
            &m,
            window,
            cx,
        );
        self.reveal_pending = pending;
        let scope: SharedString = match &self.file {
            Some(f) => f
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
                .into(),
            None => self
                .repo
                .as_ref()
                .map(|r| git_root_label(&r.root))
                .unwrap_or_default()
                .into(),
        };
        // A chip (M10 git pass, history-01..04): the label in
        // `text.tertiary`, the chevron in `icon.primary`; while its menu is
        // open a `ghostButton.off.background.hovered` box and the chevron up.
        let open_chip = self.open_chip;
        let chip_bounds = self.chip_bounds.clone();
        let chip_focus = self.chip_focus.clone();
        let chip = |which: HistoryChip, id: &'static str, label: SharedString| {
            let entity = entity.clone();
            let press = entity.clone();
            let open = open_chip == Some(which);
            let bounds = chip_bounds.clone();
            let handle = &chip_focus[which as usize];
            let focused = handle.is_focused(window);
            let chip = div()
                .id(id)
                .relative()
                .h(px(m.history_chip_height))
                .min_w(px(m.history_chip_pad_left
                    + m.history_chip_pad_right
                    + m.history_chip_icon_gap
                    + m.icon_size
                    + 2. * m.ui_font_size))
                .when(which == HistoryChip::Scope, |d| {
                    d.max_w(px(m.history_scope_max_width))
                })
                .pl(px(m.history_chip_pad_left))
                .pr(px(m.history_chip_pad_right))
                .flex()
                .items_center()
                .gap(px(m.history_chip_icon_gap))
                .rounded(px(m.history_chip_radius))
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(theme.text_tertiary)
                .cursor_pointer()
                .when(open, |d| d.bg(theme.ghost_hovered))
                .on_click(move |event, _, cx| {
                    entity.update(cx, |this, cx| {
                        let at = this.menu_anchor(which, cx).unwrap_or(event.position());
                        cx.emit(HistoryToolEvent::Chip(which, at));
                    });
                })
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            let mut all = bounds.get();
                            all[which as usize] = b;
                            bounds.set(all);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .child(crate::label::fitted(label)),
                )
                .child(div().flex_shrink_0().child(icon(
                    if open {
                        "expui/general/chevronUp"
                    } else {
                        "expui/general/chevronDown"
                    },
                    m.icon_size,
                    theme.icon_primary,
                )));
            focus_cycle::ring(
                focus_cycle::stop(chip, handle, move |_, cx| {
                    press.update(cx, |this, cx| this.press_chip(which, cx))
                }),
                focused,
                m.history_chip_radius,
                &theme,
                &m,
            )
        };
        let branch_label: SharedString = self.branch_text().to_owned().into();
        let author_label: SharedString = self
            .author
            .as_ref()
            .map(AuthorFilter::label)
            .unwrap_or_else(|| "all users".to_string())
            .into();
        let commits = crate::list::keys(
            div()
                .id("history-commits")
                .key_context(crate::list::context("HistoryCommits"))
                .track_focus(&self.cursor.focus)
                .children(commits),
            cx,
        );
        let commits = git_list(commits, "history-commits-bar", &self.scroll, &theme, &m)
            .flex_basis(px(0.))
            .mt(px(m.history_rows_gap))
            .min_h(px(m.history_commit_line));
        let history = git_section("history-list-section", m.focus_outline)
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.git_field_top))
                    .px(px(m.panel_pad_x))
                    .child(
                        crate::search_tool::frame(focused, window, &theme, &m)
                            .h(px(m.git_field_height))
                            .gap(px(m.popup_row_icon_gap))
                            .child(icon(
                                "expui/general/search",
                                m.icon_size,
                                theme.icon_secondary,
                            ))
                            .child(self.search_field(cx)),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .mt(px(m.history_filter_gap))
                    .h(px(m.git_header_height))
                    .px(px(m.panel_pad_x + m.git_header_pad_x))
                    .flex()
                    .items_center()
                    .gap(px(m.history_chip_gap))
                    .ml(px(m.history_chip_x))
                    .child(chip(HistoryChip::Branch, "history-branch", branch_label))
                    .child(chip(HistoryChip::Scope, "history-scope", scope))
                    .child(chip(HistoryChip::Author, "history-author", author_label)),
            )
            .child(commits);
        git_panel(&theme)
            .key_context("HistoryTool")
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .child(history)
            .when_some(self.details.clone(), |d, details| {
                d.child(div().flex_1().min_h_0().child(details))
            })
            .into_any_element()
    }
}

// ---- the tui skin ------------------------------------------------------------

/// A changed file's status as one letter, as the Files tool marks it.
fn status_letter(status: Status) -> &'static str {
    match status {
        Status::Added => "A",
        Status::Untracked => "?",
        Status::Modified => "M",
        Status::Renamed => "R",
        Status::Deleted => "D",
        Status::Recreated => "±",
        Status::Conflict => "U",
        Status::Ignored => "!",
    }
}

/// `text` in at most `cols` cells, cut with `…`.
fn fit_cols(text: &str, cols: usize) -> String {
    if text.chars().count() <= cols {
        return text.to_string();
    }
    if cols == 0 {
        return String::new();
    }
    let mut out: String = text.chars().take(cols - 1).collect();
    out.push('…');
    out
}

/// A commit's day as the tui rows print it, in six cells: `Nov 01`.
fn short_date(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let date = iso.split('T').next().unwrap_or(iso);
    let mut parts = date.split('-').skip(1);
    match (
        parts.next().and_then(|m| m.parse::<usize>().ok()),
        parts.next(),
    ) {
        (Some(m @ 1..=12), Some(d)) => format!("{} {d:0>2}", MONTHS[m - 1]),
        _ => fit_cols(date, 6),
    }
}

/// Each commit's parents by full id.
type Parents = std::collections::HashMap<String, Vec<String>>;

/// The graph's parents by commit id, from the history read.
fn parents_of(commits: &[Commit]) -> Parents {
    commits
        .iter()
        .map(|c| (c.id.clone(), c.parents.clone()))
        .collect()
}

/// The lanes the graph shows at most; more are clipped.
const MAX_LANES: usize = 6;

/// One commit's row of the graph, in lanes of two cells.
#[derive(Clone, Debug, Default, PartialEq)]
struct GraphRow {
    /// The commit's lane.
    col: usize,
    /// A line comes down into the commit from the row above.
    from_top: bool,
    /// The commit's first parent goes on down its lane.
    down: bool,
    /// Lanes that run straight through the row.
    pass: Vec<usize>,
    /// Lanes that end in the commit (other children of it): a diagonal
    /// from the lane's top to the commit.
    into: Vec<usize>,
    /// Lanes the commit's other parents leave on: a diagonal from the commit
    /// to the lane's bottom (a merge).
    out: Vec<usize>,
}

/// Lays `commits` (newest first) out in lanes by their parents, as `git log
/// --graph` does; a commit without known parents continues to the next row
/// (a history read without them is one lane). Returns the rows and the lane
/// count.
fn graph_rows(commits: &[&Commit], parents: &Parents) -> (Vec<GraphRow>, usize) {
    let mut lanes: Vec<Option<String>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());
    let mut width = 1;
    let free = |lanes: &mut Vec<Option<String>>, skip: Option<usize>| -> usize {
        match (0..lanes.len()).find(|&l| lanes[l].is_none() && Some(l) != skip) {
            Some(l) => l,
            None => {
                lanes.push(None);
                lanes.len() - 1
            }
        }
    };
    for (ix, c) in commits.iter().enumerate() {
        let id = &c.id;
        let col = lanes
            .iter()
            .position(|l| l.as_ref() == Some(id))
            .unwrap_or_else(|| free(&mut lanes, None));
        let from_top = lanes[col].as_ref() == Some(id);
        let mut into = Vec::new();
        let mut pass = Vec::new();
        for (l, lane) in lanes.iter_mut().enumerate() {
            if l == col {
                continue;
            }
            match lane {
                Some(other) if other == id => {
                    into.push(l);
                    *lane = None;
                }
                Some(_) => pass.push(l),
                None => {}
            }
        }
        let ps: Vec<String> = match parents.get(id) {
            Some(ps) => ps.clone(),
            None => commits
                .get(ix + 1)
                .map(|next| vec![next.id.clone()])
                .unwrap_or_default(),
        };
        lanes[col] = ps.first().cloned();
        let mut out = Vec::new();
        for p in ps.iter().skip(1) {
            let l = match lanes.iter().position(|l| l.as_ref() == Some(p)) {
                Some(l) => l,
                None => {
                    let l = free(&mut lanes, Some(col));
                    lanes[l] = Some(p.clone());
                    l
                }
            };
            out.push(l);
        }
        width = width.max(lanes.len()).max(col + 1);
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(GraphRow {
            col,
            from_top,
            down: !ps.is_empty(),
            pass,
            into,
            out,
        });
    }
    (rows, width.min(MAX_LANES))
}

/// A line from `a` to `b` `t` wide: a quad along it, so a diagonal keeps
/// the stroke's width.
fn paint_segment(
    window: &mut gpui::Window,
    a: (f32, f32),
    b: (f32, f32),
    t: f32,
    color: gpui::Hsla,
) {
    if (a.0 - b.0).abs() < 0.01 {
        let x = skin::snap(window, a.0) - t / 2.;
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        window.paint_quad(gpui::fill(
            gpui::Bounds::new(gpui::point(px(x), px(y0)), gpui::size(px(t), px(y1 - y0))),
            color,
        ));
        return;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    let (nx, ny) = (-dy / len * t / 2., dx / len * t / 2.);
    let p = |x: f32, y: f32| gpui::point(px(x), px(y));
    let mut path = gpui::PathBuilder::fill();
    path.move_to(p(a.0 + nx, a.1 + ny));
    path.line_to(p(b.0 + nx, b.1 + ny));
    path.line_to(p(b.0 - nx, b.1 - ny));
    path.line_to(p(a.0 - nx, a.1 - ny));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// The graph's cell columns for `lanes` lanes: two cells a lane.
fn graph_cols(lanes: usize) -> usize {
    2 * lanes.max(1)
}

/// A commit's row in the tui skin, `cols` cells wide: the graph (lines
/// through the cell centres, merges as diagonals, the commit's dot), then
/// `3aa57f3 subject author Nov 01` in columns.
#[allow(clippy::too_many_arguments)]
fn tui_commit_row(
    ix: usize,
    commit: &Commit,
    row: GraphRow,
    lanes: usize,
    cols: usize,
    cell: Cell,
    theme: &Theme,
    m: Metrics,
) -> gpui::AnyElement {
    let palette = [
        theme.icon_blue,
        theme.icon_green,
        theme.icon_yellow,
        theme.icon_red,
    ];
    let lane_color = move |l: usize| palette[l % palette.len()];
    let graph_w = graph_cols(lanes);
    let graph = gpui::canvas(
        |_, _, _| (),
        move |bounds: gpui::Bounds<gpui::Pixels>, _, window, _| {
            let t = skin::stroke(window, &m);
            let x0 = f32::from(bounds.origin.x);
            let top = f32::from(bounds.origin.y);
            let mid = top + cell.h / 2.;
            let bottom = top + cell.h;
            let x = |l: usize| x0 + l as f32 * 2. * cell.w + cell.w / 2.;
            let shown = |l: usize| l < lanes;
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                for &l in row.pass.iter().filter(|l| shown(**l)) {
                    paint_segment(window, (x(l), top), (x(l), bottom), t, lane_color(l));
                }
                for &l in &row.into {
                    paint_segment(window, (x(l), top), (x(row.col), mid), t, lane_color(l));
                }
                for &l in &row.out {
                    paint_segment(window, (x(row.col), mid), (x(l), bottom), t, lane_color(l));
                }
                let c = lane_color(row.col);
                if row.from_top {
                    paint_segment(window, (x(row.col), top), (x(row.col), mid), t, c);
                }
                if row.down {
                    paint_segment(window, (x(row.col), mid), (x(row.col), bottom), t, c);
                }
                let d = skin::snap(window, cell.w.min(cell.h) * 0.8);
                let cx0 = skin::snap(window, x(row.col) - d / 2.);
                let cy0 = skin::snap(window, mid - d / 2.);
                window.paint_quad(gpui::quad(
                    gpui::Bounds::new(gpui::point(px(cx0), px(cy0)), gpui::size(px(d), px(d))),
                    px(d / 2.),
                    c,
                    px(0.),
                    gpui::transparent_black(),
                    gpui::BorderStyle::Solid,
                ));
            });
        },
    )
    .w(cell.cols(graph_w))
    .h(px(cell.h))
    .flex_shrink_0();
    // Columns: graph, id 7, subject, author 12, date 6, a cell between
    // each; the author and then the date give way on a narrow panel.
    let author_w = if cols >= 44 + graph_w { 12 } else { 0 };
    let date_w = if cols >= 28 + graph_w { 6 } else { 0 };
    let fixed = graph_w
        + 7
        + 1
        + if author_w > 0 { author_w + 1 } else { 0 }
        + if date_w > 0 { date_w + 1 } else { 0 };
    let subject_w = cols.saturating_sub(fixed).max(1);
    let column = |text: String, w: usize, color| {
        div()
            .w(cell.cols(w))
            .ml(px(cell.w))
            .flex_shrink_0()
            .overflow_hidden()
            .text_color(color)
            .child(SharedString::from(text))
    };
    div()
        .id(ElementId::NamedInteger("tui-commit".into(), ix as u64))
        .h(px(cell.h))
        .flex_shrink_0()
        .flex()
        .whitespace_nowrap()
        .overflow_hidden()
        .hover(|s| s.bg(theme.list_bg_hovered))
        .child(graph)
        .child(
            div()
                .w(cell.cols(7))
                .flex_shrink_0()
                .overflow_hidden()
                .text_color(theme.text_secondary)
                .child(SharedString::from(commit.short_id.clone())),
        )
        .child(column(
            fit_cols(&commit.summary, subject_w),
            subject_w,
            theme.text_primary,
        ))
        .when(author_w > 0, |d| {
            d.child(column(
                fit_cols(&commit.author, author_w),
                author_w,
                theme.text_secondary,
            ))
        })
        .when(date_w > 0, |d| {
            d.child(column(
                short_date(&commit.date),
                date_w,
                theme.text_tertiary,
            ))
        })
        .into_any_element()
}

/// A `[ label ▾ ]` chip in whole cells that a hover fills.
fn tui_chip(
    id: impl Into<ElementId>,
    label: &str,
    theme: &Theme,
    cell: Cell,
) -> gpui::Stateful<gpui::Div> {
    let text = format!("[ {label} ▾ ]");
    div()
        .id(id.into())
        .flex_shrink_0()
        .w(cell.cols(Cell::text_cols(&text)))
        .h(px(cell.h))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_color(theme.text_secondary)
        .hover(|s| s.bg(theme.list_bg_hovered).text_color(theme.text_primary))
        .child(SharedString::from(text))
}

impl GitTool {
    /// The tool in the tui skin: the commit message on `input_bg`, the
    /// buttons, the changed files in sections (`── [x] Changes 3 ──`,
    /// `── [ ] Unversioned 1 ──`) with `[x] M ◆ name  dir` rows, then the
    /// unsynced commits as history rows under their own rule.
    /// The scroll bars this view's lists set on its island's frame.
    pub fn tui_bars(&self) -> crate::skin::FrameBars {
        self.tui_bars.clone()
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = self.tui_grid.get().0;
        let entity = cx.entity();
        let can_commit = self.can_commit(cx);
        // A stop holding the focus is filled as a focused row; a key
        // presses it as a click does.
        let stop = |el: gpui::Stateful<gpui::Div>, handle: &FocusHandle, press: Press| {
            let entity = entity.clone();
            focus_cycle::stop(
                focus_cycle::tui_fill(el, handle.is_focused(window), &theme),
                handle,
                move |_, cx| entity.update(cx, |this, cx| press(this, cx)),
            )
        };
        let st = &self.stops;
        let gap = || div().w(px(cell.w)).flex_shrink_0();

        let message_lines = self.message.read(cx).visible_lines();
        let message = div()
            .h(px(cell.h * message_lines as f32))
            .flex_shrink_0()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(theme.input_bg)
                    .child(self.message.clone()),
            );
        let commit = entity.clone();
        let push = entity.clone();
        let push_label =
            if self.sync.push_elsewhere || self.sync.publish.is_some() && self.unsynced == 0 {
                "Push".to_string()
            } else {
                format!("Push ↑{}", self.unsynced)
            };
        let options_entity = entity.clone();
        let pull = entity.clone();
        let steps = self.steps();
        let merging = self.conflicts() > 0;
        let buttons = div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .when(steps.is_empty(), |d| {
                d.child(stop(
                    skin::button("git-commit", self.commit_label(), can_commit, &theme, cell)
                        .when(!can_commit, |d| d.text_color(theme.text_disabled))
                        .on_click(move |_, _, cx| commit.update(cx, |this, cx| this.commit(cx))),
                    &st.commit,
                    Box::new(|this, cx| this.commit(cx)),
                ))
            })
            .children(steps.iter().enumerate().map(|(k, &(step, enabled))| {
                let entity = entity.clone();
                stop(
                    skin::button(
                        ElementId::Name(format!("tui-git-{}", step.label()).into()),
                        step.label(),
                        false,
                        &theme,
                        cell,
                    ),
                    &st.steps[step as usize],
                    Box::new(move |this, cx| this.step(step, cx)),
                )
                .when(k > 0, |d| d.ml(px(cell.w)))
                .map(|d| {
                    if enabled {
                        d.on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| this.step(step, cx))
                        })
                    } else {
                        d.text_color(theme.text_disabled)
                    }
                })
            }))
            .child(gap())
            .child(stop(
                skin::button("git-push", &push_label, false, &theme, cell)
                    .when(!self.can_push() || self.needs_first_commit(), |d| {
                        d.text_color(theme.text_disabled)
                    })
                    .on_click(move |_, _, cx| push.update(cx, |_, cx| cx.emit(GitToolEvent::Push))),
                &st.push,
                Box::new(|_, cx| cx.emit(GitToolEvent::Push)),
            ))
            // With an upstream, Fleet's Pull beside Push (tool-02).
            .when(self.upstream.is_some() && !self.rebasing(), |d| {
                let click = self.pull_event(false);
                let key = click.clone();
                d.child(gap()).child(stop(
                    skin::button(
                        "git-pull",
                        &format!("Pull ↓{}", self.sync.behind),
                        false,
                        &theme,
                        cell,
                    )
                    .on_click(move |_, _, cx| pull.update(cx, |_, cx| cx.emit(click.clone()))),
                    &st.pull,
                    Box::new(move |_, cx| cx.emit(key.clone())),
                ))
            })
            .child(div().flex_1())
            .child(stop(
                tui_chip("git-options", "≡", &theme, cell)
                    .child(st.options_at.child())
                    .on_click(move |event, _, cx| {
                        let at = event.position();
                        options_entity.update(cx, |_, cx| cx.emit(GitToolEvent::Options(at)));
                    }),
                &st.options,
                Box::new(|this, cx| this.press_options(cx)),
            ));
        let error = self.status_error().map(|e| {
            div()
                .h(px(cell.h))
                .flex_shrink_0()
                .pl(px(cell.w))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_color(theme.text_dangerous)
                .child(SharedString::from(e.to_owned()))
        });

        // The rows below the buttons, in whole cells: the files list takes
        // the upper half, the unsynced commits the lower, under their rule.
        let (files_rows, commit_rows) = self.tui_heights(cx);
        let sections = self.options.tui_sections(&self.entries);
        let files_total = sections
            .iter()
            .filter(|(_, files)| !files.is_empty())
            .map(|(_, files)| files.len() + 1)
            .sum::<usize>()
            .max(1);
        self.tui_files.top = self
            .tui_files
            .top
            .min(files_total.saturating_sub(files_rows));
        let files_top = self.tui_files.top;
        let files_cols = cols;
        let mut list: Vec<gpui::AnyElement> = Vec::new();
        // The list holding the focus: its selected row filled as focused,
        // and with none selected the first file as the keyboard's cursor
        // (where Down goes), filled as hovered.
        let list_focused = self.focus_handle.is_focused(window);
        let cursor = (list_focused
            && !sections.iter().any(|(group, entries)| {
                self.selected_group == *group
                    && entries
                        .iter()
                        .any(|e| self.selected.as_ref() == Some(&e.path))
            }))
        .then_some(0);

        let mut ix = 0;
        let labels = [
            ("Resolve conflicts", "git-check-conflicts"),
            ("Changes", "git-check-changes"),
            ("Unversioned", "git-check-unversioned"),
            ("Changes from HEAD", "git-head"),
        ];
        for ((group, entries), (title, check_id)) in sections.into_iter().zip(labels) {
            if entries.is_empty() {
                continue;
            }
            let readonly = merging || group == FileGroup::Head;
            let mark = if readonly {
                "   "
            } else {
                CheckState::of(entries.iter().copied()).mark()
            };
            let paths: Vec<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
            let toggle = entity.clone();
            list.push(
                div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .flex()
                    .child(
                        div()
                            .id(check_id)
                            .w(cell.cols(3))
                            .flex_shrink_0()
                            .text_color(theme.text_secondary)
                            .when(!readonly, |d| {
                                d.cursor_pointer()
                                    .hover(|s| s.text_color(theme.text_primary))
                                    .on_click(move |_, _, cx| {
                                        cx.stop_propagation();
                                        toggle.update(cx, |this, cx| {
                                            this.toggle_files(paths.clone(), cx)
                                        })
                                    })
                            })
                            .child(mark),
                    )
                    .child(div().w(px(cell.w)).flex_shrink_0())
                    .child(skin::section(
                        cell,
                        files_cols.saturating_sub(4),
                        vec![skin::title(
                            format!("{title} {}", entries.len()),
                            theme.text_primary,
                        )],
                        theme.border,
                        theme.island_background,
                        m,
                    ))
                    .into_any_element(),
            );
            for e in entries {
                list.push(self.tui_file_row(
                    ix,
                    e,
                    group,
                    readonly,
                    list_focused,
                    cursor,
                    cell,
                    &theme,
                    cx,
                ));
                ix += 1;
            }
        }
        if list.is_empty() {
            list.push(
                div()
                    .h(px(cell.h))
                    .pl(px(cell.w))
                    .text_color(theme.text_tertiary)
                    .child(if self.repo.is_some() {
                        "No changes"
                    } else {
                        "Not a git repository"
                    })
                    .into_any_element(),
            );
        }

        // Unsynced commits under a rule, the branch chip set in at its end.
        let branch: SharedString = self.branch.clone().unwrap_or_default().into();
        let chip_entity = entity.clone();
        let unsynced = skin::section(
            cell,
            cols,
            vec![skin::title(
                format!("Unsynced ↑{}", self.unsynced),
                theme.text_primary,
            )],
            theme.border,
            theme.island_background,
            m,
        )
        .child(
            div()
                .absolute()
                .top_0()
                .right(cell.cols(2))
                .flex()
                .bg(theme.island_background)
                .child(gap())
                .child(stop(
                    tui_chip("git-branch-chip", &branch, &theme, cell)
                        .text_color(theme.git_branch_tag_text)
                        .child(focus_cycle::bounds(st.chip_at.clone()))
                        .on_click(move |event, _, cx| {
                            let at = event.position();
                            chip_entity.update(cx, |_, cx| cx.emit(GitToolEvent::Branches(at)));
                        }),
                    &st.chip,
                    Box::new(|this, cx| this.press_chip(cx)),
                ))
                .child(gap()),
        );
        let listed: Vec<&Commit> = self.commits.iter().collect();
        let (graph, lanes) = graph_rows(&listed, &self.parents);
        let commits_total = listed.len();
        self.tui_commits.top = self
            .tui_commits
            .top
            .min(commits_total.saturating_sub(commit_rows));
        let commits_top = self.tui_commits.top;
        let commit_cols = cols;
        let commits: Vec<gpui::AnyElement> = listed
            .into_iter()
            .zip(graph)
            .enumerate()
            .skip(commits_top)
            .take(commit_rows)
            .map(|(ix, (c, row))| {
                let row = tui_commit_row(ix, c, row, lanes, commit_cols, cell, &theme, m);
                let wrapper = div()
                    .id(ElementId::NamedInteger("git-tui-commit".into(), ix as u64))
                    .when(self.selected_id() == Some(&c.id), |d| {
                        d.bg(theme.list_bg_selected)
                    })
                    .child(row);
                self.hit_area(Lane::Local, wrapper, c, cx)
                    .into_any_element()
            })
            .collect();
        let files = tui_list(
            "git-rows",
            &entity,
            |this: &mut GitTool| &mut this.tui_files,
            files_top,
            files_total,
            cols,
            files_rows,
            div()
                .flex()
                .flex_col()
                .children(list.into_iter().skip(files_top).take(files_rows))
                .into_any_element(),
            cell,
            &self.tui_bars,
        );
        let commits = tui_list(
            "git-commits",
            &entity,
            |this: &mut GitTool| &mut this.tui_commits,
            commits_top,
            commits_total,
            cols,
            commit_rows,
            div().flex().flex_col().children(commits).into_any_element(),
            cell,
            &self.tui_bars,
        );
        let files = crate::list::keys(
            div()
                .key_context(crate::list::context("GitChangedFiles"))
                .track_focus(&self.focus_handle)
                .flex_shrink_0()
                .child(files),
            cx,
        );
        div()
            .key_context("GitTool")
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .child(skin::measure(cell, &self.tui_grid))
            .child(message)
            .child(div().h(px(cell.h)).flex_shrink_0().child(buttons))
            .children(error)
            .child(files)
            .child(unsynced)
            .child(crate::list::keys(
                div()
                    .track_focus(&self.local_cursor.focus)
                    .key_context(crate::list::context("GitCommits"))
                    .child(commits),
                cx,
            ))
            .into_any_element()
    }

    /// A changed file's row: `[x] M ◆ name  dir`, the letter and the name
    /// in the git colours, the selected row filled.
    #[allow(clippy::too_many_arguments)]
    fn tui_file_row(
        &self,
        ix: usize,
        e: &StatusEntry,
        group: FileGroup,
        readonly: bool,
        focused: bool,
        cursor: Option<usize>,
        cell: Cell,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let name = e
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let dir = self
            .repo
            .as_ref()
            .and_then(|r| e.path.parent()?.strip_prefix(&r.root).ok())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .filter(|p| !p.is_empty());
        let old: Option<SharedString> = e.old_path.as_ref().map(|p| {
            format!(
                "({})",
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            )
            .into()
        });
        let (glyph, glyph_color) = skin::file_glyph(&name, theme);
        let color = status_text_color(e.status, theme, Skin::Tui);
        let selected = self.selected_group == group && self.selected.as_ref() == Some(&e.path);
        let path = e.path.clone();
        let toggle_path = e.path.clone();
        let open = cx.entity();
        let toggle = cx.entity();
        let one = |text: &'static str, color| {
            div()
                .w(px(cell.w))
                .flex_shrink_0()
                .text_color(color)
                .child(text)
        };
        div()
            .id(ElementId::NamedInteger("tui-git-row".into(), ix as u64))
            .when(!readonly, |row| self.with_file_menu(row, e, selected, cx))
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .when(selected && focused, |d| d.bg(theme.list_bg_focused))
            .when(selected && !focused, |d| d.bg(theme.list_bg_selected))
            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
            .when(cursor == Some(ix), |d| d.bg(theme.list_bg_hovered))
            .on_click(move |event, window, cx| {
                open.update(cx, |this, cx| {
                    this.selected_group = group;
                    this.selected = Some(path.clone());
                    this.selected_dir = None;
                    this.focus_handle.focus(window, cx);
                    this.open_git_file(group, path.clone(), event.click_count() == 1, cx);
                    cx.notify();
                });
            })
            .child(
                div()
                    .id(ElementId::NamedInteger("tui-git-check".into(), ix as u64))
                    .w(cell.cols(3))
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .when(!readonly, |d| {
                        d.hover(|s| s.text_color(theme.text_primary))
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                toggle.update(cx, |this, cx| this.toggle(toggle_path.clone(), cx))
                            })
                    })
                    .child(if readonly {
                        "   "
                    } else {
                        CheckState::of([e]).mark()
                    }),
            )
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(one(status_letter(e.status), color))
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(one(glyph, glyph_color))
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(color)
                    .child(SharedString::from(name)),
            )
            .children(old.map(|o| {
                div()
                    .ml(px(cell.w))
                    .flex_shrink_0()
                    .text_color(theme.text_secondary)
                    .line_through()
                    .child(o)
            }))
            .children(dir.map(|d| {
                div()
                    .ml(cell.cols(2))
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(theme.text_tertiary)
                    .child(SharedString::from(d))
            }))
            .into_any_element()
    }
}

impl HistoryTool {
    fn tui_visible_commits(&self) -> usize {
        // The field, the chips and the rule above the commits.
        self.tui_grid.get().1.saturating_sub(3)
    }

    /// The History tool in the tui skin: the search field as a row, the
    /// chips as `[ label ▾ ]` segments, a rule with the count set in, then
    /// the commits with their graph.
    /// The scroll bars this view's lists set on its island's frame.
    pub fn tui_bars(&self) -> crate::skin::FrameBars {
        self.tui_bars.clone()
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = self.tui_grid.get().0;
        let entity = cx.entity();
        let query = self.search.read(cx).text().trim().to_lowercase();
        let author = self.author.clone();
        let shown: Vec<&Commit> = self
            .log
            .commits
            .iter()
            .filter(|c| commit_list::matches(c, &query, author.as_ref()))
            .collect();
        let n = shown.len();
        let (revealed, scroll_to) = Self::reveal_target(
            self.cursor.id.as_deref(),
            &mut self.reveal_pending,
            shown.iter().map(|c| c.id.as_str()),
        );
        // A filtered list skips commits, so its graph is one lane.
        let filtered = !query.is_empty() || author.is_some();
        let none = Parents::new();
        let (graph, lanes) = graph_rows(&shown, if filtered { &none } else { &self.parents });
        let visible = self.tui_visible_commits();
        if let (Some(ix), true) = (revealed, scroll_to) {
            crate::file_tree::reveal_rows(&mut self.tui_scroll, Some(ix), n, visible.max(1));
        }
        let top = self.tui_scroll.top.min(n.saturating_sub(visible));
        self.tui_scroll.top = top;
        let commit_cols = cols;
        let commits: Vec<gpui::AnyElement> = shown
            .into_iter()
            .zip(graph)
            .enumerate()
            .skip(top)
            .take(visible)
            .map(|(ix, (c, row))| {
                let row = tui_commit_row(ix, c, row, lanes, commit_cols, cell, &theme, m);
                let wrapper = div()
                    .id(ElementId::NamedInteger(
                        "history-tui-commit".into(),
                        ix as u64,
                    ))
                    .when(revealed == Some(ix), |d| d.bg(theme.list_bg_selected))
                    .child(row);
                self.hit_area(Lane::History, wrapper, c, cx)
                    .into_any_element()
            })
            .collect();
        let scope = match &self.file {
            Some(f) => f
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            None => self
                .repo
                .as_ref()
                .map(|r| git_root_label(&r.root))
                .unwrap_or_default(),
        };
        let branch = self.branch_text().to_owned();
        let author_label = self
            .author
            .as_ref()
            .map(AuthorFilter::label)
            .unwrap_or_else(|| "all users".to_string());
        let open_chip = self.open_chip;
        let chip_bounds = self.chip_bounds.clone();
        let chip_focus = self.chip_focus.clone();
        let chip = |which: HistoryChip, id: &'static str, label: String| {
            let entity = entity.clone();
            let press = entity.clone();
            let bounds = chip_bounds.clone();
            let handle = &chip_focus[which as usize];
            // The open chip's cells filled while its menu is up, the one
            // holding the focus as a focused row.
            let chip = tui_chip(id, &fit_cols(&label, 16), &theme, cell)
                .when(open_chip == Some(which), |d| {
                    d.bg(theme.list_bg_hovered).text_color(theme.text_primary)
                })
                .relative()
                .child(
                    gpui::canvas(
                        move |b, _, _| {
                            let mut all = bounds.get();
                            all[which as usize] = b;
                            bounds.set(all);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .on_click(move |event, _, cx| {
                    let at = event.position();
                    entity.update(cx, |_, cx| cx.emit(HistoryToolEvent::Chip(which, at)));
                });
            focus_cycle::stop(
                focus_cycle::tui_fill(chip, handle.is_focused(window), &theme),
                handle,
                move |_, cx| press.update(cx, |this, cx| this.press_chip(which, cx)),
            )
        };
        let gap = || div().w(px(cell.w)).flex_shrink_0();
        let field = div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .child(self.search_field(cx).bg(theme.input_bg));
        let chips = div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .overflow_hidden()
            .child(gap())
            .child(chip(HistoryChip::Branch, "history-branch", branch))
            .child(gap())
            .child(chip(HistoryChip::Scope, "history-scope", scope))
            .child(gap())
            .child(chip(HistoryChip::Author, "history-author", author_label));
        let commits = tui_list(
            "history-commits",
            &entity,
            |this: &mut HistoryTool| &mut this.tui_scroll,
            top,
            n,
            cols,
            visible,
            div().flex().flex_col().children(commits).into_any_element(),
            cell,
            &self.tui_bars,
        )
        .key_context(crate::list::context("HistoryCommits"))
        .track_focus(&self.cursor.focus);
        div()
            .key_context("HistoryTool")
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .child(skin::measure(cell, &self.tui_grid))
            .child(field)
            .child(chips)
            .child(skin::section(
                cell,
                cols,
                vec![skin::title(
                    format!("{n} commit{}", if n == 1 { "" } else { "s" }),
                    theme.text_secondary,
                )],
                theme.border,
                theme.island_background,
                m,
            ))
            .child(crate::list::keys(commits, cx))
            .into_any_element()
    }
}

// ---- lists in whole rows (the tui skin, rule 6) ------------------------------

/// A list region in the tui skin, `cols` x `rows` cells, scrolled by whole
/// rows (rule 6): `body` is the rows from `top` on, laid out by the caller
/// in `cols` cells. The wheel moves the first row through `scroll_of` in
/// whole rows, and the list's scroll bar is set on the island's right frame
/// line through `bars` (`skin::FrameBars`), dragged and paged by rows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tui_list<V: 'static>(
    id: &'static str,
    entity: &Entity<V>,
    scroll_of: fn(&mut V) -> &mut RowScroll,
    top: usize,
    total: usize,
    cols: usize,
    rows: usize,
    body: gpui::AnyElement,
    cell: Cell,
    bars: &skin::FrameBars,
) -> gpui::Stateful<gpui::Div> {
    let wheel = entity.clone();
    let scroll = entity.clone();
    div()
        .id(id)
        .relative()
        .flex_shrink_0()
        .w(cell.cols(cols))
        .h(cell.rows(rows))
        .overflow_hidden()
        .on_scroll(move |e, _, cx| {
            wheel.update(cx, |v, cx| {
                if scroll_of(v).wheel(e, cell, total, rows) {
                    cx.notify();
                }
            });
        })
        .child(
            div()
                .w(cell.cols(cols))
                .h(cell.rows(rows))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(body),
        )
        .child(bars.add(top, rows, total, move |to, cx| {
            scroll.update(cx, |v, cx| {
                let s = scroll_of(v);
                if s.top != to {
                    s.top = to;
                    cx.notify();
                }
            });
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_wheel_preserves_fractional_lines_and_leaves_pixels_to_gpui() {
        use gpui::{point, ScrollDelta};
        let wheel = |lines, y| git_wheel_offset(&ScrollDelta::Lines(point(0., lines)), y, 100.);
        assert_eq!(wheel(-9., 0.), Some(-90.));
        assert_eq!(wheel(0.5, -90.), Some(-85.));
        assert_eq!(wheel(3., -15.), Some(0.));
        assert_eq!(wheel(-3., -90.), Some(-100.));
        assert_eq!(wheel(0., -15.), None);
        let pixels = ScrollDelta::Pixels(point(px(0.), px(-3.)));
        assert_eq!(git_wheel_offset(&pixels, 0., 100.), None);
    }

    #[test]
    fn git_lists_keep_two_rows_of_context_when_the_list_is_tall_enough() {
        for (height, top, expected) in [
            (272., 270., 116.),
            (272., -154., 104.),
            (272., 162., 116.),
            (272., 111., 111.),
            (392., 432., 236.),
            (211., 216., 104.),
            (203., 162., 151.),
            (203., -11., 0.),
            (23., 54., 0.),
        ] {
            assert_eq!(top + git_row_shift(top, 52., height), expected);
        }
        assert_eq!(308. + git_row_shift(308., 26., 263.), 185.);
        assert_eq!(-28. + git_row_shift(-28., 26., 261.), 52.);
    }

    #[test]
    fn git_pages_move_by_whole_rows_in_the_active_viewport() {
        use crate::list::{step, Move::*};
        let m = Metrics {
            history_commit_height: 52.,
            git_rows_gap: 2.,
            git_row: 28.,
            ..Metrics::at(1.1)
        };
        for (height, to) in [
            (392., 7),
            (272., 5),
            (265., 5),
            (251., 4),
            (211., 4),
            (203., 3),
            (20., 1),
        ] {
            let page = crate::list::page_rows(px(height), m.history_commit_height);
            assert_eq!(step(Some(0), 16, PageDown, page), Some(to));
            assert_eq!(step(Some(10), 16, PageUp, page), Some(10 - to));
        }
        let files = crate::list::page_rows(px(263.), file_height(&m));
        assert_eq!(step(Some(0), 40, PageDown, files), Some(10));
        assert_eq!(step(Some(9), 16, PageDown, files), Some(15));
        assert_eq!(step(Some(3), 16, PageUp, files), Some(0));
        assert_eq!(step(Some(25), 40, PageUp, files), Some(15));
    }

    #[test]
    fn arrow_navigation_skips_the_scrolling_git_headers() {
        use FileGroup::*;
        assert_eq!(changed_file_item(0, 0, Changes), 1);
        assert_eq!(changed_file_item(43, 0, Changes), 44);
        assert_eq!(changed_file_item(0, 2, Changes), 1);
        assert_eq!(changed_file_item(1, 2, Changes), 2);
        assert_eq!(changed_file_item(2, 2, Changes), 4);
        assert_eq!(changed_file_item(0, 0, Head), 2);
        assert_eq!(changed_file_item(3, 0, Head), 5);
    }

    #[test]
    fn tui_scroll_counts_only_visible_rules_and_preserves_a_one_row_commit_list() {
        assert_eq!(tui_list_heights(5, 1, false), (1, 1));
        assert_eq!(tui_list_heights(9, 3, true), (2, 1));
        assert_eq!(tui_list_heights(4, 4, true), (0, 0));
        let counts = [0, 2, 0, 1];
        assert_eq!(tui_file_item(1, counts.into_iter()), (2, 5));
        assert_eq!(tui_file_item(2, counts.into_iter()), (4, 5));
    }

    #[test]
    fn left_follows_compressed_folders_in_the_selected_tree_only() {
        use FileGroup::*;
        let rows = [
            NavRow::Folder(Changes, PathBuf::new(), Vec::new()),
            NavRow::Folder(Head, PathBuf::new(), Vec::new()),
            NavRow::Folder(Head, "src/deep".into(), vec!["/w/src/deep/a".into()]),
            NavRow::File(Head, "/w/src/deep/a".into()),
        ];
        assert_eq!(rows[1].parent(&rows[..1]), None);
        assert_eq!(rows[2].parent(&rows[..2]), Some(1));
        assert_eq!(rows[3].parent(&rows[..3]), Some(2));
    }

    fn entry(staged: bool, unstaged: bool) -> StatusEntry {
        StatusEntry {
            path: PathBuf::from("/w/a.txt"),
            status: Status::Modified,
            staged,
            unstaged,
            old_path: None,
        }
    }

    #[test]
    fn file_previews_keep_the_amend_group_and_skip_folders_and_conflicts() {
        use FileGroup::*;
        let mut file = entry(false, true);
        let path = file.path.clone();
        let changed = NavRow::File(Changes, path.clone());
        let head = NavRow::File(Head, path.clone());
        let folder = NavRow::Folder(Changes, PathBuf::from("src"), vec![path.clone()]);
        let files = std::slice::from_ref(&file);
        assert_eq!(changed.preview(files), Some((Changes, path.as_path())));
        assert_eq!(head.preview(files), Some((Head, path.as_path())));
        assert_eq!(folder.preview(files), None);
        file.status = Status::Conflict;
        assert_eq!(changed.preview(&[file]), None);
    }

    /// Fleet's grouped rows (tool-05): `hunks 3 files`, `.fleet 1 file`,
    /// `settings.json`, `src 2 files`, `deep/er 1 file`, `x.rs`, `main.rs`.
    #[test]
    fn groups_by_directory_as_fleet_does() {
        let at = |p: &str| StatusEntry {
            path: PathBuf::from("/w").join(p),
            ..entry(false, true)
        };
        let entries = [
            at("src/main.rs"),
            at(".fleet/settings.json"),
            at("src/deep/er/x.rs"),
        ];
        let refs: Vec<&StatusEntry> = entries.iter().collect();
        let none = std::collections::HashSet::new();
        let rows = tree_rows(&refs, std::path::Path::new("/w"), "hunks", &none);
        let shown: Vec<String> = rows
            .iter()
            .map(|r| match r {
                TreeRow::Folder {
                    label,
                    depth,
                    files,
                    ..
                } => format!("{depth} {label} {}", files_label(files.len())),
                TreeRow::File { ix, depth } => format!(
                    "{depth} {}",
                    entries[*ix].path.file_name().unwrap().to_string_lossy()
                ),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "0 hunks 3 files",
                "1 .fleet 1 file",
                "2 settings.json",
                "1 src 2 files",
                "2 deep/er 1 file",
                "3 x.rs",
                "2 main.rs",
            ]
        );
        // A folded folder hides what is under it, its count kept.
        let folded = [PathBuf::from("src")].into_iter().collect();
        let rows = tree_rows(&refs, std::path::Path::new("/w"), "hunks", &folded);
        assert_eq!(rows.len(), 4);
        assert!(matches!(&rows[3], TreeRow::Folder { files, .. } if files.len() == 2));
        // M10: nothing changed, no root row.
        assert!(tree_rows(&[], std::path::Path::new("/w"), "hunks", &none).is_empty());
        // WEEP's own folder is a folder as Fleet's is, beside it.
        let entries = [
            at("src/main.rs"),
            at(".weep/run.json"),
            at(".fleet/settings.json"),
        ];
        let refs: Vec<&StatusEntry> = entries.iter().collect();
        let rows = tree_rows(&refs, std::path::Path::new("/w"), "hunks", &none);
        let folders: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                TreeRow::Folder { label, depth, .. } => Some(format!("{depth} {label}")),
                TreeRow::File { .. } => None,
            })
            .collect();
        assert_eq!(folders, ["0 hunks", "1 .fleet", "1 .weep", "1 src"]);
    }

    #[test]
    fn the_path_chip_remembers_its_scopes() {
        let mut recent = vec![None];
        remember_scope(&mut recent, Some(PathBuf::from("a.rs")));
        remember_scope(&mut recent, Some(PathBuf::from("b.rs")));
        remember_scope(&mut recent, Some(PathBuf::from("a.rs")));
        assert_eq!(
            recent,
            [
                Some(PathBuf::from("a.rs")),
                Some(PathBuf::from("b.rs")),
                None
            ]
        );
        for i in 0..20 {
            remember_scope(&mut recent, Some(PathBuf::from(format!("{i}.rs"))));
        }
        assert_eq!(recent.len(), 10);
        assert_eq!(recent.last(), Some(&None));
        remember_scope(&mut recent, None);
        assert_eq!(recent[0], None);
        assert_eq!(recent.len(), 10);
        assert_eq!(
            git_root_label(std::path::Path::new("/w/hunks")),
            "hunks (git root)"
        );
    }

    #[test]
    fn history_uses_short_labels_for_exact_refs() {
        assert_eq!(branch_label("refs/heads/work/fix"), "work/fix");
        assert_eq!(branch_label("refs/remotes/origin/work"), "origin/work");
        assert_eq!(
            branch_label("refs/heads/refs/heads/trunk"),
            "refs/heads/trunk"
        );
    }

    #[test]
    fn a_file_with_single_changes_staged_is_half_checked() {
        let (all, part, none) = (entry(true, false), entry(true, true), entry(false, true));
        assert_eq!(CheckState::of([&all]), CheckState::All);
        assert_eq!(CheckState::of([&part]), CheckState::Some);
        assert_eq!(CheckState::of([&none]), CheckState::Off);
        // A header over several.
        assert_eq!(CheckState::of([&all, &all]), CheckState::All);
        assert_eq!(CheckState::of([&all, &none]), CheckState::Some);
        assert_eq!(CheckState::of([&part, &all]), CheckState::Some);
        assert_eq!(CheckState::of([&none, &none]), CheckState::Off);
        assert_eq!(CheckState::of(Vec::<&StatusEntry>::new()), CheckState::Off);
        assert_eq!(CheckState::Some.mark(), "[-]");
    }
}
