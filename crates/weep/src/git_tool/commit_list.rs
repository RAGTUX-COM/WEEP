use super::*;
use history_details::{CommitDetails, DetailsEvent};
use std::path::Path;
use std::sync::Arc;
use weep_git::RevisionDiff;

#[derive(Clone, Debug)]
pub(crate) struct CommitKey {
    pub id: String,
    pub short_id: String,
}

impl From<&Commit> for CommitKey {
    fn from(commit: &Commit) -> Self {
        Self {
            id: commit.id.clone(),
            short_id: commit.short_id.clone(),
        }
    }
}

/// Keep the name in the commit and the name selected in File History
/// together until the worker has checked the current checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GitEdit {
    Working(PathBuf),
    History {
        id: String,
        path: PathBuf,
        current: PathBuf,
    },
}

impl GitEdit {
    pub(crate) fn for_commit(
        diff: &RevisionDiff,
        path: &Path,
        alias: Option<&Path>,
    ) -> Option<Self> {
        let current = alias.or_else(|| diff.rename_source(path).map(|_| path))?;
        Some(Self::History {
            id: diff.target_id.clone()?,
            path: path.to_owned(),
            current: current.to_owned(),
        })
    }

    pub(crate) fn checked_path(self, repo: &Repo) -> anyhow::Result<PathBuf> {
        match self {
            Self::Working(path) => repo.revision_edit_path(&path),
            Self::History { id, path, current } => repo.history_edit_path(&id, &path, &current),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum CommitAction {
    Open {
        key: CommitKey,
        path: Option<PathBuf>,
        pin: bool,
    },
    Menu {
        key: CommitKey,
        at: gpui::Point<gpui::Pixels>,
    },
    Group(gpui::Point<gpui::Pixels>),
    Edit(GitEdit),
}

impl EventEmitter<CommitAction> for GitTool {}
impl EventEmitter<CommitAction> for HistoryTool {}

fn commit_at_cursor(commits: &[&Commit], selected: Option<&str>) -> Option<(usize, CommitKey)> {
    let ix = commits
        .iter()
        .position(|c| Some(c.id.as_str()) == selected)
        .unwrap_or(0);
    Some((ix, CommitKey::from(*commits.get(ix)?)))
}

pub(super) struct CommitCursor {
    pub(super) focus: FocusHandle,
    pub(super) id: Option<String>,
    anchor: crate::list::Anchor,
}

impl CommitCursor {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            id: None,
            anchor: Default::default(),
        }
    }
}

pub(super) trait CommitList: Sized + EventEmitter<CommitAction> + 'static {
    fn active_lane(&self) -> Lane;
    fn cursor(&self, lane: Lane) -> &CommitCursor;
    fn select_commit(&mut self, lane: Lane, id: String);
    fn selected_id(&self) -> Option<&str> {
        self.cursor(self.active_lane()).id.as_deref()
    }
    fn visible_commits(&self, cx: &App) -> Vec<&Commit>;
    fn reveal_commit_row(&mut self, ix: usize, cx: &App);
    fn preview_path(&self, _: &str) -> Option<PathBuf> {
        None
    }

    fn open_commit(&mut self, lane: Lane, key: CommitKey, pin: bool, cx: &mut Context<Self>) {
        self.select_commit(lane, key.id.clone());
        let path = self.preview_path(&key.id);
        cx.emit(CommitAction::Open { key, path, pin });
        cx.notify();
    }

    fn move_commit(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(key) = self
            .visible_commits(cx)
            .get(ix)
            .map(|c| CommitKey::from(*c))
        else {
            return;
        };
        self.reveal_commit_row(ix, cx);
        self.open_commit(self.active_lane(), key, false, cx);
    }

    fn open_selected(&mut self, pin: bool, cx: &mut Context<Self>) {
        if let Some((ix, key)) = commit_at_cursor(&self.visible_commits(cx), self.selected_id()) {
            self.reveal_commit_row(ix, cx);
            self.open_commit(self.active_lane(), key, pin, cx);
        }
    }

