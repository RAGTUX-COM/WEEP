//! The Changed Files tab (M4, batch 10: `docs/fleet-probe.md`, ninth pass):
//! a header row with a tri-state checkbox and "2/4 files", then one card per
//! changed file 6 inside the island. The selected card has a rounded header
//! (checkbox, icon, name in the status colour, a pencil and Revert when
//! available). Opening it adds a 6 px gap and the side-by-side diff:
//! the old text with its numbers right-aligned before a 2 px separator, the
//! new numbers and text after it, editor line spacing, unchanged runs collapsed to a
//! wavy separator, added rows washed in `diff.added`, and each change's
//! first row carrying a checkbox in the new numbers' column that stages or
//! unstages that change alone (`weep_git::Repo::toggle_hunk`). Collapsed
//! files are 42 px rows. `diff/two-files` and `diff/with-clipboard` show
//! the same view over two texts of their own. A conflicted file's card
//! shows Fleet's three panes instead (`diff_view/merge.rs`), whatever
//! `git.enable3WayDiffView` says: Fleet 1.48 showed the same card with the
//! key true and false (the git probe's merge-23, merge-24).

use crate::actions::GitRevert;
use crate::assets::{file_icon, icon};
use crate::checkbox::{checkbox, CheckState};
use crate::editor::{expanded_text, TextMetrics, ViewOptions};
use crate::focus_cycle::{self, FocusNext, FocusPrev};
use crate::git_tool::{status_glyph, status_mark, status_text_color, tui_list, GitEdit};
use crate::keymap::hint_for;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{
    metrics::{DIFF_CONTEXT_AFTER, DIFF_CONTEXT_LINES},
    Metrics, Theme,
};
use crate::tooltip::Tooltip;
use gpui::{
    canvas, div, point, prelude::*, px, App, Context, ElementId, EventEmitter, FocusHandle,
    Focusable, Hsla, MouseButton, Pixels, Point, ScrollHandle, SharedString, StyledText, TextRun,
    Window,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use weep_git::{
    changes_from_ops, diff_lines, ops_from_hunks, Change, IndexDiff, LineOp, Repo, RevisionDiff,
    Staging, Status, StatusEntry,
};
use weep_syntax::{Highlighter, Language, Span};

mod align;
mod amend;
mod columns;
mod fold;
mod gutter;
mod header;
mod highlights;
mod line_end;
mod live;
mod merge;
mod reading;
mod single;
mod staged;
mod worktree;
use live::ReadScope;
pub use merge::MergeAct;
use merge::{MergeCard, MergeEditor};

/// Finds the document an editor has open for a path, if any.
pub type OpenDocuments = Rc<dyn Fn(&Path, &App) -> Option<gpui::Entity<crate::document::Document>>>;

#[derive(Clone, Debug)]
pub enum DiffViewEvent {
    /// git refused something the view asked for: a notification.
    Failed {
        title: String,
        message: String,
    },
    /// An Accept button of a conflicted card: its two-row menu, hung at
    /// `position`; the workspace asks `merge_menu` for the rows.
    MergeMenu {
        position: Point<Pixels>,
        card: usize,
        side: weep_git::Side,
    },
    Stage(crate::git_tool::IndexEdit),
    /// Files were staged or unstaged: the workspace re-reads git.
    Changed,
    /// The pencil: open the file in an editor.
    Open(PathBuf),
    /// The Revert button: the workspace confirms (`git.revert.confirm`) and reverts.
    Revert(StatusEntry),
    /// A right click in a conflicted card's result pane: the editor's own
    /// menu, for that editor (Fleet's merge-07).
    EditorMenu {
        editor: gpui::Entity<crate::editor::EditorView>,
        position: Point<Pixels>,
    },
    /// A change's "»": the file's document takes `text` in one edit, if it
    /// still holds `shown` (what the card was built from).
    RevertChange {
        path: PathBuf,
        shown: String,
        text: String,
    },
    /// A right click on a diff row: the one-row "Copy" menu (ninth pass).
    ContextMenu {
        position: Point<Pixels>,
        text: String,
    },
    Copied(String),
}

type WordSpan = (std::ops::Range<usize>, Tone);

/// One file the tab compares: the repository's change, or two texts of the
/// caller's (`diff/two-files`, `diff/with-clipboard`).
#[derive(Clone, Debug)]
pub struct DiffSource {
    /// What the rows are keyed by: the path, or the title.
    pub key: String,
    pub title: String,
    /// The folder shown after the name on a collapsed row.
    pub folder: Option<String>,
    /// Also used to reveal a live change, even after deletion.
    pub path: Option<PathBuf>,
    /// Only a live change can be staged or reverted. History keeps the
    /// status for display separately, even in a comparison with the disk.
    pub entry: Option<StatusEntry>,
    /// The texts; None on one side is a file that does not exist there.
    pub old: Option<String>,
    pub new: Option<String>,
}

impl DiffSource {
    fn edit_path(&self) -> Option<&PathBuf> {
        self.path.as_ref().filter(|_| {
            !self
                .entry
                .as_ref()
                .is_some_and(|e| e.status == Status::Deleted)
        })
    }

    fn revert_entry(&self) -> Option<&StatusEntry> {
        self.entry
            .as_ref()
            .filter(|e| crate::git_tool::show_revert(e))
    }

    fn file(root: &Path, path: &Path) -> Self {
        Self {
            key: path.to_string_lossy().into_owned(),
            title: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            folder: path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .filter(|p| !p.is_empty()),
            path: None,
            entry: None,
            old: None,
            new: None,
        }
    }

    /// Two texts with names, for the diff actions.
    pub fn texts(title: String, path: Option<PathBuf>, old: String, new: String) -> DiffSource {
        DiffSource {
            key: title.clone(),
            title,
            folder: None,
            path,
            entry: None,
            old: Some(old),
            new: Some(new),
        }
    }
}

/// One half of a diff row.
struct Side {
    number: usize,
    text: SharedString,
    spans: Vec<(std::ops::Range<usize>, &'static str)>,
}

impl Side {
    fn new(line: &Line, spans: &[Span], row: usize) -> Self {
        Self {
            number: row + 1,
            text: line.text.to_owned().into(),
            spans: line_spans(line, spans),
        }
    }

    fn styled(&self, theme: &Theme, options: &ViewOptions) -> StyledText {
        let (text, runs) = options.styled_line(&self.text, &self.spans, theme);
        StyledText::new(text).with_runs(runs)
    }
}

enum DiffRow {
    /// A line on either side; `changed` washes the row. The first row of
    /// each change carries its index (`hunk`), where its checkbox sits.
    Pair {
        old: Option<Side>,
        new: Option<Side>,
        changed: bool,
        hunk: Option<usize>,
        marker: Option<gutter::Marker>,
        /// A changed row's change, and how it looks.
        look: Option<RowLook>,
    },
    Fold(fold::Fold),
}

/// What a change is: lines only the new text has, only the old one, or
/// lines of both. The whole change takes one wash (Fleet's hunk-01: a
/// change of a line replaced by three is blue on all its rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Added,
    Deleted,
    Modified,
}

/// A changed row's place in its change and the changed words on it, as
/// byte ranges of each side's display text with their tone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RowLook {
    change: usize,
    tone: Tone,
    first: bool,
    last_old: bool,
    last_new: bool,
    old_words: Vec<WordSpan>,
    new_words: Vec<WordSpan>,
}

enum CardRows {
    Split(SplitRows),
    File(single::File),
}

struct SplitRows {
    viewport: Rc<columns::Viewport>,
    paired: Vec<DiffRow>,
    panes: Vec<reading::Pane>,
    previews: Vec<staged::Preview>,
    context: Option<Box<fold::ContextLines>>,
}

struct CardColumns {
    viewport: Rc<columns::Viewport>,
    gutter: gutter::Columns,
    old: highlights::Column,
    new: highlights::Column,
}

impl Tone {
    fn wash(self, theme: &Theme) -> Hsla {
        match self {
            Tone::Added => theme.diff_added_bg,
            Tone::Deleted => theme.diff_deleted_bg,
            Tone::Modified => theme.diff_modified_bg,
        }
    }

    fn word(self, theme: &Theme) -> Hsla {
        match self {
            Tone::Added => theme.diff_added_word,
            Tone::Deleted => theme.diff_deleted_word,
            Tone::Modified => theme.diff_modified_word,
        }
    }
}

type InlineWords = Vec<Vec<WordSpan>>;

fn change_words(old: &[&str], new: &[&str]) -> (InlineWords, InlineWords) {
    if old.is_empty() || new.is_empty() {
        return (vec![Vec::new(); old.len()], vec![Vec::new(); new.len()]);
    }
    if old == new {
        let rows: Vec<_> = old
            .iter()
            .map(|line| vec![(0..expanded_text(line).len(), Tone::Modified)])
            .collect();
        return (rows.clone(), rows);
    }
    let (a, b) = (old.join("\n"), new.join("\n"));
    use weep_git::WordChange;
    use Tone::*;
    let changes = weep_git::words::inline_diff(&a, &b);
    let horizontal = |s: &str| s.bytes().all(|c| matches!(c, b' ' | b'\t'));
    let spacing = |c: &WordChange| horizontal(&a[c.old.clone()]) && horizontal(&b[c.new.clone()]);
    let groups = changes.chunk_by(|first, last| {
        let between = &a[first.old.end..last.old.start];
        let op = between.trim_matches([' ', '\t']);
        !op.is_empty()
            && op.bytes().all(|c| c.is_ascii_punctuation() && c != b'_')
            && spacing(first)
            && spacing(last)
    });
    let mut left = Vec::new();
    let mut right = Vec::new();
    for group in groups {
        let (first, last) = (&group[0], &group[group.len() - 1]);
        let (before, after) = match group {
            [c] if !c.old.is_empty() && !c.new.is_empty() => (Modified, Modified),
            _ => (Deleted, Added),
        };
        left.push((first.old.start..last.old.end, before));
        right.push((first.new.start..last.new.end, after));
    }
    fn split(text: &str, lines: &[&str], ranges: &[WordSpan]) -> InlineWords {
        let mut rows =
            weep_git::words::line_segments(text, ranges, |w| &w.0, |w, _, part| Some((part, w.1)));
        for (line, words) in lines.iter().zip(&mut rows) {
            crate::editor::expand_ranges(line, words.iter_mut().map(|(r, _)| r));
        }
        rows
    }
    (split(&a, old, &left), split(&b, new, &right))
}

/// A changed file's two texts and git's hunks for it, read on the
/// background executor (each can take seconds on a network share).
#[derive(PartialEq, Eq)]
struct Loaded {
    old: Option<String>,
    new: Option<String>,
    hunks: Option<Vec<weep_git::Hunk>>,
    /// The staged and unstaged hunks, for each change's checkbox.
    index: Result<Arc<IndexDiff>, String>,
    /// An unmerged file's stages merged three ways, when conflicts show
    /// in three panes; the card draws this and none of the above.
    conflict: Option<weep_git::FileConflict>,
}

enum CardRead {
    Live(StatusEntry),
    Committed(Arc<RevisionDiff>, usize),
}

impl CardRead {
    fn load(self, repo: &Repo) -> anyhow::Result<Loaded> {
        match self {
            Self::Live(entry) => Loaded::read(repo, &entry),
            Self::Committed(diff, ix) => {
                let (old, new) = repo.revision_texts(&diff, &diff.entries[ix])?;
                Ok(Loaded {
                    old,
                    new,
                    hunks: None,
                    index: Err("This change is already committed.".into()),
                    conflict: None,
                })
            }
        }
    }
}

impl Loaded {
    fn read(repo: &Repo, entry: &StatusEntry) -> anyhow::Result<Loaded> {
        if entry.status == Status::Conflict {
            // The result kept beside the repository, if the card was
            // worked on before (in this tab or an earlier one).
            let kept = repo
                .stages(&entry.path)
                .ok()
                .flatten()
                .and_then(|stages| repo.load_result(&stages));
            if let Ok(Some(conflict)) = repo.conflict(&entry.path, kept.as_deref()) {
                return Ok(Loaded {
                    old: None,
                    new: None,
                    hunks: None,
                    index: Err("Resolve conflicts before staging changes.".into()),
                    conflict: Some(conflict),
                });
            }
        }
        let (old, new) = repo.changed_texts(entry)?;
        if entry.status == Status::Recreated {
            return Ok(Loaded {
                old,
                new,
                hunks: None,
                index: Err("Deletion staged. Use Add or Unstage on the whole file.".into()),
                conflict: None,
            });
        }
        let index = repo
            .index_diff(entry)
            .map(Arc::new)
            .map_err(|e| format!("{e:#}"));
        let hunks = if entry.status == Status::Untracked {
            None
        } else {
            old.as_deref()
                .zip(new.as_deref())
                .and_then(|(head, disk)| index.as_ref().ok()?.combined_hunks(head, disk))
                .or_else(|| repo.file_diff(entry).ok())
        };
        Ok(Loaded {
            old,
            new,
            hunks,
            index,
            conflict: None,
        })
    }
}

pub enum RevisionTitle {
    Commit(String),
    Comparison(String),
}

/// A file list and its outstanding reads. Dropping a card's
/// task on collapse cancels delivery even if it is opened again at once.
struct RevisionCards {
    title: RevisionTitle,
    repo: Repo,
    diff: Arc<RevisionDiff>,
    /// A pinned commit can be reached from several file histories.
    history_files: HashMap<PathBuf, PathBuf>,
    reads: HashMap<usize, gpui::Task<()>>,
    errors: HashMap<usize, String>,
    disk: Vec<Option<worktree::Stamp>>,
    refresh_error: Option<String>,
}

impl RevisionCards {
    fn new(repo: Repo, diff: Arc<RevisionDiff>, title: RevisionTitle) -> Self {
        Self {
            title,
            repo,
            diff,
            history_files: HashMap::new(),
            reads: HashMap::new(),
            errors: HashMap::new(),
            disk: Vec::new(),
            refresh_error: None,
        }
    }

    fn sources(&self) -> Vec<DiffSource> {
        self.diff
            .entries
            .iter()
            .map(|e| DiffSource::file(&self.repo.root, &e.path))
            .collect()
    }

    fn index_of(&self, path: &Path) -> Option<usize> {
        let path = self.repo.root.join(path);
        self.diff.entries.iter().position(|e| e.path == path)
    }

    fn bind_history_file(&mut self, then: &Path, now: &Path) -> Option<usize> {
        if !matches!(self.title, RevisionTitle::Commit(_)) {
            return None;
        }
        let ix = self.index_of(then)?;
        self.history_files.insert(then.to_owned(), now.to_owned());
        // A different file could already have occupied the destination
        // in this commit. Its edit must prove its identity too.
        self.history_files
            .entry(now.to_owned())
            .or_insert_with(|| now.to_owned());
        Some(ix)
    }

    fn history_edit(&self, path: &Path) -> Option<GitEdit> {
        if !matches!(self.title, RevisionTitle::Commit(_)) {
            return None;
        }
        GitEdit::for_commit(
            &self.diff,
            path,
            self.history_files.get(path).map(PathBuf::as_path),
        )
    }
}

#[derive(Default)]
struct OpenCards {
    manual: HashSet<String>,
    preview: Option<String>,
}

impl OpenCards {
    fn contains(&self, key: &str) -> bool {
        self.preview.as_deref() == Some(key) || self.manual.contains(key)
    }

    fn is_empty(&self) -> bool {
        self.preview.is_none() && self.manual.is_empty()
    }

    fn keep(&mut self, key: &str) {
        if let Some(preview) = self.preview.take_if(|p| p == key) {
            self.manual.insert(preview);
        }
    }

    fn toggle(&mut self, key: &str) {
        if self.preview.as_deref() == Some(key) {
            self.preview = None;
        } else if !self.manual.remove(key) {
            self.manual.insert(key.to_owned());
        }
    }

    fn reveal(&mut self, key: &str) -> Option<String> {
        if self.preview.as_deref() == Some(key) {
            return None;
        }
        let previous = self.preview.take();
        if !self.manual.contains(key) {
            self.preview = Some(key.to_owned());
        }
        previous
    }

    fn retain(&mut self, keys: &HashSet<&str>) {
        self.manual.retain(|key| keys.contains(key.as_str()));
        if self
            .preview
            .as_deref()
            .is_some_and(|key| !keys.contains(key))
        {
            self.preview = None;
        }
    }
}

pub struct DiffView {
    /// Only Changed Files can write the index.
    repo: Option<Repo>,
    revision: Option<RevisionCards>,
    amend: Option<amend::AmendCards>,
    /// None for the repository's changed files; a title for a custom diff.
    custom_title: Option<String>,
    sources: Vec<DiffSource>,
    expanded: OpenCards,
    rows: HashMap<String, CardRows>,
    /// The open cards' changes, by key, in the order of the rows' `hunk`.
    changes: HashMap<String, Vec<Change>>,
    /// The open cards of conflicted files shown in three panes, by key.
    merges: HashMap<String, MergeCard>,
    /// The editors on the conflicted cards' results, by key (the results
    /// themselves are `merge::MergeResults`' documents).
    merge_editors: HashMap<String, MergeEditor>,
    /// The workspace's open documents, for the work tree's file of a
    /// conflict: its unsaved edits are never written over.
    open_documents: Option<OpenDocuments>,
    /// The merge or rebase that stopped: its sides' names for the Accept
    /// buttons.
    merge_state: Option<weep_git::MergeState>,
    loaded: HashMap<String, Result<Loaded, String>>,
    reads: live::Reads,
    /// Ignore clicks dispatched against a previous row layout.
    load_generation: u64,
    /// A refresh is reading the changed files on the background executor;
    /// one asked for meanwhile runs after it.
    refreshing: bool,
    refresh_again: bool,
    pending_expand: Option<PathBuf>,
    highlighter: Highlighter,
    options: ViewOptions,
    focus_handle: FocusHandle,
    last_text_focus: Option<gpui::WeakFocusHandle>,
    reading: Option<reading::Reader>,
    find: reading::Finder,
    scroll: ScrollHandle,
    zoom: f32,
    /// The tui skin's body in whole cells, as last laid out.
    tui_grid: Rc<std::cell::Cell<(usize, usize)>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's first visible row of the boxes (rule 6: whole rows).
    tui_scroll: RowScroll,
    /// The box `expand` opened, for the tui skin to scroll to its top.
    tui_reveal: Option<String>,
    /// The open documents' texts and what the cards showed of them.
    docs: DocTexts,
    /// The mono font's advance at the diff's size, as last rendered: where
    /// the changed words' rects stand.
    advance: f32,
    /// The card the keys are on (Up and Down walk the cards, `list.rs`).
    cursor: Option<usize>,
    /// The tab's stops besides the cards (`focus_cycle.rs`); the cursor's
    /// card's buttons are stops, the other cards' are not.
    stops: DiffStops,
    /// Which of them held the focus when the tab was last rendered, and
    /// whether the cards did.
    ring: Option<DiffStop>,
    list_focused: bool,
}

/// A stop of the Changed Files tab besides the list of cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiffStop {
    CheckAll,
    /// The cursor card's pencil.
    Edit,
    /// Its Revert, or "Mark Resolved" on a conflict.
    Revert,
    /// A conflicted card's Accept buttons: ours (0), theirs (1).
    Accept(usize),
    /// "Merge Simple Changes".
    Simple,
}

pub(crate) struct DiffStops {
    check_all: FocusHandle,
    edit: FocusHandle,
    revert: FocusHandle,
    split: FocusHandle,
    accept: [FocusHandle; 2],
    simple: FocusHandle,
    /// Where the cursor card's Accept buttons were last laid out, for
    /// their menus when a key presses them.
    pub(crate) accept_at: Rc<std::cell::Cell<[gpui::Bounds<Pixels>; 2]>>,
}

impl DiffStops {
    fn new(cx: &mut App) -> DiffStops {
        DiffStops {
            check_all: cx.focus_handle(),
            edit: cx.focus_handle(),
            revert: cx.focus_handle(),
            split: cx.focus_handle(),
            accept: [cx.focus_handle(), cx.focus_handle()],
            simple: cx.focus_handle(),
            accept_at: Rc::default(),
        }
    }

    pub(crate) fn handle(&self, stop: DiffStop) -> &FocusHandle {
        match stop {
            DiffStop::CheckAll => &self.check_all,
            DiffStop::Edit => &self.edit,
            DiffStop::Revert => &self.revert,
            DiffStop::Accept(k) => &self.accept[k.min(1)],
            DiffStop::Simple => &self.simple,
        }
    }

    fn focused(&self, window: &Window) -> Option<DiffStop> {
        [
            DiffStop::CheckAll,
            DiffStop::Edit,
            DiffStop::Revert,
            DiffStop::Accept(0),
            DiffStop::Accept(1),
            DiffStop::Simple,
        ]
        .into_iter()
        .find(|s| self.handle(*s).is_focused(window))
    }
}

/// The tab follows the open documents, as Fleet's does: a card shows a
/// file's document when one is open, so a change reverted from the card
/// (an edit of the document) leaves it at once, unsaved (hunk-05).
#[derive(Default)]
struct DocTexts {
    live: HashMap<PathBuf, String>,
    /// The two texts each repository card's rows were built from, by key.
    shown: HashMap<String, (String, String)>,
    /// The change last clicked, `(card, change)`: what the `git/revert`
    /// chord reverts while the tab has the focus.
    current: Option<(usize, usize)>,
}

impl DocTexts {
    fn forget(&mut self, ix: usize, key: &str) {
        self.shown.remove(key);
        if self.current.is_some_and(|(card, _)| card == ix) {
            self.current = None;
        }
    }

    // An ordinal by itself is not a stable identity: typing a line above
    // a selected change can make Revert point at a different change.
    fn remember(&mut self, ix: usize, key: &str, texts: (String, String), same_ranges: bool) {
        if !same_ranges || self.shown.get(key) != Some(&texts) {
            self.forget(ix, key);
            self.shown.insert(key.to_owned(), texts);
        }
    }
}

fn working_card(sources: &[DiffSource], path: &Path) -> Option<usize> {
    let mut child = None;
    for (ix, source) in sources.iter().enumerate() {
        let Some(file) = source.path.as_deref() else {
            continue;
        };
        if file == path {
            return Some(ix);
        }
        if child.is_none() && source.entry.is_some() && file.starts_with(path) {
            child = Some(ix);
        }
    }
    child
}

impl EventEmitter<DiffViewEvent> for DiffView {}

impl Focusable for DiffView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl DiffView {
    fn empty(cx: &mut Context<Self>) -> Self {
        DiffView {
            repo: None,
            revision: None,
            amend: None,
            custom_title: None,
            sources: Vec::new(),
            expanded: OpenCards::default(),
            rows: HashMap::new(),
            changes: HashMap::new(),
            merges: HashMap::new(),
            merge_editors: HashMap::new(),
            open_documents: None,
            merge_state: None,
            loaded: HashMap::new(),
            reads: live::Reads::default(),
            load_generation: 0,
            refreshing: false,
            refresh_again: false,
            pending_expand: None,
            highlighter: Highlighter::new(),
            options: ViewOptions::current(cx),
            focus_handle: cx.focus_handle(),
            last_text_focus: None,
            reading: None,
            find: Default::default(),
            scroll: ScrollHandle::new(),
            zoom: 0.,
            tui_grid: Rc::default(),
            tui_bars: Default::default(),
            tui_scroll: RowScroll::default(),
            tui_reveal: None,
            docs: DocTexts::default(),
            advance: 0.,
            cursor: None,
            stops: DiffStops::new(cx),
            ring: None,
            list_focused: false,
        }
    }

    /// The repository's changed files.
    pub fn changed_files(
        repo: Option<Repo>,
        file: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(cx);
        view.repo = repo;
        view.show_changes(file, cx);
        view
    }

    /// Two texts (or more) the caller compares, every card open.
    pub fn custom(title: String, sources: Vec<DiffSource>, cx: &mut Context<Self>) -> Self {
        let mut view = Self::empty(cx);
        view.custom_title = Some(title);
        view.expanded.manual = sources.iter().map(|s| s.key.clone()).collect();
        view.cursor = (!sources.is_empty()).then_some(0);
        view.sources = sources;
        view.rebuild(cx);
        view
    }

    /// A commit or branch comparison starts with just the file names.
    /// The order is the same as in the list that opens this tab.
    pub fn revision(
        repo: Repo,
        diff: Arc<RevisionDiff>,
        title: RevisionTitle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::empty(cx);
        let revision = RevisionCards::new(repo, diff, title);
        view.sources = revision.sources();
        view.cursor = (!view.sources.is_empty()).then_some(0);
        view.revision = Some(revision);
        view.scan_revision(true, cx);
        view
    }

    pub fn commit_revision(&self, root: &Path, id: &str) -> Option<&Arc<RevisionDiff>> {
        let cards = self.revision.as_ref()?;
        (cards.repo.root == root
            && cards.diff.target_id.as_deref() == Some(id)
            && matches!(cards.title, RevisionTitle::Commit(_)))
        .then_some(&cards.diff)
    }

    pub fn revision_diff(&self) -> Option<&Arc<RevisionDiff>> {
        self.revision.as_ref().map(|revision| &revision.diff)
    }

    pub(crate) fn bind_history_file(&mut self, then: &Path, now: &Path, cx: &mut Context<Self>) {
        let Some(cards) = &mut self.revision else {
            return;
        };
        if let Some(ix) = cards.bind_history_file(then, now) {
            // F4 and the pencil send the historical path. The file can
            // still be edited even if that name no longer exists on disk.
            self.sources[ix].path = Some(then.to_owned());
            cx.notify();
        }
    }

    pub(crate) fn git_edit(&self, path: &Path) -> GitEdit {
        self.revision
            .as_ref()
            .and_then(|r| r.history_edit(path))
            .unwrap_or_else(|| GitEdit::Working(path.to_owned()))
    }

    fn revision_entry(&self, ix: usize) -> Option<&StatusEntry> {
        if let Some(cards) = &self.amend {
            return cards.entry(ix);
        }
        self.revision_diff()?.entries.get(ix)
    }

    /// How the view finds the workspace's open documents.
    pub fn set_open_documents(&mut self, find: OpenDocuments) {
        self.open_documents = Some(find);
    }

    pub fn is_changed_files(&self) -> bool {
        self.custom_title.is_none() && self.revision.is_none()
    }

    pub fn title(&self) -> String {
        if let Some(cards) = &self.revision {
            let (RevisionTitle::Commit(title) | RevisionTitle::Comparison(title)) = &cards.title;
            return title.clone();
        }
        self.custom_title
            .clone()
            .unwrap_or_else(|| "Changed Files".to_string())
    }