    fn commit_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, key)) = commit_at_cursor(&self.visible_commits(cx), self.selected_id())
        else {
            return;
        };
        let lane = self.active_lane();
        self.cursor(lane).focus.focus(window, cx);
        self.select_commit(lane, key.id.clone());
        self.reveal_commit_row(ix, cx);
        cx.notify();
        // Frame callbacks run before layout. Let the selected row scroll
        // into view and record its anchor before positioning the menu.
        cx.on_next_frame(window, move |_, window, cx| {
            cx.on_next_frame(window, move |this, window, cx| {
                if this.cursor(lane).focus.is_focused(window)
                    && this.selected_id() == Some(key.id.as_str())
                    && this.visible_commits(cx).iter().any(|c| c.id == key.id)
                {
                    let at = this.cursor(lane).anchor.at(Default::default());
                    if at.y > px(0.) {
                        cx.emit(CommitAction::Menu { key, at });
                    }
                }
            });
        });
    }

    fn hit_area(
        &self,
        lane: Lane,
        row: gpui::Stateful<gpui::Div>,
        commit: &Commit,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let open = cx.entity();
        let menu = open.clone();
        let key = CommitKey::from(commit);
        let target = key.clone();
        row.relative()
            .cursor_pointer()
            .when(self.cursor(lane).id.as_ref() == Some(&key.id), |d| {
                d.child(self.cursor(lane).anchor.child())
            })
            .on_click(move |event, window, cx| {
                open.update(cx, |this, cx| {
                    this.cursor(lane).focus.focus(window, cx);
                    this.open_commit(lane, key.clone(), event.click_count() > 1, cx);
                });
            })
            .on_mouse_down(gpui::MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                menu.update(cx, |this, cx| {
                    this.cursor(lane).focus.focus(window, cx);
                    cx.emit(CommitAction::Menu {
                        key: target.clone(),
                        at: event.position,
                    });
                });
            })
    }
}

impl CommitList for GitTool {
    fn active_lane(&self) -> Lane {
        self.focused_commits.unwrap_or(Lane::Local)
    }
    fn cursor(&self, lane: Lane) -> &CommitCursor {
        if lane == Lane::Incoming {
            &self.incoming_cursor
        } else {
            &self.local_cursor
        }
    }
    fn select_commit(&mut self, lane: Lane, id: String) {
        self.head_open = None;
        if lane == Lane::Incoming {
            self.incoming_cursor.id = Some(id);
        } else {
            self.local_cursor.id = Some(id);
        }
    }
    fn visible_commits(&self, _: &App) -> Vec<&Commit> {
        match self.active_lane() {
            Lane::Incoming | Lane::Outgoing => self.sync.visible(self.active_lane()),
            _ => &self.commits,
        }
        .iter()
        .collect()
    }

    fn reveal_commit_row(&mut self, ix: usize, cx: &App) {
        if Skin::current(cx) == Skin::Tui {
            let (_, visible) = self.tui_heights(cx);
            crate::file_tree::reveal_rows(
                &mut self.tui_commits,
                Some(ix),
                self.commits.len(),
                visible,
            );
        } else if self.has_sync_rows() {
            reveal_git_row(&self.sync_scroll, self.sync.row(self.active_lane(), ix));
        } else {
            reveal_git_row(&self.commits_scroll, ix);
        }
    }
}

impl GitTool {
    pub(super) fn open_git_file(
        &mut self,
        group: FileGroup,
        path: PathBuf,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        self.head_open = None;
        if !self.contains_file(group, &path) {
            return;
        }
        match group {
            FileGroup::Changes => cx.emit(GitToolEvent::Diff { path, preview }),
            FileGroup::Head => self.open_head_file(path, preview, cx),
        }
    }

    pub(super) fn open_head_file(&mut self, path: PathBuf, preview: bool, cx: &mut Context<Self>) {
        cx.emit(GitToolEvent::CheckHead { path, preview });
    }

    pub(crate) fn check_head_file(
        &mut self,
        path: PathBuf,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(repo), Some(amend)) = (self.repo.clone(), self.options.current_amend()) else {
            return;
        };
        if self.writing() || !amend.diff.entries.iter().any(|e| e.path == path) {
            return;
        }
        let generation = self.writes.generation;
        let branch = amend.branch.clone();
        let id = amend.commit.id.clone();
        let diff = amend.diff.clone();
        let blur = preview.then(|| {
            cx.on_blur(&self.focus_handle, window, |this, _, _| {
                this.cancel_head_check()
            })
        });
        self.head_open = Some(cx.spawn(async move |this, cx| {
            let _blur = blur;
            let result = cx
                .background_spawn(async move { check_amend_head(&repo, &branch, &id) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(amend) = this.options.current_amend() else {
                    return;
                };
                if generation != this.writes.generation || !Arc::ptr_eq(&diff, &amend.diff) {
                    return;
                }
                if let Err(e) = result {
                    this.fail(e, cx);
                    this.refresh(cx);
                } else if this.contains_file(FileGroup::Changes, &path) {
                    cx.emit(CommitAction::Open {
                        key: CommitKey::from(&amend.commit),
                        path: Some(path),
                        pin: !preview,
                    });
                } else {
                    cx.emit(GitToolEvent::Diff { path, preview });
                }
            });
        }));
    }
}

impl CommitList for HistoryTool {
    fn active_lane(&self) -> Lane {
        Lane::History
    }
    fn cursor(&self, _: Lane) -> &CommitCursor {
        &self.cursor
    }
    fn select_commit(&mut self, _: Lane, id: String) {
        if self.selected_id() != Some(&id) {
            self.details = None;
        }
        self.cursor.id = Some(id);
    }
    fn visible_commits(&self, cx: &App) -> Vec<&Commit> {
        self.shown(cx)
    }
    fn preview_path(&self, id: &str) -> Option<PathBuf> {
        self.log.matched_paths.get(id).cloned()
    }
    fn reveal_commit_row(&mut self, ix: usize, cx: &App) {
        if Skin::current(cx) != Skin::Tui {
            reveal_git_row(&self.scroll, ix);
        }
        self.reveal_pending = true;
    }
}

impl HistoryTool {
    pub(crate) fn history_file<'a>(
        &'a self,
        id: &str,
        diff: &'a RevisionDiff,
    ) -> Option<(&'a Path, &'a Path)> {
        history_file(
            diff,
            self.log.matched_paths.get(id)?.as_path(),
            self.file.as_deref()?,
        )
    }

    pub fn is_selected(&self, id: &str, cx: &App) -> bool {
        self.selected_id() == Some(id) && self.shown(cx).iter().any(|c| c.id == id)
    }

    pub fn grouped(&self, cx: &App) -> Option<bool> {
        self.details.as_ref().map(|d| d.read(cx).grouped())
    }

    pub fn set_grouped(&mut self, grouped: bool, cx: &mut Context<Self>) {
        self.details_grouped = grouped;
        if let Some(details) = &self.details {
            details.update(cx, |d, cx| d.set_grouped(grouped, cx));
        }
        cx.notify();
    }

    pub fn show_commit(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.selected_id() != Some(id) || Skin::current(cx) == Skin::Tui {
            return;
        }
        if self.details.as_ref().is_none_or(|d| d.read(cx).id() != id) {
            let Some(repo) = &self.repo else { return };
            let Some(commit) = self.log.commits.iter().find(|c| c.id == id) else {
                return;
            };
            let key = CommitKey::from(commit);
            let details = cx.new(|cx| {
                CommitDetails::new(commit.clone(), repo.root.clone(), self.details_grouped, cx)
            });
            cx.subscribe(&details, move |this, sender, event, cx| {
                if this.details.as_ref() != Some(&sender) {
                    return;
                }
                cx.emit(match event {
                    DetailsEvent::Open { path, pin } => CommitAction::Open {
                        key: key.clone(),
                        path: Some(path.clone()),
                        pin: *pin,
                    },
                    DetailsEvent::Edit(path, diff) => {
                        let alias = this
                            .history_file(&key.id, diff)
                            .filter(|(then, now)| path == *then || path == *now)
                            .map(|(_, now)| now);
                        CommitAction::Edit(
                            GitEdit::for_commit(diff, path, alias)
                                .unwrap_or_else(|| GitEdit::Working(path.clone())),
                        )
                    }
                    DetailsEvent::Group(at) => CommitAction::Group(*at),
                });
            })
            .detach();
            self.details = Some(details);
            self.reveal_pending = true;
            cx.notify();
        }
    }

    pub fn show_commit_files(
        &mut self,
        id: &str,
        diff: Arc<RevisionDiff>,
        path: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        if let Some(details) = self.details.as_ref().filter(|d| d.read(cx).id() == id) {
            details.update(cx, |d, cx| d.show_files(diff, path, cx));
        }
    }

    pub(super) fn filter_changed(&mut self, cx: &mut Context<Self>) {
        if self
            .selected_id()
            .is_some_and(|id| !self.is_selected(id, cx))
        {
            self.cursor.id = None;
            self.details = None;
        }
        self.reveal_pending = self.cursor.id.is_some();
        self.scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.tui_scroll.top = 0;
        cx.notify();
    }
}