    /// Reads the changed files again (the workspace calls this with every
    /// git refresh); the open cards' diffs are rebuilt from disk. Git runs
    /// on the background executor; the tab follows once it has answered.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            self.refresh_again = true;
            return;
        }
        let Some(repo) = self.repo.clone() else {
            self.scan_revision(false, cx);
            return;
        };
        self.refreshing = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let entries = repo.status_entries()?;
                    let conflicts = entries.iter().any(|e| e.status == Status::Conflict);
                    let state = conflicts.then(|| repo.merge_state()).flatten();
                    Ok::<_, anyhow::Error>((entries, state))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.refreshing = false;
                match result {
                    Ok((entries, state)) => {
                        this.merge_state = state;
                        this.reads.error = None;
                        this.apply_entries(entries, cx);
                    }
                    Err(error) => {
                        this.reads.error = Some(format!("Cannot refresh changes: {error:#}"));
                        cx.notify();
                    }
                }
                if std::mem::take(&mut this.refresh_again) {
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    /// The changed files a refresh read: the cards, the ones that stay
    /// open, and a read of their texts.
    fn apply_entries(&mut self, mut entries: Vec<StatusEntry>, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        // A path may have become a conflict, a rename or a replacement.
        // Such a read belongs to the old card, even if its key still exists.
        let prior: HashMap<_, _> = self
            .sources
            .iter()
            .filter_map(|s| {
                let entry = s.entry.as_ref()?;
                Some((&entry.path, (entry, &s.key)))
            })
            .collect();
        for entry in &entries {
            if let Some((old, key)) = prior.get(&entry.path) {
                if *old != entry {
                    self.reads.invalidate(key);
                    self.loaded.remove(*key);
                }
            }
        }
        crate::git_tool::sort_changes(&mut entries, &repo.root);
        let sources = entries
            .into_iter()
            .map(|entry| {
                let mut source = DiffSource::file(&repo.root, &entry.path);
                source.path = Some(entry.path.clone());
                source.entry = Some(entry);
                source
            })
            .collect();
        self.replace_live(sources);
        if let Some(path) = self.pending_expand.take() {
            if let Some(ix) = self.card_for_path(&path) {
                self.select_card(ix);
                self.expanded.reveal(&self.sources[ix].key);
            } else if self.refresh_again {
                self.pending_expand = Some(path);
            }
        }
        if self.expanded.is_empty()
            && cx
                .global::<crate::settings::AppSettings>()
                .settings
                .ff_expand_git_diff_by_default()
        {
            self.expanded.manual = self.sources.iter().map(|s| s.key.clone()).collect();
        }
        self.schedule_cards(ReadScope::All, cx);
    }

    fn replace_sources(&mut self, sources: Vec<DiffSource>) {
        let retained = self
            .cursor
            .and_then(|ix| self.sources.get(ix))
            .and_then(|old| sources.iter().position(|s| s.key == old.key));
        if self.cursor != retained || retained.is_none() {
            self.docs.current = None;
            self.keep_card_at_top(retained);
        }
        self.cursor = retained.or_else(|| (!sources.is_empty()).then_some(0));
        self.sources = sources;
        if !self.expanded.is_empty() {
            self.expanded
                .retain(&self.sources.iter().map(|s| s.key.as_str()).collect());
        }
    }

    fn card_for_path(&self, path: &Path) -> Option<usize> {
        working_card(&self.sources, path).or_else(|| {
            (0..self.sources.len())
                .find(|&ix| self.revision_entry(ix).is_some_and(|e| e.path == path))
        })
    }

    fn select_card(&mut self, ix: usize) {
        self.cursor = Some(ix);
        self.docs.current = None;
        self.tui_reveal = Some(self.sources[ix].key.clone());
        self.scroll.scroll_to_top_of_item(ix);
    }

    fn enter_card(&mut self, ix: usize, change: Option<usize>) {
        self.pending_expand = None;
        self.cursor = Some(ix);
        self.docs.current = change.map(|c| (ix, c));
        self.expanded.keep(&self.sources[ix].key);
    }

    pub fn show_changes(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let index = file.as_deref().and_then(|path| self.card_for_path(path));
        let Some(ix) = index.filter(|_| self.reads.error.is_none()) else {
            self.pending_expand = file;
            return self.refresh(cx);
        };
        self.pending_expand = None;
        self.select_card(ix);
        self.expanded.reveal(&self.sources[ix].key);
        self.schedule_cards(ReadScope::Selected(ix), cx);
    }

    /// Keep cards the user opened by hand. Only the previous file preview
    /// should close as the selection moves through the history pane.
    pub fn reveal_revision(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(ix) = self.revision.as_ref().and_then(|r| r.index_of(path)) else {
            return;
        };
        self.select_card(ix);
        let key = self.sources[ix].key.clone();
        let open = self.expanded.contains(&key);
        if let Some(previous) = self.expanded.reveal(&key) {
            self.sync_revision_card(previous, cx);
        }
        if open {
            cx.notify();
        } else {
            self.sync_revision_card(key, cx);
        }
    }

    fn toggle_expanded(&mut self, key: String, cx: &mut Context<Self>) {
        self.pending_expand = None;
        self.docs.current = None;
        self.expanded.toggle(&key);
        if self.revision.is_some() {
            self.sync_revision_card(key, cx);
        } else {
            self.schedule_cards(ReadScope::Missing, cx);
        }
    }

    fn sync_revision_card(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(revision) = &mut self.revision else {
            return;
        };
        let Some(ix) = self.sources.iter().position(|s| s.key == key) else {
            return;
        };
        if !self.expanded.contains(&key) {
            revision.reads.remove(&ix);
            revision.errors.remove(&ix);
            self.rows.remove(&key);
        } else {
            let repo = revision.repo.clone();
            let diff = revision.diff.clone();
            let read = cx.spawn(async move |this, cx| {
                let reading = diff.clone();
                let result = cx
                    .background_spawn(
                        async move { repo.revision_texts(&reading, &reading.entries[ix]) },
                    )
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let Some(revision) = &mut this.revision else {
                        return;
                    };
                    if !Arc::ptr_eq(&revision.diff, &diff) {
                        return;
                    }
                    revision.reads.remove(&ix);
                    revision.errors.remove(&ix);
                    match result {
                        Ok((old, new)) => {
                            let language = Language::from_path(&revision.diff.entries[ix].path);
                            let (rows, _) = this.comparison(
                                &key,
                                old.as_deref(),
                                new.as_deref(),
                                None,
                                language,
                                cx,
                            );
                            this.rows.insert(key, rows);
                        }
                        Err(error) => {
                            this.rows.remove(&key);
                            revision
                                .errors
                                .insert(ix, format!("Cannot display diff: {error:#}"));
                        }
                    }
                    cx.notify();
                });
            });
            revision.reads.insert(ix, read);
        }
        cx.notify();
    }

    fn loaded_file(&self, key: &str) -> Result<&Loaded, &str> {
        self.loaded
            .get(key)
            .ok_or("Refreshing changes…")?
            .as_ref()
            .map_err(String::as_str)
    }

    fn read_error(&self, ix: usize) -> Option<&String> {
        match &self.revision {
            Some(cards) => cards.errors.get(&ix),
            None => self
                .loaded
                .get(&self.sources[ix].key)
                .and_then(|r| r.as_ref().err()),
        }
    }

    fn read_message(&self, ix: usize, theme: &Theme) -> gpui::Div {
        match self.read_error(ix) {
            Some(error) => div().text_color(theme.text_dangerous).child(error.clone()),
            None => div().text_color(theme.text_tertiary).child("Loading…"),
        }
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.sources.len() {
            if self.expanded.contains(&self.sources[ix].key) {
                self.rebuild_card(ix, cx);
            }
        }
        cx.notify();
    }

    fn rebuild_card(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let key = self.sources[ix].key.clone();
        let language = self.sources[ix]
            .path
            .as_deref()
            .or_else(|| self.revision_entry(ix).map(|e| e.path.as_path()))
            .and_then(Language::from_path);
        // A conflict in three panes.
        if let Some(conflict) = self.loaded_file(&key).ok().and_then(|l| l.conflict.clone()) {
            // The result so far is the document of these stages.
            let card = self.merge_card(&key, conflict, language, cx);
            self.rows.remove(&key);
            self.changes.remove(&key);
            self.docs.forget(ix, &key);
            self.merges.insert(key, card);
            return;
        }
        let Some((old, new, hunks)) = self.texts(ix) else {
            if self.loaded.get(&key).is_some_and(Result::is_err) {
                self.rows.remove(&key);
                self.changes.remove(&key);
                self.merges.remove(&key);
                self.merge_editors.remove(&key);
                self.docs.forget(ix, &key);
            }
            return;
        };
        self.merges.remove(&key);
        self.merge_editors.remove(&key);
        let (mut rows, changes) = self.comparison(
            &key,
            old.as_deref(),
            new.as_deref(),
            hunks.as_deref(),
            language,
            cx,
        );
        if let CardRows::Split(current) = &mut rows {
            if let Ok(Loaded {
                index: Ok(index),
                new: disk,
                ..
            }) = self.loaded_file(&key)
            {
                gutter::mark_rows(current, &changes, index, disk.as_deref(), new.as_deref());
            }
            if let (Some((a, b)), Some(CardRows::Split(prior))) =
                (self.docs.shown.get(&key), self.rows.get(&key))
            {
                let target = self
                    .reading
                    .as_mut()
                    .and_then(|r| r.target_for_refresh(prior, &self.find));
                current.keep_view(
                    prior,
                    target,
                    old.as_ref() == Some(a),
                    new.as_ref() == Some(b),
                );
            }
        }
        self.rows.insert(key.clone(), rows);
        match (old, new) {
            (Some(old), Some(new)) if self.sources[ix].entry.is_some() => {
                let same_ranges = self.changes.get(&key) == Some(&changes);
                self.docs.remember(ix, &key, (old, new), same_ranges);
            }
            _ => self.docs.forget(ix, &key),
        }
        self.changes.insert(key, changes);
    }

    fn comparison(
        &mut self,
        key: &str,
        old: Option<&str>,
        new: Option<&str>,
        hunks: Option<&[weep_git::Hunk]>,
        language: Option<Language>,
        cx: &mut Context<Self>,
    ) -> (CardRows, Vec<Change>) {
        if let Some((tone, text)) = single::source(old, new) {
            let file = match self.rows.remove(key) {
                Some(CardRows::File(prior)) if prior.matches(tone, text, language, cx) => prior,
                _ => single::File::new(tone, text, language, cx),
            };
            return (CardRows::File(file), single::changes(tone, text));
        }
        let old_spans = old
            .zip(language)
            .map(|(t, l)| self.highlighter.highlight(l, t.as_bytes()))
            .unwrap_or_default();
        let new_spans = new
            .zip(language)
            .map(|(t, l)| self.highlighter.highlight(l, t.as_bytes()))
            .unwrap_or_default();
        let (rows, changes) =
            Self::split_rows(old, new, hunks, old_spans, new_spans, Skin::current(cx));
        (CardRows::Split(rows), changes)
    }

    fn split_rows(
        old: Option<&str>,
        new: Option<&str>,
        hunks: Option<&[weep_git::Hunk]>,
        old_spans: Vec<Span>,
        new_spans: Vec<Span>,
        skin: Skin,
    ) -> (SplitRows, Vec<Change>) {
        let mut old_lines = old.map(lines).unwrap_or_default();
        let mut new_lines = new.map(lines).unwrap_or_default();
        // Git's own hunks pair the rows for a repository change (Fleet's
        // pairing); a custom diff, or hunks that do not fit, use WEEP's.
        let from_git =
            hunks.and_then(|hunks| ops_from_hunks(hunks, old_lines.len(), new_lines.len()));
        let mut ops = from_git.unwrap_or_else(|| diff_lines(&old_lines, &new_lines));
        let ends = phantoms(old, new);
        let has_end = ends.0.is_some() || ends.1.is_some();
        match ends {
            (Some(o), Some(n)) => {
                old_lines.push(o);
                new_lines.push(n);
                ops.push(LineOp::Keep(old_lines.len() - 1, new_lines.len() - 1));
            }
            (Some(o), None) => {
                old_lines.push(o);
                ops.push(LineOp::Remove(old_lines.len() - 1));
            }
            (None, Some(n)) => {
                new_lines.push(n);
                ops.push(LineOp::Add(new_lines.len() - 1));
            }
            (None, None) => {}
        }
        let changes = changes_from_ops(&ops);
        let end = if skin == Skin::Fleet {
            let end = if has_end { ops.pop() } else { None };
            line_end::align(&mut ops, end, &old_lines, &new_lines)
        } else {
            None
        };
        let side = |lines: &[Line], spans: &[Span], row: usize| -> Side {
            Side::new(&lines[row], spans, row)
        };
        let make = |op| match op {
            LineOp::Keep(o, n) => (
                Some(side(&old_lines, &old_spans, o)),
                Some(side(&new_lines, &new_spans, n)),
            ),
            LineOp::Remove(o) => (Some(side(&old_lines, &old_spans, o)), None),
            LineOp::Add(n) => (None, Some(side(&new_lines, &new_spans, n))),
        };
        let mut rows = build_rows(&ops, skin, make);
        if let Some(end) = end {
            rows.push(DiffRow::context(make(end)));
            line_end::finish(&mut rows);
        }
        let context = rows
            .iter()
            .any(|r| matches!(r, DiffRow::Fold(f) if f.len != 0))
            .then(|| {
                Box::new(fold::ContextLines {
                    old: fold::Snapshot::new(old.unwrap_or_default(), &old_lines, old_spans),
                    new: fold::Snapshot::new(new.unwrap_or_default(), &new_lines, new_spans),
                })
            });
        (
            SplitRows {
                viewport: Rc::default(),
                paired: rows,
                panes: reading::Pane::files(old, new),
                previews: Vec::new(),
                context,
            },
            changes,
        )
    }

    /// Only dirty documents override the working tree, keyed by path.
    pub fn set_documents(&mut self, live: HashMap<PathBuf, String>, cx: &mut Context<Self>) {
        if self.revision.is_none() && live != self.docs.live {
            self.docs.live = live;
            self.rebuild(cx);
        }
    }

    /// One document's text after an edit (None when clean or closed).
    pub fn set_document(&mut self, path: PathBuf, text: Option<String>, cx: &mut Context<Self>) {
        if self.revision.is_some() || self.docs.live.get(&path) == text.as_ref() {
            return;
        }
        match text {
            Some(text) => self.docs.live.insert(path.clone(), text),
            None => self.docs.live.remove(&path),
        };
        if let Some(ix) = self.sources.iter().position(|s| {
            s.entry.is_some() && s.path.as_ref() == Some(&path) && self.expanded.contains(&s.key)
        }) {
            self.rebuild_card(ix, cx);
            cx.notify();
        }
    }

    fn unsaved_text(&self, ix: usize) -> Option<&String> {
        let source = &self.sources[ix];
        source.entry.as_ref()?;
        self.docs.live.get(source.path.as_ref()?)
    }

    /// Whether card `ix`'s changes have a "»": a tracked file of the
    /// repository on both sides, outside a merge.
    fn revertable(&self, ix: usize) -> bool {
        let source = &self.sources[ix];
        source.entry.as_ref().is_some_and(|e| {
            matches!(
                e.status,
                Status::Added | Status::Modified | Status::Renamed | Status::Deleted
            )
        }) && source.path.is_some()
            && !self.merging()
            && self.loaded_file(&source.key).is_ok()
            && self.docs.shown.contains_key(&source.key)
    }

    /// The old side's "»": change `change` of card `ix` reverted in the
    /// file's document (one undo step, left unsaved), with no dialog
    /// (hunk-05); the workspace opens a document when none is.
    fn revert_change(&mut self, ix: usize, change: usize, generation: u64, cx: &mut Context<Self>) {
        if generation != self.load_generation || !self.revertable(ix) {
            return;
        }
        let source = &self.sources[ix];
        let (Some(path), Some((old, new)), Some(change)) = (
            source.path.clone(),
            self.docs.shown.get(&source.key),
            self.changes.get(&source.key).and_then(|c| c.get(change)),
        ) else {
            return;
        };
        let text = weep_git::revert_change(old, new, change);
        if text == *new || (new.contains("\r\n") && text == new.replace("\r\n", "\n")) {
            return;
        }
        let shown = new.clone();
        self.docs.current = None;
        cx.emit(DiffViewEvent::RevertChange { path, shown, text });
    }

    /// A docked diff can sit beside an unrelated active editor. Never
    /// forward Revert there when this view has no editable hunk selected.
    fn revert_current(&mut self, _: &GitRevert, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.focused(window, cx) {
            return;
        }
        if let Some((ix, change)) = self.docs.current {
            if self.cursor == Some(ix) && ix < self.sources.len() {
                self.revert_change(ix, change, self.load_generation, cx);
            }
        }
    }

    /// The two texts of a source and git's hunks: its own texts, or what
    /// was read from HEAD and disk. Unsaved edits replace the disk text.
    #[allow(clippy::type_complexity)]
    fn texts(
        &self,
        ix: usize,
    ) -> Option<(Option<String>, Option<String>, Option<Vec<weep_git::Hunk>>)> {
        let source = &self.sources[ix];
        if source.old.is_some() || source.new.is_some() {
            return Some((source.old.clone(), source.new.clone(), None));
        }
        let loaded = self.loaded_file(&source.key).ok()?;
        // An edited document: WEEP's own pairing, git's hunks being the disk's.
        if let Some(live) = self.unsaved_text(ix) {
            return Some((loaded.old.clone(), Some(live.clone()), None));
        }
        Some((loaded.old.clone(), loaded.new.clone(), loaded.hunks.clone()))
    }

    fn stage_toggle(&mut self, entry: StatusEntry, cx: &mut Context<Self>) {
        // A conflict is not staged, it is marked resolved (the tui skin's
        // button comes this way; Fleet's card has no checkbox for it).
        if entry.status == Status::Conflict {
            let card = self
                .sources
                .iter()
                .position(|s| s.path.as_deref() == Some(entry.path.as_path()));
            if let Some(card) = card {
                self.merge_act(card, MergeAct::MarkResolved, cx);
            }
            return;
        }
        cx.emit(DiffViewEvent::Stage(crate::git_tool::IndexEdit::toggle(
            vec![entry],
        )));
    }

    /// Old rows stay visible during refresh, but a change's checkbox can
    /// never stand in for the whole file's.
    fn hunk_state(&self, ix: usize, hunk: usize) -> Result<CheckState, &str> {
        let source = &self.sources[ix];
        let loaded = self.loaded_file(&source.key)?;
        let diff = loaded.index.as_ref().map_err(String::as_str)?;
        if self.unsaved_text(ix).is_some() {
            return Err("Save the file before staging this change");
        }
        match self
            .changes
            .get(&source.key)
            .and_then(|changes| changes.get(hunk))
            .and_then(|change| diff.staging(change))
        {
            Some(Staging::Staged) => Ok(CheckState::All),
            Some(Staging::Partly) => Ok(CheckState::Some),
            Some(Staging::Unstaged) => Ok(CheckState::Off),
            None => Err("No matching change in the index diff"),
        }
    }

    fn hunk_toggle(&mut self, ix: usize, hunk: usize, generation: u64, cx: &mut Context<Self>) {
        if generation != self.load_generation {
            return;
        }
        let source = &self.sources[ix];
        let Ok(loaded) = self.loaded_file(&source.key) else {
            return;
        };
        let (Some(entry), Ok(shown), Some(change)) = (
            source.entry.clone(),
            loaded.index.as_ref().cloned(),
            self.changes
                .get(&source.key)
                .and_then(|changes| changes.get(hunk))
                .cloned(),
        ) else {
            return;
        };
        if self.unsaved_text(ix).is_some() {
            cx.emit(DiffViewEvent::Failed {
                title: "Unsaved changes".into(),
                message: "Save the file before staging this change.".into(),
            });
            return;
        }
        cx.emit(DiffViewEvent::Stage(crate::git_tool::IndexEdit::Hunk {
            entry,
            change,
            shown,
            old: loaded.old.as_deref().map(Arc::from),
            new: loaded.new.as_deref().map(Arc::from),
        }));
    }

    fn stage_toggle_all(&mut self, cx: &mut Context<Self>) {
        let entries: Vec<_> = self
            .sources
            .iter()
            .filter_map(|s| s.entry.as_ref())
            .filter(|e| e.status != Status::Conflict)
            .cloned()
            .collect();
        if !entries.is_empty() {
            cx.emit(DiffViewEvent::Stage(crate::git_tool::IndexEdit::toggle(
                entries,
            )));
        }
    }
}

fn line_spans(line: &Line, spans: &[Span]) -> Vec<(std::ops::Range<usize>, &'static str)> {
    // Highlighter resolves nested captures to ordered, disjoint spans.
    // Seek by end so a comment starting on an earlier line is included.
    let first = spans.partition_point(|s| s.range.end <= line.start);
    spans[first..]
        .iter()
        .take_while(|s| s.range.start < line.end)
        .map(|s| {
            (
                s.range.start.max(line.start) - line.start..s.range.end.min(line.end) - line.start,
                s.attribute,
            )
        })
        .collect()
}

/// A line of a text with its byte range in it.
struct Line<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Line) -> bool {
        self.text == other.text
    }
}

fn lines(text: &str) -> Vec<Line<'_>> {
    let mut out = Vec::new();
    let mut start = 0;
    for raw in text.split_inclusive('\n') {
        let end = start + raw.len();
        let body = raw
            .strip_suffix("\r\n")
            .or_else(|| raw.strip_suffix('\n'))
            .unwrap_or(raw);
        out.push(Line {
            text: body,
            start,
            end: start + body.len(),
        });
        start = end;
    }
    out
}

fn has_final_line(text: &str) -> bool {
    text.ends_with('\n') || text.is_empty()
}

/// The empty last line an editor shows after a final newline; appended
/// after the diff so that both texts' phantoms pair as context (Fleet's
/// shot numbers the row after an added last line, no checkbox).
fn phantom(text: &str) -> Option<Line<'_>> {
    has_final_line(text).then_some(Line {
        text: "",
        start: text.len(),
        end: text.len(),
    })
}

fn phantoms<'a>(
    old: Option<&'a str>,
    new: Option<&'a str>,
) -> (Option<Line<'a>>, Option<Line<'a>>) {
    match (old, new) {
        (Some(old), Some(new)) => (phantom(old), phantom(new)),
        _ => (None, None),
    }
}

/// Pairs the diff's ops into side-by-side rows: a run of removes and adds
/// becomes max(removes, adds) rows; unchanged lines stay only within
/// `DIFF_CONTEXT_AFTER` rows after a change or `DIFF_CONTEXT_LINES` before
/// one, and the first and last rows always (Fleet's `hunks` card: lines
/// 11-14 after the added pair, 17-19 before the deleted line, the last
/// row 28 after the fold), the rest folding into one row.
fn build_rows(
    ops: &[LineOp],
    skin: Skin,
    mut make: impl FnMut(LineOp) -> (Option<Side>, Option<Side>),
) -> Vec<DiffRow> {
    let n = ops.len();
    let changed: Vec<bool> = ops
        .iter()
        .map(|op| !matches!(op, LineOp::Keep(..)))
        .collect();
    let first_change = changed.iter().position(|c| *c);
    let visible = |i: usize| -> bool {
        if i == 0
            || i + 1 == n
            || (first_change.is_none() && n <= DIFF_CONTEXT_AFTER + DIFF_CONTEXT_LINES)
        {
            return true;
        }
        let after = (i.saturating_sub(DIFF_CONTEXT_AFTER)..i).any(|j| changed[j]);
        let before = (i + 1..=(i + DIFF_CONTEXT_LINES).min(n - 1)).any(|j| changed[j]);
        after || before
    };
    let mut rows = Vec::new();
    let mut i = 0;
    let mut hunk = 0;
    while i < n {
        if changed[i] {
            let mut removes = Vec::new();
            let mut adds = Vec::new();
            while i < n && changed[i] {
                match ops[i] {
                    LineOp::Remove(_) => removes.push(make(ops[i]).0),
                    LineOp::Add(_) => adds.push(make(ops[i]).1),
                    LineOp::Keep(..) => {}
                }
                i += 1;
            }
            let count = removes.len().max(adds.len());
            let tone = match (removes.is_empty(), adds.is_empty()) {
                (true, _) => Tone::Added,
                (_, true) => Tone::Deleted,
                _ => Tone::Modified,
            };
            fn texts(sides: &[Option<Side>]) -> Vec<&str> {
                sides
                    .iter()
                    .map(|s| s.as_ref().map_or("", |s| s.text.as_ref()))
                    .collect()
            }
            let (mut old_words, mut new_words) =
                if skin == Skin::Fleet && tone == Tone::Modified && removes.len() != adds.len() {
                    align::rows(&mut removes, &mut adds)
                } else {
                    change_words(&texts(&removes), &texts(&adds))
                };
            let last = |sides: &[Option<Side>]| {
                sides
                    .iter()
                    .rposition(Option::is_some)
                    .map_or(count, |i| i + 1)
            };
            let last_old = last(&removes);
            let last_new = last(&adds);
            let mut removes = removes.into_iter();
            let mut adds = adds.into_iter();
            for r in 0..count {
                let take = |words: &mut Vec<Vec<_>>| {
                    words.get_mut(r).map(std::mem::take).unwrap_or_default()
                };
                rows.push(DiffRow::Pair {
                    old: removes.next().flatten(),
                    new: adds.next().flatten(),
                    changed: true,
                    hunk: (r == 0).then_some(hunk),
                    marker: None,
                    look: Some(RowLook {
                        change: hunk,
                        tone,
                        first: r == 0,
                        last_old: r + 1 == last_old,
                        last_new: r + 1 == last_new,
                        old_words: take(&mut old_words),
                        new_words: take(&mut new_words),
                    }),
                });
            }
            hunk += 1;
        } else if let LineOp::Keep(old, new) = ops[i] {
            if visible(i) {
                rows.push(DiffRow::context(make(ops[i])));
                if i == 0
                    && skin == Skin::Fleet
                    && first_change.is_some_and(|c| c > DIFF_CONTEXT_LINES)
                {
                    rows.push(DiffRow::Fold(fold::Fold {
                        old: old + 1,
                        new: new + 1,
                        len: 0,
                        open: false,
                    }));
                }
            } else if let Some(DiffRow::Fold(fold)) = rows.last_mut() {
                fold.len += 1;
            } else {
                rows.push(DiffRow::Fold(fold::Fold {
                    old,
                    new,
                    len: 1,
                    open: first_change.is_none(),
                }));
            }
            i += 1;
        }
    }
    rows
}

impl DiffView {
    /// Whether `stop` is the cursor card `ix`'s and holds the focus.
    pub(crate) fn rings(&self, ix: usize, stop: DiffStop) -> bool {
        self.cursor == Some(ix) && self.ring == Some(stop)
    }

    /// `element` as the stop `stop` when card `ix` is the cursor's, else
    /// as it is (only the cursor card's buttons take the focus).
    pub(crate) fn card_stop<E: InteractiveElement + ParentElement>(
        &self,
        ix: usize,
        stop: DiffStop,
        element: E,
        press: impl Fn(&mut DiffView, &mut Context<DiffView>) + 'static,
        cx: &Context<Self>,
    ) -> E {
        if self.cursor != Some(ix) {
            return element;
        }
        let entity = cx.entity();
        focus_cycle::stop(element, self.stops.handle(stop), move |_, cx| {
            entity.update(cx, |this, cx| press(this, cx))
        })
    }

    /// Tab's stops: the cards, the header's check box, then the cursor
    /// card's pencil and Revert (Mark Resolved), and on an open conflict
    /// its Accept buttons, "Merge Simple Changes" and the result.
    fn focus_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let st = &self.stops;
        let mut out = vec![self.focus_handle.clone()];
        let has_entries = self.sources.iter().any(|s| s.entry.is_some());
        if self.is_changed_files() && !self.merging() && has_entries {
            out.push(st.check_all.clone());
        }
        let Some(ix) = self.cursor.filter(|ix| *ix < self.sources.len()) else {
            return out;
        };
        let source = &self.sources[ix];
        if source.edit_path().is_some() {
            out.push(st.edit.clone());
        }
        if Self::is_conflict(source) || source.revert_entry().is_some() {
            out.push(st.revert.clone());
        }
        let open = self.expanded.contains(&source.key);
        if open && Skin::current(cx) != Skin::Tui {
            match self.rows.get(&source.key) {
                Some(CardRows::File(file)) => out.push(file.frame.clone()),
                Some(CardRows::Split(rows)) if !rows.panes.is_empty() => out.push(st.split.clone()),
                _ => {}
            }
        }
        if let Some(card) = self.merges.get(&source.key).filter(|_| open) {
            out.push(st.accept[0].clone());
            let merge = &card.conflict.merge;
            if !merge.whole && merge.simple_left(None) > 0 {
                out.push(st.simple.clone());
            }
            out.push(st.accept[1].clone());
            if let Some(me) = self.merge_editors.get(&source.key) {
                out.push(me.editor.read(cx).focus_handle(cx));
            }
        }
        out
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

    /// An Accept button pressed by a key: its menu under it.
    pub(crate) fn press_accept(&mut self, card: usize, k: usize, cx: &mut Context<Self>) {
        let position = self.stops.accept_at.get()[k.min(1)].bottom_left();
        let side = if k == 0 {
            weep_git::Side::Ours
        } else {
            weep_git::Side::Theirs
        };
        cx.emit(DiffViewEvent::MergeMenu {
            position,
            card,
            side,
        });
    }
}

/// The cards walk with the keys (the keyboard probe: F4 on a card opens the
/// file); the cards' own editors keep their keys.
impl crate::list::ListKeys for DiffView {
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.sources.len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.cursor
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.pending_expand = None;
        self.docs.current = None;
        self.cursor = Some(ix);
        if Skin::current(cx) == Skin::Tui {
            self.tui_reveal = self.sources.get(ix).map(|s| s.key.clone());
        } else {
            self.scroll.scroll_to_item(ix);
        }
        cx.notify();
    }
    fn list_focus(&self) -> Option<FocusHandle> {
        Some(self.focus_handle.clone())
    }
    /// Left closes the card, Right opens it.
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.cursor_key().filter(|k| self.expanded.contains(k)) {
            self.toggle_expanded(key, cx);
        }
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.cursor_key().filter(|k| !self.expanded.contains(k)) {
            self.toggle_expanded(key, cx);
        }
    }
    /// Enter opens or closes the card, as a click on its header.
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.cursor_key() {
            self.toggle_expanded(key, cx);
        }
    }
    /// Space stages the card's file or unstages it, as its check box.
    fn list_toggle(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.revision.is_some() || self.merging() {
            return;
        }
        let entry = self
            .cursor
            .and_then(|ix| self.sources.get(ix))
            .filter(|s| !Self::is_conflict(s))
            .and_then(|s| s.entry.clone());
        if let Some(entry) = entry {
            self.stage_toggle(entry, cx);
        }
    }
    /// F4 opens the file itself (the keyboard probe), as the pencil.
    fn list_navigate_edit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let path = self
            .cursor
            .and_then(|ix| self.sources.get(ix))
            .and_then(DiffSource::edit_path)
            .cloned();
        if let Some(path) = path {
            cx.emit(DiffViewEvent::Open(path));
        }
    }
}

impl DiffView {
    fn keep_card_at_top(&self, next: Option<usize>) {
        let Some((ix, next)) = self.cursor.zip(next) else {
            return;
        };
        let Some(card) = self.scroll.bounds_for_item(ix) else {
            return;
        };
        let top = card.top() + self.scroll.offset().y - self.scroll.bounds().top();
        if top.abs() < px(1.) {
            self.scroll.scroll_to_top_of_item(next);
        }
    }

    fn cursor_key(&self) -> Option<String> {
        self.cursor
            .and_then(|ix| self.sources.get(ix))
            .map(|s| s.key.clone())
    }
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.options = ViewOptions::current(cx);
        self.check_reader(window, cx);
        self.scroll_selection(window);
        if self.cursor.is_some_and(|ix| ix >= self.sources.len()) {
            self.cursor = self.sources.len().checked_sub(1);
        }
        let find = self.check_find(window, cx);
        self.ring = self.stops.focused(window);
        self.list_focused = self.focus_handle.is_focused(window);
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(cx);
        }
        let theme = cx.global::<Theme>().clone();
        let mut m = Metrics::for_window(window, cx);
        if self.zoom != m.zoom {
            self.zoom = m.zoom;
            self.keep_card_at_top(self.cursor);
        }
        let text = TextMetrics::current(cx);
        let font_size = text.font_size;
        m.diff_row = text.line_height;
        self.advance = {
            let text = cx.text_system();
            let id = text.resolve_font(&gpui::font(theme.mono_font.clone()));
            text.advance(id, px(font_size), 'W')
                .map(|s| f32::from(s.width))
                .unwrap_or(font_size * 0.6)
        };
        for rows in self.rows.values() {
            if let CardRows::File(file) = rows {
                file.prepare(&m, self.advance, &self.scroll, cx);
            }
        }
        let entity = cx.entity();
        let entries: Vec<&StatusEntry> = self
            .sources
            .iter()
            .filter_map(|s| s.entry.as_ref())
            .collect();
        let staged = entries.iter().filter(|e| e.staged).count();
        let all = CheckState::of(entries.iter().copied());
        let count: SharedString = if self.is_changed_files() {
            format!("{staged}/{} files", entries.len()).into()
        } else {
            format!(
                "{} file{}",
                self.sources.len(),
                if self.sources.len() == 1 { "" } else { "s" }
            )
            .into()
        };
        let all_entity = entity.clone();
        let merging = self.is_changed_files() && self.merging();
        let count_visible = self.revision.is_none() || self.sources.is_empty();
        let show_header = count_visible || find.is_some();
        let header = div()
            .flex_shrink_0()
            .min_h(px(m.diff_card_header + 2. * m.diff_card_inset))
            .font_weight(crate::theme::UI_LABEL_WEIGHT)
            .when(count_visible, |d| {
                d.pl(px(m.diff_card_inset + m.diff_card_check_x))
            })
            .flex()
            .items_center()
            .justify_end()
            .when(self.is_changed_files() && !merging, |d| {
                d.gap(px(m.diff_count_gap)).child(focus_cycle::check_ring(
                    focus_cycle::stop(
                        checkbox("diff-check-all", all, &theme, &m).on_click(move |_, _, cx| {
                            all_entity.update(cx, |this, cx| this.stage_toggle_all(cx))
                        }),
                        &self.stops.check_all,
                        {
                            let entity = entity.clone();
                            move |_, cx| entity.update(cx, |this, cx| this.stage_toggle_all(cx))
                        },
                    ),
                    self.ring == Some(DiffStop::CheckAll),
                    all != CheckState::Off,
                    &theme,
                    &m,
                ))
            })
            .when(count_visible, |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme.text_primary)
                        .child(crate::label::fitted(count).hide_if_cut()),
                )
            })
            .children(find);

        let cards: Vec<gpui::AnyElement> = self
            .sources
            .iter()
            .enumerate()
            .map(|(ix, source)| {
                self.render_card(ix, source, merging, font_size, &theme, &m, window, cx)
            })
            .collect();

        let refresh_error = self
            .revision
            .as_ref()
            .and_then(|r| r.refresh_error.clone())
            .or_else(|| self.reads.error.clone());
        crate::list::keys(self.find_actions(cx), cx)
            .key_context(crate::list::context("DiffView"))
            .on_action(cx.listener(Self::revert_current))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .when_some(refresh_error, |d, error| {
                d.child(
                    div()
                        .px(px(m.diff_card_inset))
                        .text_color(theme.text_dangerous)
                        .child(error),
                )
            })
            .when(show_header, |d| d.child(header))
            .child(focus_cycle::scrolls(&self.scroll))
            .child(
                crate::scrollbar::scrolling_list(
                    div()
                        .id("diff-cards")
                        .restrict_scroll_to_axis()
                        .flex_1()
                        .px(px(m.diff_card_inset))
                        .flex()
                        .flex_col()
                        .children(cards)
                        .when(
                            self.custom_title.is_none() && !self.expanded.is_empty(),
                            |d| d.child(div().flex_shrink_0().h_full().mt(-px(m.diff_card_header))),
                        ),
                    &self.scroll,
                )
                .flex_1()
                .when(!merging, |d| {
                    crate::git_tool::with_git_wheel(d, &self.scroll)
                })
                .child(crate::scrollbar::scrollbar(
                    "diff-scroll",
                    &self.scroll,
                    m.scrollbar_thumb,
                    &theme,
                    &m,
                )),
            )
            .child(focus_cycle::scrolls_end())
            .into_any_element()
    }
}