/// A folder's first matching child is a preview, never an edit alias.
fn history_file<'a>(
    diff: &'a RevisionDiff,
    matched: &'a Path,
    scope: &'a Path,
) -> Option<(&'a Path, &'a Path)> {
    if matched != scope && matched.starts_with(scope) {
        return None;
    }
    let then = diff.path_after_rename(matched);
    Some((then, if scope == matched { then } else { scope }))
}

pub(super) fn matches(commit: &Commit, query: &str, author: Option<&AuthorFilter>) -> bool {
    author.is_none_or(|a| commit.author == a.name())
        && (query.is_empty()
            || commit.id.starts_with(query)
            || [&commit.summary, &commit.author, &commit.body]
                .into_iter()
                .any(|s| s.to_lowercase().contains(query)))
}

fn subject(commit: &Commit) -> String {
    let mut label = commit.summary.clone();
    if let Some(body) = commit.body.lines().map(str::trim).find(|s| !s.is_empty()) {
        label.push_str("  ");
        label.extend(body.chars().take(256));
    }
    label
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lane {
    History,
    Local,
    Outgoing,
    Incoming,
}

impl Lane {
    fn is_grouped(self) -> bool {
        matches!(self, Self::Outgoing | Self::Incoming)
    }

    pub(super) fn step(
        self,
        selected: Option<usize>,
        len: usize,
        mv: crate::list::Move,
        page: usize,
    ) -> Option<usize> {
        use crate::list::{wrap, Move};
        if self.is_grouped() {
            match mv {
                Move::Down | Move::Up => return wrap(selected, len, mv == Move::Down),
                Move::PageDown => return len.checked_sub(1),
                Move::PageUp => return (len > 0).then_some(0),
                _ => {}
            }
        }
        crate::list::step(selected, len, mv, page)
    }
}

pub(super) fn commit_rows<'a, T: CommitList>(
    source: &T,
    lane: Lane,
    commits: impl ExactSizeIterator<Item = &'a Commit> + Clone,
    theme: &Theme,
    m: &Metrics,
    window: &Window,
    cx: &Context<T>,
) -> Vec<gpui::AnyElement> {
    let count = commits.len();
    let history = lane == Lane::History;
    let cursor = source.cursor(lane);
    let focus = cursor.focus.is_focused(window);
    let gap = m.git_rows_gap;
    let h = m.history_commit_height;
    let line = m.history_commit_line;
    let dot = m.history_commit_dot;
    let x = if history {
        m.history_dot_x
    } else {
        m.git_sync_dot_x
    };
    let text_x = if history {
        m.history_text_x
    } else {
        m.git_sync_text_x
    };
    let dot_top = if cfg!(target_os = "windows") {
        m.windows_commit_dot_top(history, window.scale_factor())
    } else {
        (h - line - dot) / 2.
    };
    let color = match lane {
        Lane::History => theme.text_tertiary,
        Lane::Incoming => theme.git_branch_tag_remote_border,
        _ => theme.git_branch_tag_border,
    };
    let rail = |top: f32, bottom: f32| {
        div()
            .absolute()
            .left(px(x - m.history_rail / 2.))
            .top(px(top))
            .w(px(m.history_rail))
            .h(px((bottom - top).max(0.)))
            .bg(color.opacity(0.55))
    };
    let line_view = |s: String, color| {
        div()
            .h(px(line))
            .line_height(px(line))
            .w_full()
            .min_w_0()
            .truncate()
            .text_color(color)
            .child(s)
    };
    let name = match lane {
        Lane::History => "history-row",
        Lane::Local => "git-commit",
        Lane::Outgoing => "git-out",
        Lane::Incoming => "git-in",
    };
    let current = cursor.id.as_deref();
    let stop = lane.is_grouped().then(|| {
        current
            .and_then(|id| commits.clone().position(|c| c.id == id))
            .unwrap_or(0)
    });
    commits
        .enumerate()
        .map(|(ix, commit)| {
            let selected = current == Some(&commit.id);
            let merge = commit.parents.len() > 1;
            let row = div()
                .id(ElementId::NamedInteger(name.into(), ix as u64))
                .flex_shrink_0()
                .h(px(h))
                .when(ix + 1 < count, |d| d.mb(px(gap)))
                .pl(px(text_x))
                .pr(px(m.panel_pad_x))
                .flex()
                .flex_col()
                .justify_center()
                .rounded(px(m.popup_row_radius))
                .when(stop == Some(ix), |row| {
                    row.child(
                        div()
                            .absolute()
                            .inset_0()
                            .track_focus(&cursor.focus)
                            .child(focus_cycle::reveal(&cursor.focus)),
                    )
                })
                .when(selected, |d| {
                    d.bg(if focus {
                        theme.list_bg_focused
                    } else {
                        theme.list_bg_selected
                    })
                })
                .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                .when(ix > 0, |row| row.child(rail(0., dot_top)))
                .when(ix + 1 < count, |row| {
                    row.child(rail(dot_top + dot, h + gap))
                })
                .child(
                    div()
                        .absolute()
                        .left(px(x - dot / 2.))
                        .top(px(dot_top))
                        .size(px(dot))
                        .rounded_full()
                        .when(!merge, |d| d.bg(color))
                        .when(merge, |d| {
                            d.border(px(m.history_rail))
                                .border_color(color)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(div().size(px(dot / 3.)).rounded_full().bg(color))
                        }),
                )
                .child(
                    line_view(subject(commit), theme.text_primary).font_weight(FontWeight::MEDIUM),
                )
                .child(line_view(
                    format!("{}, {}", commit.author, weep_git::format_iso(&commit.date)),
                    theme.text_secondary,
                ));
            source.hit_area(lane, row, commit, cx).into_any_element()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Commit {
        Commit {
            id: "ab12cd34ef".into(),
            short_id: "ab12cd3".into(),
            summary: "Harvest".into(),
            author: "Mira".into(),
            date: String::new(),
            body: "\nCheck fruit.\n\nСверить остатки.".into(),
            parents: vec![],
        }
    }

    #[test]
    fn folded_branches_have_no_commit_stop_or_extra_scroll_rows() {
        let mut sync = SyncState {
            outgoing: vec![example(), example()],
            incoming: vec![example()],
            ..Default::default()
        };
        assert_eq!(sync.visible(Lane::Outgoing).len(), 2);
        assert!(sync.visible(Lane::Incoming).is_empty());
        assert_eq!(sync.row(Lane::Outgoing, 1), 2);
        sync.open_remote = true;
        assert_eq!(sync.visible(Lane::Incoming).len(), 1);
        assert_eq!(sync.row(Lane::Incoming, 0), 4);
        sync.closed_local = true;
        assert!(sync.visible(Lane::Outgoing).is_empty());
        assert_eq!(sync.row(Lane::Incoming, 0), 2);
    }

    #[test]
    fn unsynced_arrows_and_pages_stay_in_the_focused_branch() {
        use crate::list::Move::*;
        for (lane, count) in [(Lane::Outgoing, 46), (Lane::Incoming, 13)] {
            let last = count - 1;
            assert_eq!(lane.step(Some(1), count, PageDown, 5), Some(last));
            assert_eq!(lane.step(Some(last), count, PageUp, 5), Some(0));
            assert_eq!(lane.step(Some(0), count, Up, 5), Some(last));
            assert_eq!(lane.step(Some(last), count, Down, 5), Some(0));
            assert_eq!(lane.step(None, count, Down, 5), Some(0));
            assert_eq!(lane.step(None, 0, Up, 5), None);
        }
        assert_eq!(Lane::Local.step(Some(1), 46, PageDown, 5), Some(6));
    }

    #[test]
    fn only_a_file_scope_can_bind_a_historical_path() {
        let old = Path::new("src/old");
        let now = Path::new("src/new");
        let mut diff = RevisionDiff {
            source_id: None,
            target_id: Some(example().id),
            entries: vec![file("src/old")],
        };
        assert_eq!(history_file(&diff, old, now), Some((old, now)));
        assert_eq!(history_file(&diff, now, now), Some((now, now)));
        assert_eq!(history_file(&diff, old, Path::new("src")), None);
        assert_eq!(
            history_file(&diff, old, Path::new("s")),
            Some((old, Path::new("s")))
        );
        diff.entries[0] = StatusEntry {
            status: Status::Renamed,
            old_path: Some(old.into()),
            ..file("src/new")
        };
        assert_eq!(history_file(&diff, old, old), Some((now, now)));
        assert_eq!(history_file(&diff, old, Path::new("src")), None);
        let latest = Path::new("latest");
        assert_eq!(history_file(&diff, old, latest), Some((now, latest)));
    }

    #[test]
    fn keyboard_menu_defaults_to_a_visible_commit_after_filtering() {
        let first = example();
        let mut second = first.clone();
        second.id = "ce122c01ab".into();
        let commits = [&first, &second];
        assert_eq!(commit_at_cursor(&commits, None).unwrap().1.id, first.id);
        assert_eq!(commit_at_cursor(&commits, Some(&second.id)).unwrap().0, 1);
        assert_eq!(
            commit_at_cursor(&commits[..1], Some(&second.id))
                .unwrap()
                .1
                .id,
            first.id
        );
        assert!(commit_at_cursor(&[], None).is_none());
    }

    fn file(path: &str) -> StatusEntry {
        StatusEntry {
            path: path.into(),
            old_path: None,
            staged: false,
            unstaged: true,
            status: Status::Modified,
        }
    }

    fn amending() -> GitOptions {
        GitOptions {
            amend: Some(AmendDraft {
                previous: "ordinary draft".into(),
                branch: "main".into(),
                commit: example(),
                stale: false,
                diff: Arc::new(RevisionDiff {
                    source_id: None,
                    target_id: Some(example().id),
                    entries: vec![file("/w/src/a"), file("/w/src/b")],
                }),
            }),
            ..GitOptions::default()
        }
    }

    #[test]
    fn stale_amend_neither_exposes_head_files_nor_becomes_a_regular_commit() {
        let mut opts = amending();
        let id = example().id;
        for (branch, head) in [
            (Some("other"), Some(id.as_str())),
            (Some("main"), Some("different")),
            (Some("main"), None),
        ] {
            assert_eq!(opts.sync_drafts(branch, head, None, None, "edited"), None);
            assert!(opts.amending());
            assert!(opts.current_amend().is_none());
            for skin in [Skin::Fleet, Skin::Tui] {
                assert!(opts.navigation(&[], Path::new("/w"), skin).is_empty());
            }
        }
        assert_eq!(opts.amend.unwrap().previous, "ordinary draft");
    }

    #[test]
    fn operation_message_is_separate_from_both_amend_drafts() {
        let mut opts = amending();
        let merge = MergeState {
            operation: weep_git::Operation::Merge,
            ours: "main".into(),
            theirs: "feature".into(),
            subject: "Feature changes".into(),
        };
        let id = example().id;
        let sync = |opts: &mut GitOptions, was, now, typed: &str| {
            opts.sync_drafts(Some("main"), Some(&id), was, now, typed)
        };
        assert_eq!(
            sync(&mut opts, None, Some(&merge), "edited amend"),
            Some(merge.subject.clone())
        );
        assert!(!opts.amending());
        assert!(opts.head_files(&[]).is_empty());
        assert_eq!(sync(&mut opts, Some(&merge), Some(&merge), "custom"), None);
        assert_eq!(
            sync(&mut opts, Some(&merge), None, "custom").as_deref(),
            Some("edited amend")
        );
        assert_eq!(opts.current_amend().unwrap().previous, "ordinary draft");
    }

    #[test]
    fn successive_rebase_stops_do_not_replace_the_original_draft() {
        let mut opts = GitOptions::default();
        let first = MergeState {
            operation: weep_git::Operation::Rebase,
            ours: "main".into(),
            theirs: "feature".into(),
            subject: "First".into(),
        };
        let second = MergeState {
            subject: "Second".into(),
            ..first.clone()
        };
        let mut sync = |was, now, text: &str| opts.sync_drafts(None, None, was, now, text);
        assert_eq!(sync(None, Some(&first), "First"), Some("First".into()));
        assert_eq!(
            sync(Some(&first), Some(&second), "edited replay"),
            Some("Second".into())
        );
        assert_eq!(sync(Some(&second), None, "Second"), Some("First".into()));
    }

    #[test]
    fn amend_excludes_working_files_before_grouping_and_suppresses_head_during_conflicts() {
        let mut opts = amending();
        let root = Path::new("/w");
        let mut live = [file("/w/src/a")];
        for skin in [Skin::Fleet, Skin::Tui] {
            assert_eq!(
                opts.navigation(&live, root, skin),
                [
                    NavRow::File(FileGroup::Changes, live[0].path.clone()),
                    NavRow::File(FileGroup::Head, "/w/src/b".into()),
                ]
            );
        }
        opts.group_by_directory = true;
        opts.folded[FileGroup::Changes as usize].insert("src".into());
        let rows = opts.navigation(&live, root, Skin::Fleet);
        assert_eq!(rows.len(), 5);
        assert!(matches!(rows[1], NavRow::Folder(FileGroup::Changes, ..)));
        assert!(matches!(rows[2], NavRow::Folder(FileGroup::Head, ..)));
        assert_eq!(rows[4], NavRow::File(FileGroup::Head, "/w/src/b".into()));
        live[0].status = Status::Conflict;
        assert_eq!(
            opts.navigation(&live, root, Skin::Fleet),
            [NavRow::File(FileGroup::Changes, live[0].path.clone())]
        );
    }

    #[test]
    fn search_includes_description_author_and_full_id_respecting_author_filter() {
        let c = example();
        assert!(matches(&c, "остатки", None));
        assert!(matches(&c, "mira", None));
        assert!(matches(&c, "ab12cd34", None));
        assert!(!matches(&c, "orange", None));
        assert!(matches(&c, "harvest", None));
    }

    #[test]
    fn list_preview_keeps_the_first_paragraph_only() {
        let mut c = example();
        assert_eq!(subject(&c), "Harvest  Check fruit.");
        c.body.clear();
        assert_eq!(subject(&c), "Harvest");
    }
}