impl DiffView {
    /// One file's card: its header row, and the diff when open.
    #[allow(clippy::too_many_arguments)]
    fn render_card(
        &self,
        ix: usize,
        source: &DiffSource,
        merging: bool,
        font_size: f32,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let entity = cx.entity();
        let open = self.expanded.contains(&source.key);
        let rows = self.rows.get(&source.key);
        let inside = match rows {
            Some(CardRows::File(file)) => file.focused(window, cx),
            Some(CardRows::Split(rows)) => self
                .reading
                .as_ref()
                .is_some_and(|r| r.focused(rows, window)),
            None => false,
        };
        let ring = match rows {
            Some(CardRows::File(file)) => file.frame.is_focused(window),
            Some(CardRows::Split(_)) => {
                self.cursor == Some(ix) && self.stops.split.is_focused(window)
            }
            None => false,
        };
        let name: SharedString = source.title.clone().into();
        let revision = self.revision_entry(ix);
        let display = revision.or(source.entry.as_ref());
        let name_color = display
            .map(|e| status_text_color(e.status, theme, Skin::Fleet))
            .unwrap_or(theme.text_primary);
        let old_name: Option<SharedString> = display.and_then(|e| e.old_path.as_ref()).map(|p| {
            format!(
                "({})",
                p.file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default()
            )
            .into()
        });
        let folder: Option<SharedString> = source.folder.clone().map(Into::into);
        // A conflict in three panes: what is left of it after the name.
        let merge_card = self.merges.get(&source.key).filter(|_| open);
        let key = source.key.clone();
        let toggle = entity.clone();
        let selected = self.cursor == Some(ix);
        let search = if selected { self.search_hint(cx) } else { None };
        let mut header = div()
            .id(ElementId::NamedInteger(
                "diff-card-header".into(),
                ix as u64,
            ))
            .h(px(m.diff_card_header))
            .flex_shrink_0()
            .pl(px(m.diff_card_check_x))
            .font_weight(crate::theme::UI_LABEL_WEIGHT)
            .flex()
            .items_center()
            .cursor_pointer()
            .rounded(px(m.diff_card_radius))
            .when(selected, |d| {
                d.bg(if self.list_focused || inside {
                    theme.list_bg_focused
                } else {
                    theme.list_bg_selected
                })
            })
            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
            .on_click(move |_, window, cx| {
                let key = key.clone();
                toggle.update(cx, |this, cx| {
                    this.focus_handle.focus(window, cx);
                    this.cursor = Some(ix);
                    this.toggle_expanded(key, cx)
                });
            });
        // A conflicted file has no checkbox and its icon stands where the
        // box would; while a conflict is left no file has one (merge-03).
        let conflict = Self::is_conflict(source);
        let has_status_column = !conflict && (revision.is_none() || self.amend.is_none());
        if has_status_column {
            if let Some(entry) = revision {
                header = header.child(status_mark(entry.status, theme, m).w(px(m.checkbox)));
            } else if let Some(entry) = source.entry.as_ref().filter(|_| !merging).cloned() {
                let stage = entity.clone();
                let state = CheckState::of([&entry]);
                header = header.child(
                    checkbox(
                        ElementId::NamedInteger("diff-card-check".into(), ix as u64),
                        state,
                        theme,
                        m,
                    )
                    .on_click(move |_, _, cx| {
                        // Staging, not the header's open/close.
                        cx.stop_propagation();
                        let entry = entry.clone();
                        stage.update(cx, |this, cx| this.stage_toggle(entry, cx));
                    }),
                );
            } else {
                header = header.child(div().size(px(m.checkbox)));
            }
        }
        header = header
            .child(
                div()
                    .ml(px(if has_status_column {
                        m.diff_card_icon_x - m.diff_card_check_x - m.checkbox
                    } else {
                        0.
                    }))
                    .size(px(m.icon_size))
                    .flex_shrink_0()
                    .child(icon(file_icon(&name), m.icon_size, theme.icon_primary)),
            )
            .child(
                div()
                    .ml(px(m.diff_card_name_x - m.diff_card_icon_x - m.icon_size))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(m.git_old_name_gap))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(div().flex_shrink_0().text_color(name_color).child(name))
                    .when(
                        display.is_some_and(|e| e.status == Status::Recreated),
                        |d| {
                            d.child(
                                div()
                                    .text_color(theme.git_deleted_text)
                                    .child("Deletion staged"),
                            )
                        },
                    )
                    .children(old_name.map(|o| {
                        div()
                            .text_color(theme.text_secondary)
                            .line_through()
                            .child(o)
                    }))
                    .children(folder.map(|f| div().text_color(theme.text_secondary).child(f)))
                    .when(ring || inside || search.is_some(), |d| {
                        let hint = if let Some(side) = search {
                            Some(side.to_owned())
                        } else if ring {
                            hint_for(cx, "confirm").map(|key| format!("{key} to read"))
                        } else {
                            let next = rows.and_then(|rows| self.pane_hint(rows, cx));
                            let exit = hint_for(cx, "cancel").map(|key| format!("{key} to exit"));
                            match (next, exit) {
                                (Some(a), Some(b)) => Some(format!("{a} · {b}")),
                                (a, b) => a.or(b),
                            }
                        };
                        d.when_some(hint, |d, text| {
                            d.child(
                                div()
                                    .ml_auto()
                                    .mr(px(m.popup_row_pad_x))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(if ring || !inside {
                                        theme.text_secondary
                                    } else {
                                        theme.list_text_focused
                                    })
                                    .child(crate::label::fitted(text).hide_if_cut()),
                            )
                        })
                    }),
            );
        let revert_entry = source.revert_entry();
        if let Some(path) = source.edit_path().cloned() {
            let open_entity = entity.clone();
            let press_path = path.clone();
            let pencil = self.card_stop(
                ix,
                DiffStop::Edit,
                div()
                    .id(ElementId::NamedInteger("diff-edit".into(), ix as u64))
                    .size(px(m.button_height))
                    .mr(px(if conflict || revert_entry.is_some() {
                        m.diff_pencil_gap
                    } else {
                        m.diff_card_inset
                    }))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let path = path.clone();
                        open_entity.update(cx, |_, cx| cx.emit(DiffViewEvent::Open(path)));
                    })
                    .child(icon("expui/general/edit", m.icon_size, theme.icon_primary)),
                move |_, cx| cx.emit(DiffViewEvent::Open(press_path.clone())),
                cx,
            );
            header = header.child(focus_cycle::ring(
                pencil,
                self.rings(ix, DiffStop::Edit),
                m.button_radius,
                theme,
                m,
            ));
        }
        if conflict {
            // "Mark Resolved" in Revert's place (merge-03).
            let resolve = entity.clone();
            header = header.child(
                self.card_stop(
                    ix,
                    DiffStop::Revert,
                    crate::dialog::button(
                        ElementId::NamedInteger("diff-mark-resolved".into(), ix as u64),
                        "Mark Resolved".into(),
                        crate::dialog::ButtonKind::Secondary,
                        self.rings(ix, DiffStop::Revert),
                        theme,
                        m,
                    )
                    .w(px(m.merge_mark_width))
                    .mr(px((m.diff_card_header - m.button_height) / 2.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        resolve.update(cx, |this, cx| {
                            this.merge_act(ix, MergeAct::MarkResolved, cx)
                        });
                    }),
                    move |this, cx| this.merge_act(ix, MergeAct::MarkResolved, cx),
                    cx,
                ),
            );
        } else if let Some(entry) = revert_entry.cloned() {
            let revert = entity.clone();
            let press_entry = entry.clone();
            header = header.child(
                self.card_stop(
                    ix,
                    DiffStop::Revert,
                    crate::dialog::button(
                        ElementId::NamedInteger("diff-revert".into(), ix as u64),
                        "Revert".into(),
                        crate::dialog::ButtonKind::Secondary,
                        self.rings(ix, DiffStop::Revert),
                        theme,
                        m,
                    )
                    .w(px(m.diff_revert_width))
                    .mr(px((m.diff_card_header - m.button_height) / 2.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let entry = entry.clone();
                        revert.update(cx, |_, cx| cx.emit(DiffViewEvent::Revert(entry)));
                    }),
                    move |_, cx| cx.emit(DiffViewEvent::Revert(press_entry.clone())),
                    cx,
                ),
            );
        }

        let card = div().flex_shrink_0().flex().flex_col().mb(px(if open {
            m.diff_card_gap
        } else {
            m.diff_collapsed_row - m.diff_card_header
        }));
        if !open {
            return card.child(header).into_any_element();
        }
        if let Some(merge) = merge_card {
            return card
                .child(header)
                .child(
                    div()
                        .h(px(m.diff_strip))
                        .flex_shrink_0()
                        .bg(theme.background_secondary),
                )
                .child(self.merge_body(ix, merge, theme, m, cx))
                .into_any_element();
        }
        let body = match rows {
            Some(CardRows::File(file)) => self.single_file(ix, file, theme, m, cx),
            Some(CardRows::Split(rows)) => {
                let mut m = *m;
                m.diff_row = window.pixel_snap(px(m.diff_row)).into();
                self.render_lines(ix, rows, source.entry.is_some() && !merging, theme, &m, cx)
                    .font(gpui::font(theme.mono_font.clone()))
                    .text_size(px(font_size))
                    .line_height(px(m.diff_row))
                    .into_any_element()
            }
            None if display.is_some() => self
                .read_message(ix, theme)
                .px(px(m.diff_card_inset))
                .into_any_element(),
            None => div().into_any_element(),
        };
        // The stroke rounds up, the space it occupies rounds to nearest.
        let mut frame = div()
            .relative()
            .rounded(px(m.diff_card_radius))
            .p(px(m.diff_card_padding))
            .overflow_hidden()
            .child(body)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(m.diff_card_radius))
                    .border(px(m.control_border))
                    .border_color(if ring {
                        theme.ghost_focus_border
                    } else {
                        theme
                            .border
                            .opacity(crate::theme::metrics::DIFF_FRAME_OPACITY)
                    }),
            );
        if inside {
            if let Some(path) = source.edit_path().cloned() {
                frame =
                    frame.on_action(cx.listener(move |_, _: &crate::list::NavigateEdit, _, cx| {
                        cx.emit(DiffViewEvent::Open(path.clone()));
                    }));
            }
        }
        if selected && matches!(rows, Some(CardRows::Split(rows)) if !rows.panes.is_empty()) {
            frame = focus_cycle::stop(frame, &self.stops.split, move |window, cx| {
                entity.update(cx, |this, cx| this.read_split(window, cx));
            });
        }
        header::pinned(card.child(frame), header, theme, m).into_any_element()
    }

    fn render_lines(
        &self,
        card: usize,
        rows: &SplitRows,
        staging: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let mut body = div()
            .flex()
            .flex_col()
            .child(self.start_screen(&rows.viewport, m, cx));
        rows.viewport.set_font(self.advance);
        let columns = CardColumns {
            viewport: rows.viewport.clone(),
            gutter: gutter::Columns::new(m, rows.digits(), self.advance, staging),
            old: Default::default(),
            new: Default::default(),
        };
        let mut previews = rows.previews.iter().peekable();
        for r in 0..=rows.paired.len() {
            while let Some(p) = previews.next_if(|p| p.before == r) {
                body = body.child(self.preview_lines(card, p, &columns, *m, cx));
            }
            if let Some(row) = rows.paired.get(r) {
                body = body.child(self.render_row((card, r), row, &columns, theme, m, cx));
            }
        }
        let margin = px(self.advance * crate::theme::metrics::EDITOR_SCROLL_MARGIN_COLUMNS);
        let body = columns.frame(body, card, margin, m, &self.scroll);
        self.text_keys(body, rows, cx)
    }

    fn text_row(
        &self,
        card: usize,
        row: usize,
        change: Option<usize>,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let generation = self.load_generation;
        let down = || {
            cx.listener(move |this, event, window, cx| {
                if this.load_generation == generation {
                    this.enter_card(card, change);
                    this.read_row(card, event, window, cx);
                    cx.notify();
                }
            })
        };
        div()
            .id(ElementId::NamedInteger(
                format!("diff-row-{card}").into(),
                row as u64,
            ))
            .h(px(m.diff_row))
            .flex_shrink_0()
            .flex()
            .items_stretch()
            .on_mouse_down(MouseButton::Left, down())
            .on_mouse_down(MouseButton::Right, down())
    }

    /// One row of the side-by-side diff, or the wavy fold between runs.
    fn render_row(
        &self,
        (card, r): (usize, usize),
        row: &DiffRow,
        layout: &CardColumns,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let columns = &layout.gutter;
        match row {
            DiffRow::Fold(fold) => {
                let color = theme.separator.opacity(0.65);
                let id = ElementId::NamedInteger(format!("diff-row-{card}").into(), r as u64);
                if fold.open {
                    let m = *m;
                    let columns = CardColumns {
                        viewport: layout.viewport.clone(),
                        gutter: *columns,
                        old: Default::default(),
                        new: Default::default(),
                    };
                    return self.fold_lines(
                        id,
                        card,
                        *fold,
                        m.diff_row,
                        cx,
                        move |this, i, line, cx| {
                            this.render_row((card, i), line, &columns, cx.global::<Theme>(), &m, cx)
                        },
                    );
                }
                let zoom = m.zoom;
                self.fold_row(id, card, r, *fold, cx)
                    .h(px(m.diff_row))
                    .flex_shrink_0()
                    .flex()
                    .relative()
                    .child(div().flex_1())
                    .child(
                        div()
                            .w(px(m.diff_separator))
                            .flex_shrink_0()
                            .bg(theme.background_primary),
                    )
                    .child(div().flex_1())
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| paint_wave(bounds, color, zoom, window),
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .into_any_element()
            }
            DiffRow::Pair {
                old,
                new,
                hunk,
                marker,
                look,
                changed,
            } => {
                let entry = self.sources[card].entry.as_ref();
                let stage = cx.entity();
                let number = |side: &Side| {
                    div()
                        .w(px(columns.old_width))
                        .flex_shrink_0()
                        .text_color(theme.line_number)
                        .font(gpui::font(theme.mono_font.clone()))
                        .flex()
                        .when(!cfg!(target_os = "windows"), |d| d.justify_end())
                        .child(SharedString::from(side.number.to_string()))
                };
                // The change's wash, a rect inset from the card's edge and
                // the separator and rounded at the change's ends, and its
                // changed words over it (M10 diff forms, hunk-01).
                let wash = |outer_left: bool| {
                    look.as_ref()
                        .filter(|look| {
                            if !*changed {
                                return if outer_left {
                                    look.last_old
                                } else {
                                    look.last_new
                                };
                            }
                            look.tone != Tone::Modified
                                || if outer_left {
                                    old.is_some()
                                } else {
                                    new.is_some()
                                }
                        })
                        .map(|look| {
                            let (left, right, last) = if outer_left {
                                (m.diff_wash_edge, m.diff_wash_inset, look.last_old)
                            } else {
                                (m.diff_wash_inset, m.diff_wash_edge, look.last_new)
                            };
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(px(left))
                                .right(px(right))
                                .bg(look.tone.wash(theme))
                                .when(look.first, |d| d.rounded_t(px(m.diff_wash_radius)))
                                .when(last, |d| d.rounded_b(px(m.diff_wash_radius)))
                        })
                };
                let text = |side: &Side, pane: reading::Pane| {
                    let marks = look.as_ref().map(|l| {
                        let words = if pane.right() {
                            &l.new_words
                        } else {
                            &l.old_words
                        };
                        (l.change, words.as_slice())
                    });
                    layout.cell(
                        side,
                        reading::Row {
                            pane,
                            line: side.number - 1,
                        },
                        marks,
                        &self.options,
                        theme,
                        m,
                    )
                };
                // The change's "»" on its first row, in the old numbers'
                // place, centred on their right edge (hunk-01, -02): it
                // reverts the change in the document.
                let generation = self.load_generation;
                let arrow = match (*hunk, self.revertable(card)) {
                    (Some(h), true) => {
                        let revert = cx.entity();
                        let chord = hint_for(cx, "git/revert").unwrap_or_default();
                        let tooltip = Tooltip::with_shortcut("Revert", chord);
                        Some(
                            div()
                                .id(ElementId::NamedInteger(
                                    format!("diff-revert-change-{card}").into(),
                                    r as u64,
                                ))
                                .w(px(m.diff_revert_arrow_width))
                                .ml(px(columns.old_width + columns.old_gap
                                    - columns.arrow_centre
                                    - m.diff_revert_arrow_width / 2.))
                                .h(px(m.diff_revert_arrow_height))
                                .mt(px((m.diff_row - m.diff_revert_arrow_height) / 2.))
                                .mr(px(columns.arrow_centre - m.diff_revert_arrow_width / 2.))
                                .flex_shrink_0()
                                .rounded(px(3. * m.zoom))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.ghost_hovered))
                                // Fleet's "»" is two thin chevrons, 9 x 10
                                // (hunk-02): WEEP's drawing of them.
                                .child(icon("weep/revert-change", m.icon_size, theme.text_primary))
                                .tooltip(tooltip)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    revert.update(cx, |this, cx| {
                                        this.revert_change(card, h, generation, cx)
                                    });
                                }),
                        )
                    }
                    _ => None,
                };
                let old_cell = div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .children(wash(true))
                    // The text's inset as a spacer, not padding: padding
                    // would add to the cell's flex basis and set the
                    // separator 3.67 right of the card's middle (seen
                    // against Fleet's `hunks` card).
                    .child(div().w(px(m.diff_old_text_x)).flex_shrink_0())
                    .map(|d| match (old, arrow) {
                        (Some(side), Some(arrow)) => {
                            d.child(text(side, reading::Pane::Old)).child(arrow)
                        }
                        (None, Some(arrow)) => d.child(div().flex_1()).child(arrow),
                        (Some(side), None) => d
                            .child(text(side, reading::Pane::Old))
                            .child(number(side).mr(px(columns.old_gap))),
                        (None, None) => d,
                    });
                // The change's checkbox on its first row, in the new side's
                // number column (a deletion's empty new side too): it stages
                // or unstages that change alone; its tooltip "Add" (hunk-03).
                let hunk_box = match (*hunk, entry.is_some() && !self.merging()) {
                    (Some(h), true) => {
                        let state = self.hunk_state(card, h);
                        Some(
                            crate::checkbox::square(
                                state.unwrap_or(CheckState::Off),
                                state.is_ok(),
                                theme,
                                m,
                            )
                            .id(ElementId::NamedInteger(
                                format!("diff-hunk-{card}").into(),
                                r as u64,
                            ))
                            .tooltip(Tooltip::text(
                                match state {
                                    Ok(CheckState::All) => "Unstage",
                                    Ok(CheckState::Some) => {
                                        "Replace staged changes with the working copy"
                                    }
                                    Ok(CheckState::Off) => "Add",
                                    Err(reason) => reason,
                                }
                                .to_owned(),
                            ))
                            .when(state.is_ok(), |d| {
                                d.cursor_pointer().on_click(move |_, _, cx| {
                                    stage.update(cx, |this, cx| {
                                        this.hunk_toggle(card, h, generation, cx)
                                    });
                                })
                            }),
                        )
                    }
                    _ => None,
                };
                let column = || {
                    div()
                        .ml(px(columns.new_end - columns.new_width))
                        .w(px(columns.new_width))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .items_center()
                        .h(px(m.diff_row))
                };
                let new_text = |side: &Side| {
                    text(side, reading::Pane::New).ml(px(columns.text_start - columns.new_end))
                };
                let bar = marker.map(|mark| self.index_bar(card, r, mark, theme, m, cx));
                let new_cell = div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .children(wash(false))
                    .children(bar)
                    .map(|d| match (new, hunk_box) {
                        (Some(side), Some(b)) => d.child(column().child(b)).child(new_text(side)),
                        (Some(side), None) => d
                            .child(
                                column()
                                    .text_color(theme.line_number)
                                    .child(SharedString::from(side.number.to_string())),
                            )
                            .child(new_text(side)),
                        (None, Some(b)) => d.child(column().child(b)),
                        (None, None) => d,
                    });
                // A click on a change makes it the one `git/revert` reverts.
                let change = look
                    .as_ref()
                    .filter(|_| *changed && entry.is_some())
                    .map(|l| l.change);
                self.text_row(card, r, change, m, cx)
                    .child(old_cell)
                    .child(
                        div()
                            .w(px(m.diff_separator))
                            .flex_shrink_0()
                            .bg(theme.background_primary),
                    )
                    .child(new_cell)
                    .into_any_element()
            }
        }
    }
}

/// The fold between unchanged runs: Fleet's wavy separator (M10 git pass, Linux
/// at scale 2): a sine across the row's middle with a 20 px period and a
/// 2.5 px amplitude, one device pixel thick, in `separator.default`.
fn paint_wave(bounds: gpui::Bounds<Pixels>, color: Hsla, zoom: f32, window: &mut Window) {
    const PERIOD: f32 = 20.;
    const AMPLITUDE: f32 = 2.5;
    let mid = bounds.origin.y + bounds.size.height / 2.;
    let width = f32::from(bounds.size.width);
    let at = |dx: f32| {
        let phase = dx / (zoom * PERIOD) * std::f32::consts::TAU;
        point(
            bounds.origin.x + px(dx),
            mid - px(AMPLITUDE * zoom * phase.sin()),
        )
    };
    let mut path = gpui::PathBuilder::stroke(px(1. / window.scale_factor()));
    path.move_to(at(0.));
    let mut dx = 1.;
    while dx <= width {
        path.line_to(at(dx));
        dx += 1.;
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

// ---- the tui skin ------------------------------------------------------------

impl DiffView {
    /// The tab in the tui skin: a header row (`[x] 2/4 files`), then one
    /// box per file with its name and stats set into the top edge and the
    /// buttons at its right end; an open box holds the two sides split by a
    /// vertical rule that joins the frame, each with its numbers in cells.
    /// The scroll bars this view's lists set on its island's frame.
    pub fn tui_bars(&self) -> crate::skin::FrameBars {
        self.tui_bars.clone()
    }

    fn render_tui(&mut self, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = self.tui_grid.get().0;
        let entity = cx.entity();
        let entries: Vec<&StatusEntry> = self
            .sources
            .iter()
            .filter_map(|s| s.entry.as_ref())
            .collect();
        let staged = entries.iter().filter(|e| e.staged).count();
        let mark = CheckState::of(entries.iter().copied()).mark();
        let count: SharedString = if self.is_changed_files() {
            format!("{staged}/{} files staged", entries.len()).into()
        } else {
            format!(
                "{} file{}",
                self.sources.len(),
                if self.sources.len() == 1 { "" } else { "s" }
            )
            .into()
        };
        let all = entity.clone();
        let header = div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .when(self.is_changed_files() && !self.merging(), |d| {
                d.child(
                    div()
                        .id("tui-diff-check-all")
                        .ml(px(cell.w))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(theme.text_secondary)
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(move |_, _, cx| {
                            all.update(cx, |this, cx| this.stage_toggle_all(cx))
                        })
                        .child(mark),
                )
            })
            .child(
                div()
                    .ml(px(cell.w))
                    .text_color(theme.text_secondary)
                    .child(count),
            );
        // Each box under a blank row, in whole rows: where each starts.
        let visible = self.tui_grid.get().1.saturating_sub(1);
        let mut starts: Vec<usize> = Vec::new();
        let mut total = 0;
        if cols >= 12 {
            for source in &self.sources {
                starts.push(total + 1);
                total += 1 + self.tui_len(source);
            }
        }
        if let Some(ix) = self
            .tui_reveal
            .as_ref()
            .and_then(|key| self.sources.iter().position(|s| &s.key == key))
        {
            if let Some(start) = starts.get(ix) {
                self.tui_reveal = None;
                self.tui_scroll.top = *start;
            }
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let box_cols = cols;
        // Only the boxes in view, the first one shifted up by its rows above.
        let mut boxes: Vec<gpui::AnyElement> = Vec::new();
        let mut first: Option<usize> = None;
        for (ix, source) in self.sources.iter().enumerate() {
            let Some(&start) = starts.get(ix) else {
                break;
            };
            let open = self.expanded.contains(&source.key);
            let rows = self.rows.get(&source.key);
            let end = start + self.tui_len(source);
            if end <= top || start > top + visible {
                continue;
            }
            first.get_or_insert(start - 1);
            boxes.push(div().h(px(cell.h)).flex_shrink_0().into_any_element());
            boxes.push(self.tui_box(ix, source, open, rows, box_cols, cell, &theme, &m, cx));
        }
        let shift = top - first.unwrap_or(top).min(top);
        crate::list::keys(self.find_actions(cx), cx)
            .key_context(crate::list::context("DiffView"))
            .on_action(cx.listener(Self::revert_current))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .child(skin::measure(cell, &self.tui_grid))
            .child(header)
            .child(tui_list(
                "diff-cards",
                &entity,
                |this: &mut DiffView| &mut this.tui_scroll,
                top,
                total,
                cols,
                visible,
                div()
                    .relative()
                    .size_full()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(-cell.rows(shift))
                            .flex()
                            .flex_col()
                            .children(boxes),
                    )
                    .into_any_element(),
                cell,
                &self.tui_bars,
            ))
            .into_any_element()
    }

    /// A file's box in rows with its frame: a conflict in three panes has
    /// its own rows under a row of the panes' names.
    fn tui_len(&self, source: &DiffSource) -> usize {
        let open = self.expanded.contains(&source.key);
        match self.merges.get(&source.key) {
            Some(card) if open => 2 + card.rows_len() + 1,
            _ => tui_box_rows(open, self.rows.get(&source.key)),
        }
    }

    /// One file's box, `cols` cells wide: two rows when closed.
    #[allow(clippy::too_many_arguments)]
    fn tui_box(
        &self,
        ix: usize,
        source: &DiffSource,
        open: bool,
        rows: Option<&CardRows>,
        cols: usize,
        cell: Cell,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let entity = cx.entity();
        let bg = theme.island_background;
        let revision = self.revision_entry(ix);
        let display = revision.or(source.entry.as_ref());
        let name_color = display
            .map(|e| status_text_color(e.status, theme, Skin::Tui))
            .unwrap_or(theme.text_primary);
        let (glyph, glyph_color) = skin::file_glyph(&source.title, theme);
        let merge_card = self.merges.get(&source.key).filter(|_| open);
        let (adds, dels) = match rows {
            None => (0, 0),
            Some(CardRows::File(file)) if file.tone == Tone::Added => (file.len, 0),
            Some(CardRows::File(file)) => (0, file.len),
            Some(CardRows::Split(rows)) => {
                rows.paired.iter().fold((0, 0), |(a, d), row| match row {
                    DiffRow::Pair {
                        old,
                        new,
                        changed: true,
                        ..
                    } => (
                        a + usize::from(new.is_some()),
                        d + usize::from(old.is_some()),
                    ),
                    _ => (a, d),
                })
            }
        };
        let old_name: Option<String> = display
            .and_then(|e| e.old_path.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| format!("({})", n.to_string_lossy()));
        let span = |text: String, color| {
            div()
                .flex_shrink_0()
                .text_color(color)
                .child(SharedString::from(text))
        };
        let key = source.key.clone();
        let toggle = entity.clone();
        // The keys' card (`list.rs`): its frame in the focus colour and
        // its title filled as a focused row, the tui skin's ring.
        let at_cursor = self.cursor == Some(ix) && (revision.is_some() || self.list_focused);
        let title = div()
            .id(ElementId::NamedInteger("tui-diff-title".into(), ix as u64))
            .flex()
            .flex_shrink_0()
            .cursor_pointer()
            .when(!at_cursor, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
            .on_click(move |_, window, cx| {
                let key = key.clone();
                toggle.update(cx, |this, cx| {
                    this.focus_handle.focus(window, cx);
                    this.cursor = Some(ix);
                    this.toggle_expanded(key, cx)
                });
            })
            .child(span(
                format!(" {} ", if open { "▾" } else { "▸" }),
                theme.icon_secondary,
            ))
            .children(revision.map(|entry| {
                let (mark, color) = status_glyph(entry.status, theme);
                span(format!("{mark} "), color)
            }))
            .child(span(format!("{glyph} "), glyph_color))
            .child(span(source.title.clone(), name_color))
            .when(
                display.is_some_and(|e| e.status == Status::Recreated),
                |d| d.child(span(" Deletion staged".into(), theme.git_deleted_text)),
            )
            .children(old_name.map(|o| span(format!(" {o}"), theme.text_secondary).line_through()))
            .children(
                source
                    .folder
                    .clone()
                    .map(|f| span(format!("  {f}"), theme.text_tertiary)),
            )
            .when(rows.is_some() && merge_card.is_none(), |d| {
                d.child(span(format!("  +{adds}"), theme.git_added_text))
                    .child(span(format!(" -{dels}"), theme.git_deleted_text))
            })
            .child(span(" ".into(), theme.text_primary));
        let title = crate::focus_cycle::tui_fill(title, at_cursor, theme);

        // The buttons at the top edge's right end.
        let gap = || div().w(px(cell.w)).flex_shrink_0();
        let mut buttons = div()
            .absolute()
            .top_0()
            .right(cell.cols(2))
            .h(px(cell.h))
            .flex()
            .bg(bg);
        if let Some(path) = source.edit_path().cloned() {
            let open_entity = entity.clone();
            let press_path = path.clone();
            let button = skin::button(
                ElementId::NamedInteger("tui-diff-open".into(), ix as u64),
                "Open",
                self.rings(ix, DiffStop::Edit),
                theme,
                cell,
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let path = path.clone();
                open_entity.update(cx, |_, cx| cx.emit(DiffViewEvent::Open(path)));
            });
            buttons = buttons.child(gap()).child(self.card_stop(
                ix,
                DiffStop::Edit,
                button,
                move |_, cx| cx.emit(DiffViewEvent::Open(press_path.clone())),
                cx,
            ));
        }
        if Self::is_conflict(source) {
            let resolve = entity.clone();
            buttons = buttons.child(gap()).child(
                self.card_stop(
                    ix,
                    DiffStop::Revert,
                    skin::button(
                        ElementId::NamedInteger("tui-diff-mark-resolved".into(), ix as u64),
                        "Mark Resolved",
                        self.rings(ix, DiffStop::Revert),
                        theme,
                        cell,
                    )
                    .on_click(move |_, _, cx| {
                        resolve.update(cx, |this, cx| {
                            this.merge_act(ix, MergeAct::MarkResolved, cx)
                        })
                    }),
                    move |this, cx| this.merge_act(ix, MergeAct::MarkResolved, cx),
                    cx,
                ),
            );
        } else if let Some(entry) = source.entry.clone() {
            let stage = entity.clone();
            buttons = buttons.child(gap()).child(
                skin::button(
                    ElementId::NamedInteger("tui-diff-stage".into(), ix as u64),
                    if entry.fully_staged() {
                        "Unstage"
                    } else {
                        "Stage"
                    },
                    false,
                    theme,
                    cell,
                )
                .on_click(move |_, _, cx| {
                    let entry = entry.clone();
                    stage.update(cx, |this, cx| this.stage_toggle(entry, cx));
                }),
            );
        }
        if let Some(revert_entry) = source.revert_entry().cloned() {
            let revert = entity.clone();
            let press_entry = revert_entry.clone();
            buttons = buttons.child(gap()).child(
                self.card_stop(
                    ix,
                    DiffStop::Revert,
                    skin::button(
                        ElementId::NamedInteger("tui-diff-revert".into(), ix as u64),
                        "Revert",
                        self.rings(ix, DiffStop::Revert),
                        theme,
                        cell,
                    )
                    .on_click(move |_, _, cx| {
                        let entry = revert_entry.clone();
                        revert.update(cx, |_, cx| cx.emit(DiffViewEvent::Revert(entry)));
                    }),
                    move |_, cx| cx.emit(DiffViewEvent::Revert(press_entry.clone())),
                    cx,
                ),
            );
        }
        buttons = buttons.child(gap());

        let inner = cols.saturating_sub(2);
        // The two sides and the rule between them, in body columns.
        let left = inner.saturating_sub(1) / 2;
        let right = inner.saturating_sub(left + 1);
        // The body, its rows, and the body columns of the rules between panes.
        let (body, body_rows, rules): (gpui::AnyElement, usize, Vec<usize>) = match (open, rows) {
            (true, _) if merge_card.is_some() => match merge_card {
                Some(card) => self.tui_merge(ix, card, inner, cell, theme, cx),
                None => (div().into_any_element(), 0, Vec::new()),
            },
            (false, _) => (div().into_any_element(), 0, Vec::new()),
            (true, None) => (
                self.read_message(ix, theme).into_any_element(),
                1,
                Vec::new(),
            ),
            (true, Some(CardRows::Split(rows))) => {
                let digits = gutter::digits(&rows.paired).max(3);
                (
                    div()
                        .flex()
                        .flex_col()
                        .children(rows.paired.iter().enumerate().map(|(r, row)| {
                            self.tui_row(ix, r, row, left, right, digits, cell, theme, cx)
                        }))
                        .into_any_element(),
                    fold::height(&rows.paired),
                    vec![left],
                )
            }
            (true, Some(CardRows::File(file))) => (
                self.tui_file(ix, file, left, right, cell, cx),
                file.len.max(1),
                vec![left],
            ),
        };
        let box_rows = self.tui_len(source);
        debug_assert_eq!(box_rows, body_rows + 2);
        let color = if at_cursor {
            theme.border_focused
        } else {
            theme.border
        };
        let m = *m;
        skin::boxed(
            cell,
            cols,
            box_rows,
            vec![title.into_any_element()],
            Vec::new(),
            body,
            bg,
            color,
            theme,
            m,
        )
        .when(!rules.is_empty(), |d| {
            d.child(
                canvas(
                    |_, _, _| (),
                    move |bounds: gpui::Bounds<Pixels>, _, window, _| {
                        let top = f32::from(bounds.origin.y);
                        for rule in &rules {
                            let x = f32::from(bounds.origin.x) + (1 + rule) as f32 * cell.w;
                            skin::paint_vline(
                                window,
                                x,
                                top + cell.h / 2.,
                                top + (box_rows - 1) as f32 * cell.h + cell.h / 2.,
                                cell,
                                color,
                                &m,
                            );
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
        })
        .child(buttons)
        .into_any_element()
    }

    /// One row of an open box: the old side in `left` cells, a cell for
    /// the rule, the new side in `right` cells; or the fold between hunks.
    #[allow(clippy::too_many_arguments)]
    fn tui_row(
        &self,
        card: usize,
        r: usize,
        row: &DiffRow,
        left: usize,
        right: usize,
        digits: usize,
        cell: Cell,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let id = ElementId::NamedInteger(format!("tui-diff-row-{card}").into(), r as u64);
        let half = |w: usize, content: Option<gpui::AnyElement>, wash: Option<Hsla>| {
            div()
                .w(cell.cols(w))
                .h(px(cell.h))
                .flex_shrink_0()
                .flex()
                .overflow_hidden()
                .whitespace_nowrap()
                .when_some(wash, |d, w| d.bg(w))
                .children(content)
        };
        let rule_gap = || div().w(px(cell.w)).flex_shrink_0();
        match row {
            DiffRow::Fold(folded) => {
                if folded.open {
                    return self.fold_lines(
                        id,
                        card,
                        *folded,
                        cell.h,
                        cx,
                        move |this, i, line, cx| {
                            this.tui_row(
                                card,
                                i,
                                line,
                                left,
                                right,
                                digits,
                                cell,
                                cx.global::<Theme>(),
                                cx,
                            )
                        },
                    );
                }
                let n = folded.len;
                let label = format!("⋯ {n} line{} ⋯", if n == 1 { "" } else { "s" });
                let fold = |w: usize| {
                    half(
                        w,
                        Some(
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .text_color(theme.text_tertiary)
                                .child(SharedString::from(label.clone()))
                                .into_any_element(),
                        ),
                        None,
                    )
                };
                self.fold_row(id, card, r, *folded, cx)
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .flex()
                    .child(fold(left))
                    .child(rule_gap())
                    .child(fold(right))
                    .into_any_element()
            }
            DiffRow::Pair {
                old,
                new,
                hunk,
                look,
                ..
            } => {
                // The change's wash on whole cells, its changed words as
                // the cells' background over it.
                let wash: Option<Hsla> = look.as_ref().map(|l| l.tone.wash(theme));
                let number = |side: &Side| {
                    div()
                        .w(cell.cols(digits))
                        .flex_shrink_0()
                        .text_color(theme.line_number)
                        .child(SharedString::from(format!("{:>digits$}", side.number)))
                        .into_any_element()
                };
                // The number column, then the text after a blank cell.
                let side = |column: gpui::AnyElement, side: Option<&Side>, words: &[WordSpan]| {
                    div()
                        .flex()
                        .child(column)
                        .when_some(side, |d, side| {
                            let (text, runs) =
                                self.options.styled_line(&side.text, &side.spans, theme);
                            let runs = word_runs(runs, words, theme);
                            let line = side.text.clone();
                            d.flex_1()
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |_, event: &gpui::MouseDownEvent, _, cx| {
                                        cx.emit(DiffViewEvent::ContextMenu {
                                            position: event.position,
                                            text: line.to_string(),
                                        });
                                    }),
                                )
                                .child(div().w(px(cell.w)).flex_shrink_0())
                                .child(
                                    div()
                                        .text_color(theme.editor_text)
                                        .child(StyledText::new(text).with_runs(runs)),
                                )
                        })
                        .into_any_element()
                };
                let no_words = Vec::new();
                let (old_words, new_words) = look
                    .as_ref()
                    .map_or((&no_words, &no_words), |l| (&l.old_words, &l.new_words));
                // The change's "»" in place of the old side's number on its
                // first row: it reverts the change in the document.
                let generation = self.load_generation;
                let arrow = match (*hunk, self.revertable(card)) {
                    (Some(h), true) => {
                        let revert = cx.entity();
                        Some(
                            div()
                                .w(cell.cols(digits))
                                .flex_shrink_0()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(ElementId::NamedInteger(
                                            format!("tui-diff-revert-{card}").into(),
                                            r as u64,
                                        ))
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .text_color(theme.text_primary)
                                        .hover(|s| s.bg(theme.list_bg_hovered))
                                        .on_click(move |_, _, cx| {
                                            revert.update(cx, |this, cx| {
                                                this.revert_change(card, h, generation, cx)
                                            })
                                        })
                                        .child("»"),
                                )
                                .into_any_element(),
                        )
                    }
                    _ => None,
                };
                // The change's mark (`[x]`, `[-]`, `[ ]`) in place of the new
                // side's number on its first row: it stages the change alone.
                let boxes = self.sources[card].entry.is_some() && !self.merging();
                let mark = match (*hunk, boxes) {
                    (Some(h), true) => {
                        let state = self.hunk_state(card, h);
                        let label = match state.unwrap_or(CheckState::Off) {
                            CheckState::All => "[x]",
                            CheckState::Some => "[-]",
                            CheckState::Off => "[ ]",
                        };
                        let stage = cx.entity();
                        Some(
                            div()
                                .w(cell.cols(digits))
                                .flex_shrink_0()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id(ElementId::NamedInteger(
                                            format!("tui-diff-hunk-{card}").into(),
                                            r as u64,
                                        ))
                                        .flex_shrink_0()
                                        .map(|d| match state {
                                            Ok(_) => d
                                                .cursor_pointer()
                                                .text_color(theme.text_secondary)
                                                .hover(|s| s.bg(theme.list_bg_hovered))
                                                .on_click(move |_, _, cx| {
                                                    stage.update(cx, |this, cx| {
                                                        this.hunk_toggle(card, h, generation, cx)
                                                    })
                                                }),
                                            Err(reason) => d
                                                .text_color(theme.text_disabled)
                                                .tooltip(Tooltip::text(reason.to_owned())),
                                        })
                                        .child(label),
                                )
                                .into_any_element(),
                        )
                    }
                    _ => None,
                };
                let old_side = match (old.as_ref(), arrow) {
                    (s, Some(arrow)) => Some(side(arrow, s, old_words)),
                    (Some(s), None) => Some(side(number(s), Some(s), old_words)),
                    (None, None) => None,
                };
                let new_side = match (new.as_ref(), mark) {
                    (s, Some(mark)) => Some(side(mark, s, new_words)),
                    (Some(s), None) => Some(side(number(s), Some(s), new_words)),
                    (None, None) => None,
                };
                div()
                    .id(id)
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .flex()
                    .child(half(left, old_side, wash))
                    .child(rule_gap())
                    .child(half(right, new_side, wash))
                    .into_any_element()
            }
        }
    }
}

/// A side's text runs with the changed words' background (the tui skin,
/// where a word is a run of whole cells): each run split at the words' ends.
fn word_runs(runs: Vec<TextRun>, words: &[WordSpan], theme: &Theme) -> Vec<TextRun> {
    if words.is_empty() {
        return runs;
    }
    let mut out = Vec::new();
    let mut at = 0;
    for run in runs {
        let end = at + run.len;
        let mut cuts: Vec<usize> = words
            .iter()
            .flat_map(|(r, _)| [r.start, r.end])
            .filter(|&b| b > at && b < end)
            .collect();
        cuts.push(end);
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = at;
        for cut in cuts {
            let tone = words
                .iter()
                .find(|(r, _)| r.start <= from && from < r.end)
                .map(|(_, tone)| *tone);
            out.push(TextRun {
                len: cut - from,
                background_color: tone.map(|t| t.word(theme)).or(run.background_color),
                ..run.clone()
            });
            from = cut;
        }
        at = end;
    }
    out
}

/// A file's box in the tui skin, in rows with its frame: two when closed,
/// one row inside while its diff loads, else one per diff row.
fn tui_box_rows(open: bool, rows: Option<&CardRows>) -> usize {
    2 + match (open, rows) {
        (false, _) => 0,
        (true, None) => 1,
        (true, Some(CardRows::Split(rows))) => fold::height(&rows.paired),
        (true, Some(CardRows::File(file))) => file.len.max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_preview_finds_a_changed_child_not_a_similar_prefix() {
        let path = Path::new("root");
        let files = ["src2/wrong", "src/first", "src/nested/last"].map(|file| {
            let path_of_file = path.join(file);
            let mut s = DiffSource::file(path, &path_of_file);
            s.path = Some(path_of_file.clone());
            s.entry = Some(StatusEntry {
                path: path_of_file,
                status: Status::Modified,
                old_path: None,
                staged: false,
                unstaged: true,
            });
            s
        });
        assert_eq!(working_card(&files, &path.join("src")), Some(1));
        assert_eq!(working_card(&files, &path.join("src/nested")), Some(2));
        assert_eq!(working_card(&files, &path.join("src/nested/last")), Some(2));
        assert_eq!(working_card(&files, &path.join("sr")), None);
    }

    #[test]
    fn revert_selection_belongs_to_the_displayed_text_and_ranges() {
        let mut docs = DocTexts::default();
        let texts = || ("a".into(), "b".into());
        docs.remember(0, "f", texts(), false);
        docs.current = Some((0, 0));
        docs.remember(1, "g", texts(), false);
        docs.remember(0, "f", texts(), true);
        assert_eq!(docs.current, Some((0, 0)));
        docs.remember(0, "f", ("a".into(), "c".into()), true);
        assert_eq!(docs.current, None);
        docs.current = Some((0, 0));
        docs.remember(0, "f", ("a".into(), "c".into()), false);
        assert_eq!(docs.current, None);
    }

    #[test]
    fn preview_switches_keep_manual_cards_and_survive_a_refresh() {
        let mut cards = OpenCards::default();
        cards.toggle("manual");
        assert_eq!(cards.reveal("a"), None);
        assert_eq!(cards.reveal("a"), None);
        assert!(cards.contains("a"));
        assert_eq!(cards.reveal("b").as_deref(), Some("a"));
        assert!(!cards.contains("a"));
        assert!(cards.contains("manual"));
        cards.toggle("b");
        assert!(!cards.contains("b"));
        cards.reveal("b");
        assert!(cards.contains("b"));
        assert_eq!(cards.reveal("manual").as_deref(), Some("b"));
        assert_eq!(cards.reveal("new"), None);
        cards.retain(&HashSet::from(["manual"]));
        assert!(!cards.contains("new"));
        assert!(cards.contains("manual"));
        cards.retain(&HashSet::new());
        assert!(cards.is_empty());
    }

    #[test]
    fn reading_a_preview_keeps_it_open_while_browsing_other_files() {
        let mut cards = OpenCards::default();
        cards.reveal("price");
        cards.keep("price");
        assert_eq!(cards.reveal("fee"), None);
        cards.keep("price");
        assert_eq!(cards.reveal("total").as_deref(), Some("fee"));
        assert!(cards.contains("price"));
        cards.toggle("price");
        assert!(!cards.contains("price"));
        assert!(cards.contains("total"));
    }

    #[test]
    fn live_actions_leave_deleted_and_untracked_files_selectable() {
        let mut source = DiffSource::file(Path::new("root"), Path::new("root/test"));
        for (status, edit, revert) in [
            (Status::Untracked, true, false),
            (Status::Recreated, true, false),
            (Status::Added, true, true),
            (Status::Deleted, false, true),
            (Status::Renamed, true, true),
            (Status::Conflict, true, false),
        ] {
            let path = PathBuf::from("root/test");
            source.path = Some(path.clone());
            source.entry = Some(StatusEntry {
                path: path.clone(),
                status,
                staged: status == Status::Added,
                unstaged: status != Status::Added,
                old_path: None,
            });
            assert_eq!(source.edit_path().is_some(), edit, "{status:?}");
            assert_eq!(source.revert_entry().is_some(), revert, "{status:?}");
            assert_eq!(source.path.as_ref(), Some(&path));
            assert!(source.entry.is_some());
            if revert {
                let entry = source.entry.as_mut().unwrap();
                entry.staged = true;
                entry.unstaged = true;
                assert!(source.revert_entry().is_none(), "{status:?}");
            }
        }
    }

    #[test]
    fn line_spans_clip_multiline_highlights_in_utf8_bytes() {
        let rows = lines("a\r\nяb\r\ncd!\n");
        let span = |range, attribute| Span { range, attribute };
        let spans = [
            span(0..3, "before"),
            span(3..5, "letter"),
            span(5..10, "comment"),
            span(10..11, "after"),
        ];
        assert_eq!(
            line_spans(&rows[2], &spans),
            [(0..2, "comment"), (2..3, "after")]
        );
        assert_eq!(
            line_spans(&rows[1], &spans),
            [(0..2, "letter"), (2..3, "comment")]
        );
        assert_eq!(line_spans(&rows[0], &spans), [(0..1, "before")]);
    }

    #[test]
    fn nested_and_embedded_highlights_match_a_full_scan() {
        let mut highlighter = Highlighter::new();
        for (language, text) in [
            (
                Language::Rust,
                "/* outer\n\n/* inner */ end */\nfn main() {}\n",
            ),
            (Language::Markdown, "# **A**\n\n~~~rust\nlet a = 1;\n~~~\n"),
            (Language::Html, "<script>\nconst a = 'я';\n</script>"),
        ] {
            let spans = highlighter.highlight(language, text.as_bytes());
            assert!(!spans.is_empty());
            assert!(spans.windows(2).all(|p| p[0].range.end <= p[1].range.start));
            for line in lines(text) {
                let expected = spans
                    .iter()
                    .filter(|s| s.range.start < line.end && s.range.end > line.start)
                    .map(|s| s.attribute);
                assert!(line_spans(&line, &spans)
                    .iter()
                    .map(|(_, key)| *key)
                    .eq(expected));
            }
        }
    }

    #[test]
    fn history_edit_targets_survive_revealing_another_file_in_the_same_commit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let diff = Arc::new(RevisionDiff {
            source_id: None,
            target_id: Some("commit".into()),
            entries: ["a/old", "b/old", "c/old"]
                .map(|file| StatusEntry {
                    path: root.join(file),
                    old_path: None,
                    status: Status::Added,
                    staged: false,
                    unstaged: false,
                })
                .to_vec(),
        });
        let mut cards = RevisionCards::new(
            Repo { root: root.into() },
            diff.clone(),
            RevisionTitle::Commit("commit".into()),
        );
        let then = root.join("a/old");
        let now = root.join("a/new");
        assert_eq!(cards.bind_history_file(&then, &now), Some(0));
        assert_eq!(
            cards.bind_history_file(&root.join("b/old"), &root.join("b/new")),
            Some(1)
        );
        assert_eq!(
            cards.history_edit(&then),
            Some(GitEdit::History {
                id: "commit".into(),
                path: then.clone(),
                current: now.clone(),
            })
        );
        assert_eq!(cards.history_edit(&root.join("c/old")), None);
        assert_eq!(cards.index_of(&now), None);
        assert_eq!(cards.sources()[0].key, then.to_string_lossy());
        assert_eq!(diff.entries[0].path, then);
        let mut comparison = RevisionCards::new(
            Repo { root: root.into() },
            diff,
            RevisionTitle::Comparison("compare".into()),
        );
        assert_eq!(comparison.bind_history_file(&then, &now), None);
        assert_eq!(comparison.history_edit(&then), None);
    }

    #[test]
    fn a_revision_keeps_duplicate_names_distinct_without_live_git_actions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let change = |name: &str, status| StatusEntry {
            path: root.join(name),
            status,
            staged: true,
            unstaged: true,
            old_path: None,
        };
        let revision = RevisionCards::new(
            Repo { root: root.into() },
            Arc::new(RevisionDiff {
                source_id: Some("abc".into()),
                target_id: None,
                entries: vec![
                    change("src/sub/label.js", Status::Deleted),
                    StatusEntry {
                        old_path: Some(root.join("labels.js")),
                        ..change("label.js", Status::Renamed)
                    },
                ],
            }),
            RevisionTitle::Comparison("HEAD ↔ Working Tree".into()),
        );
        let cards = revision.sources();
        assert_eq!(cards[0].title, "label.js");
        assert_eq!(cards[0].folder.as_deref(), Some("src/sub"));
        assert_eq!(cards[1].folder, None);
        assert_ne!(cards[0].key, cards[1].key);
        assert_eq!(revision.index_of(Path::new("src/sub/label.js")), Some(0));
        assert_eq!(revision.index_of(&root.join("label.js")), Some(1));
        assert_eq!(revision.index_of(Path::new("labels.js")), None);
        let name = root.join("label.js");
        let mut diff = (*revision.diff).clone();
        diff.target_id = Some("target".into());
        let commit = RevisionCards::new(
            revision.repo.clone(),
            Arc::new(diff.clone()),
            RevisionTitle::Commit("target".into()),
        );
        assert_eq!(
            commit.history_edit(&name),
            Some(GitEdit::History {
                id: "target".into(),
                path: name.clone(),
                current: name.clone(),
            })
        );
        let compare = RevisionCards::new(
            revision.repo.clone(),
            Arc::new(diff),
            RevisionTitle::Comparison("target".into()),
        );
        assert_eq!(compare.history_edit(&name), None);
        assert!(cards
            .iter()
            .all(|s| s.old.is_none() && s.new.is_none() && s.entry.is_none()));
        assert!(revision.reads.is_empty());
        assert!(revision.errors.is_empty());
    }

    #[test]
    fn a_failed_untracked_read_is_not_an_empty_or_stageable_diff() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo {
            root: dir.path().into(),
        };
        let entry = StatusEntry {
            path: dir.path().join("draft"),
            status: Status::Untracked,
            staged: false,
            unstaged: true,
            old_path: None,
        };
        std::fs::write(&entry.path, "left\0right").unwrap();
        let error = Loaded::read(&repo, &entry).err().unwrap();
        assert!(error.to_string().contains("binary"));
        std::fs::write(&entry.path, "text").unwrap();
        let loaded = Loaded::read(&repo, &entry).unwrap();
        assert!(loaded.old.is_none());
        assert_eq!(loaded.new.as_deref(), Some("text"));
        assert!(loaded.index.unwrap().untracked);
    }

    #[test]
    fn the_pencil_follows_the_checkout_not_the_historical_status() {
        let dir = tempfile::tempdir().unwrap();
        let entry = StatusEntry {
            path: dir.path().join("restored.txt"),
            status: Status::Deleted,
            staged: false,
            unstaged: false,
            old_path: None,
        };
        let repo = Repo {
            root: dir.path().into(),
        };
        assert!(repo.revision_edit_path(&entry.path).is_err());
        std::fs::write(&entry.path, "back again").unwrap();
        assert_eq!(repo.revision_edit_path(&entry.path).unwrap(), entry.path);
        assert!(repo.revision_edit_path(dir.path()).is_err());
    }

    #[test]
    fn phantom_rows_are_paired_only_for_a_two_sided_diff() {
        let both = |old, new| {
            let (o, n) = phantoms(old, new);
            (o.is_some(), n.is_some())
        };
        // A tracked file: the empty row after each final newline pairs.
        assert_eq!(both(Some("a\n"), Some("a\nb\n")), (true, true));
        assert_eq!(both(Some("a"), Some("a\n")), (false, true));
        // New (untracked, added) or deleted: none at all.
        assert_eq!(both(None, Some("brand new\n")), (false, false));
        assert_eq!(both(Some("old\n"), None), (false, false));
    }

    #[test]
    fn tabbed_words_use_display_offsets_but_copy_the_original_text() {
        let old = lines("\tлес 1");
        let new = lines("    лес 2");
        let rows = build_rows(
            &[LineOp::Remove(0), LineOp::Add(0)],
            Skin::Fleet,
            |op| match op {
                LineOp::Remove(i) => (Some(Side::new(&old[i], &[], i)), None),
                LineOp::Add(i) => (None, Some(Side::new(&new[i], &[], i))),
                _ => unreachable!(),
            },
        );
        let DiffRow::Pair {
            old: Some(side),
            look: Some(look),
            ..
        } = &rows[0]
        else {
            panic!("expected a changed pair")
        };
        assert_eq!(&*side.text, "\tлес 1");
        let offset = "    лес ".len();
        assert_eq!(
            look.old_words,
            [(0..4, Tone::Modified), (offset..offset + 1, Tone::Modified)]
        );
        assert_eq!(look.new_words, look.old_words);
    }

    #[test]
    fn inline_edits_keep_their_spaces_and_opposite_edge() {
        use Tone::{Added, Deleted};
        for (old, new, at, part) in [
            ("This apple", "This blue apple", 4, " blue"),
            ("map", "new map", 0, "new "),
            ("one two", "one  two", 3, " "),
            ("café", "café soupe", 5, " soupe"),
            ("  rice", "   new rice", 1, "  new"),
            ("Sort red, green.", "Sort red, gold, green.", 9, " gold,"),
            ("bar()", "bar(apple)", 4, "apple"),
            ("# June", "## June", 1, "#"),
        ] {
            let (left, right) = change_words(&[old], &[new]);
            assert_eq!(left[0], [(at..at, Deleted)], "{old} -> {new}");
            assert_eq!(right[0], [(at..at + part.len(), Added)], "{old} -> {new}");
            let (left, right) = change_words(&[new], &[old]);
            assert_eq!(left[0], [(at..at + part.len(), Deleted)]);
            assert_eq!(right[0], [(at..at, Added)]);
        }
    }

    #[test]
    fn spacing_around_one_operator_is_one_highlight_on_each_side() {
        use Tone::{Added, Deleted};
        for op in ["=", "==", "=>", "<=", "!==", "+", "&&", "::"] {
            let from = format!("let x {op} bar();");
            let to = format!("let x{op}bar();");
            for (a, b) in [(&from, &to), (&to, &from)] {
                let (old, new) = change_words(&[a], &[b]);
                assert_eq!(old[0], [(5..a.find("bar").unwrap(), Deleted)], "{a}");
                assert_eq!(new[0], [(5..b.find("bar").unwrap(), Added)], "{b}");
            }
        }
        let (old, new) = change_words(&["x = y + z"], &["x=y+z"]);
        assert_eq!(old[0], [(1..4, Deleted), (5..8, Deleted)]);
        assert_eq!(new[0], [(1..2, Added), (3..4, Added)]);
        let (old, new) = change_words(&["xx a b"], &["xx  a  b"]);
        assert_eq!(old[0], [(2..2, Deleted), (4..4, Deleted)]);
        assert_eq!(new[0], [(2..3, Added), (5..6, Added)]);
    }

    #[test]
    fn inline_edits_keep_their_source_tabs_until_display() {
        let (left, right) = change_words(&["\tкиви", "a\tb"], &["\tновый киви", "a    b"]);
        assert_eq!(left[0], [(4..4, Tone::Deleted)]);
        assert_eq!(right[0], [(4..15, Tone::Added)]);
        assert_eq!(left[1], [(1..4, Tone::Modified)]);
        assert_eq!(right[1], [(1..5, Tone::Modified)]);
    }

    #[test]
    fn a_changes_words_by_row() {
        let (old, new) = change_words(&["    let v3 = 3;"], &["    let v3 = 333; // changed"]);
        assert_eq!(old, vec![vec![(13..15, Tone::Modified)]]);
        assert_eq!(new, vec![vec![(13..28, Tone::Modified)]]);
        let (old, new) = change_words(&[], &["a", "b"]);
        assert!(old.is_empty());
        assert_eq!(new, vec![Vec::new(), Vec::new()]);
    }

    /// Fleet's `hunks` card: four rows after a change, three before one,
    /// the first and last rows always.
    #[test]
    fn keeps_fleets_context() {
        // 30 rows, row 9 changed.
        let mut ops: Vec<LineOp> = (0..30).map(|i| LineOp::Keep(i, i)).collect();
        ops[9] = LineOp::Remove(9);
        let rows = build_rows(&ops, Skin::Fleet, |_| (None, None));
        let kinds: Vec<&str> = rows
            .iter()
            .map(|r| match r {
                DiffRow::Fold(_) => "~",
                DiffRow::Pair { changed: true, .. } => "x",
                DiffRow::Pair { .. } => ".",
            })
            .collect();
        // 0, fold (1-5), 6 7 8, x, 10 11 12 13, fold (14-28), 29.
        assert_eq!(kinds.concat(), ".~...x....~.");
    }

    /// The rows number each run of changes on its first row, in the order
    /// `changes_from_ops` lists the changes, so a row's checkbox finds its change.
    #[test]
    fn rows_number_their_changes() {
        // old: a b c d e; new: a x c y z e, then an added last row.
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
        let side = |n: usize| {
            Some(Side {
                number: n + 1,
                text: SharedString::default(),
                spans: Vec::new(),
            })
        };
        let rows = build_rows(&ops, Skin::Fleet, |op| match op {
            LineOp::Keep(o, n) => (side(o), side(n)),
            LineOp::Remove(o) => (side(o), None),
            LineOp::Add(n) => (None, side(n)),
        });
        let marks: Vec<Option<usize>> = rows
            .iter()
            .map(|row| match row {
                DiffRow::Pair { hunk, .. } => *hunk,
                DiffRow::Fold(_) => None,
            })
            .collect();
        assert_eq!(
            marks,
            vec![None, Some(0), None, Some(1), None, None, Some(2)],
            "one mark per change, on its first row"
        );
        assert_eq!(changes_from_ops(&ops).len(), 3);
    }
}
