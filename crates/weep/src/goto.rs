//! The Goto panel: Fleet's one popup for `goto/everything`, `goto/file`,
//! `goto/symbol`, `show-file-symbols`, `goto/action`, `goto/tool`,
//! `find-in-path` and `replace-in-path` (its Text Search tab), the recent
//! files, and `show-recent-workspaces`.
//!
//! Measured in batch 6 and 7 (`docs/fleet-probe.md`, sixth pass): a 680 px
//! popup under the toolbar with a row of tab chips (Goto, Actions, Tools,
//! Text Search) and two icon buttons at the top, the field under them, then
//! per tab: Goto has three filter buttons (Files, Symbols, Symbols in File),
//! a section header ("Recent" for an empty query, "Found" otherwise) and
//! the rows; Actions lists the actions with their shortcuts at the right;
//! Tools shows the "Active" tools, a separator, then every tool under "New";
//! Text Search adds the folder and file-mask fields, a results count and one
//! row per match with `file:line` at the right. A preview of the selected
//! file sits at the bottom of the popup (`toggle-goto-preview`, shown by
//! default as Fleet stores it). Fleet's local storage gives the view state
//! (`GotoPanelViewState`) and the recent rows (`RecentNavigationEntity`).

use crate::actions::{
    PopupBackTab, PopupCancel, PopupDown, PopupPageDown, PopupPageUp, PopupTab, PopupUp,
};
use crate::assets::{file_icon, icon};
use crate::dialog::{button, ButtonKind};
use crate::document::Document;
use crate::editor::EditorView;
use crate::input::{InputEvent, TextInput};
use crate::keymap::{action_title, hint_for, is_plain_key, ACTION_IDS};
use crate::list_popup::{icon_glyph, tui_row, tui_scrollbar, TuiRow};
use crate::scrollbar::{popup_scrollbar, search_fades};
use crate::search_tool::{
    folder_button, frame, mask_field, match_paths, search_toggle, Location, Overrides, SearchRun,
    SearchSeed,
};
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{metrics::GOTO_PREVIEW_SHARE, Metrics, Theme};
use crate::tooltip::Tooltip;
use crate::workspace::Tool;
use gpui::{
    deferred, div, point, prelude::*, px, App, BoxShadow, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, HighlightStyle, ScrollHandle, SharedString, StyledText,
    Window,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use weep_search::position::line_suffix;
use weep_search::{
    fuzzy_match, FileIndex, FileMatches, FuzzyMatch, GrepOptions, GrepQuery, Replacement,
};
use weep_syntax::{Symbol, SymbolKind};

// M12 (lane 8): run configurations, Git's branches and commits, snapshots
// and snippets in Goto.
mod kinds;
pub use kinds::{bind_keys, RunRow};

// M12: the Recent Locations list (the locations lane).
mod locations;
pub use locations::LocationRow;

/// Fleet's result limit (its Search tool stores 100).
const MAX_ROWS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GotoMode {
    Everything,
    Files,
    Symbols,
    /// `show-file-symbols`: the active file's outline with signatures.
    SymbolsInFile,
    Actions,
    Tools,
    /// `find-in-path` and `replace-in-path`.
    TextSearch,
    /// `show-recent-workspaces`: a popup of its own shape, titled.
    Workspaces,
    /// M10, WEEP's own `weep/insert-live-template`: the file's snippets, titled.
    Snippets,
    /// M12, WEEP's own `weep/goto/git`: the branches and commits, titled.
    Git,
    /// M12, WEEP's own `weep/recent-locations`: the places the caret has
    /// been, titled, with their code (`goto/locations.rs`).
    RecentLocations,
}

/// What a `goto/*` chord does to the open panel. Batch 13: Go to Action's
/// chord on the Actions tab closes it, as the chord of the list shown does.
/// Another list's chord shows that list with an empty field (estimate: not
/// probed in Fleet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen {
    Close,
    Switch,
}

/// The tab chips across the top, in Fleet's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Goto,
    Actions,
    Tools,
    TextSearch,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Goto, Tab::Actions, Tab::Tools, Tab::TextSearch];

    fn label(self) -> &'static str {
        match self {
            Tab::Goto => "Goto",
            Tab::Actions => "Actions",
            Tab::Tools => "Tools",
            Tab::TextSearch => "Text Search",
        }
    }

    fn mode(self) -> GotoMode {
        match self {
            Tab::Goto => GotoMode::Everything,
            Tab::Actions => GotoMode::Actions,
            Tab::Tools => GotoMode::Tools,
            Tab::TextSearch => GotoMode::TextSearch,
        }
    }
}

/// The filter buttons under the field on the Goto tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Files,
    Symbols,
    SymbolsInFile,
}

impl Filter {
    const ALL: [Filter; 3] = [Filter::Files, Filter::Symbols, Filter::SymbolsInFile];

    fn label(self) -> &'static str {
        match self {
            Filter::Files => "Files",
            Filter::Symbols => "Symbols",
            Filter::SymbolsInFile => "Symbols in File",
        }
    }

    fn mode(self) -> GotoMode {
        match self {
            Filter::Files => GotoMode::Files,
            Filter::Symbols => GotoMode::Symbols,
            Filter::SymbolsInFile => GotoMode::SymbolsInFile,
        }
    }
}

impl GotoMode {
    fn query_parts(self, query: &str) -> (&str, Option<(usize, usize)>) {
        let query = query.trim();
        match self {
            Self::Everything | Self::Files => line_suffix(query),
            _ => (query, None),
        }
    }

    fn tab(self) -> Tab {
        match self {
            GotoMode::Everything
            | GotoMode::Files
            | GotoMode::Symbols
            | GotoMode::SymbolsInFile
            | GotoMode::Workspaces
            | GotoMode::Snippets
            | GotoMode::Git
            | GotoMode::RecentLocations => Tab::Goto,
            GotoMode::Actions => Tab::Actions,
            GotoMode::Tools => Tab::Tools,
            GotoMode::TextSearch => Tab::TextSearch,
        }
    }

    fn filter(self) -> Option<Filter> {
        match self {
            GotoMode::Files => Some(Filter::Files),
            GotoMode::Symbols => Some(Filter::Symbols),
            GotoMode::SymbolsInFile => Some(Filter::SymbolsInFile),
            _ => None,
        }
    }

    /// The field's hint, Fleet's wording where the shots show it.
    fn placeholder(self) -> &'static str {
        match self {
            GotoMode::Everything => "Search files, classes, functions, and symbols",
            GotoMode::Files => "Search files",
            GotoMode::Symbols => "Search symbols",
            GotoMode::SymbolsInFile => "Search symbols in the current file",
            GotoMode::Actions => "Search actions",
            GotoMode::Tools => "Search tools",
            GotoMode::TextSearch => "Search in files",
            GotoMode::Workspaces => "Search workspaces",
            // Estimate: Fleet's snippet list was never shot.
            GotoMode::Snippets => "Search snippets",
            // WEEP's own list (Fleet has none).
            GotoMode::Git => "Search branches and commit hashes",
            // Estimate: WEEP's own list.
            GotoMode::RecentLocations => "Search files and code",
        }
    }

    /// A list of its own shape: a title in place of the tab chips, no
    /// filter buttons, Tab does not switch lists.
    fn title(self) -> Option<&'static str> {
        match self {
            GotoMode::Workspaces => Some("Recent Workspaces"),
            // WEEP's own list (Fleet has none): its action's title.
            GotoMode::Snippets => Some("Insert Live Template"),
            GotoMode::Git => Some("Branches and Commits"),
            GotoMode::RecentLocations => Some("Recent Locations"),
            _ => None,
        }
    }

    /// What a `goto/*` chord for `asked` does while the panel shows `self`.
    pub fn reopen(self, asked: GotoMode) -> Reopen {
        if self == asked {
            Reopen::Close
        } else {
            Reopen::Switch
        }
    }

    /// Whether the popup keeps its full height (a preview or an outline).
    fn full_height(self) -> bool {
        matches!(
            self,
            GotoMode::Everything
                | GotoMode::Files
                | GotoMode::Symbols
                | GotoMode::SymbolsInFile
                | GotoMode::TextSearch
                | GotoMode::RecentLocations
        )
    }

    fn has_preview(self) -> bool {
        matches!(
            self,
            GotoMode::Everything
                | GotoMode::Files
                | GotoMode::Symbols
                | GotoMode::TextSearch
                | GotoMode::RecentLocations
        )
    }
}

/// Whether a click on a row goes to it. As the owner saw in Fleet
/// (2026-12-08): in a list beside its preview a single click selects the row
/// and shows its preview, and a double click goes; a list with no preview
/// showing goes on one click (with the preview hidden: an estimate).
fn click_goes(previewing: bool, clicks: usize) -> bool {
    !previewing || clicks >= 2
}

#[derive(Clone, Debug)]
pub enum GotoTarget {
    File(PathBuf),
    /// A symbol: the file and the byte range of its name.
    Symbol {
        path: PathBuf,
        range: Range<usize>,
    },
    /// A Fleet action id.
    Action(String),
    Tool(Tool),
    Workspace(PathBuf),
    /// M10: a snippet to insert at the active editor's carets.
    Snippet(Box<weep_settings::SnippetDef>),
    /// M12: a run.json row by name, run (or debugged, Alt+Enter).
    Run {
        name: String,
        kind: String,
        debug: bool,
    },
    /// M12: a branch (`main`, `origin/feature`), shown in History.
    Branch(String),
    /// M12: a commit, with its place in HEAD's log as Goto read it.
    Commit {
        id: String,
        index: usize,
    },
    /// M12: a snapshot of the Snapshots tool, by id.
    Snapshot(String),
    /// A pack's Goto item (`docs/plugins.md`, step 5): its action
    /// (`<pack>:<action>`, run with `key` chosen), else its place.
    Pack {
        action: Option<String>,
        key: String,
        location: Option<weep_pack::shown::Location>,
    },
    /// A text match: the file, its 0-based row, the byte range in the line.
    TextMatch {
        path: PathBuf,
        row: usize,
        range: Range<usize>,
    },
}

/// One row of the list.
#[derive(Clone)]
enum Row {
    Header(SharedString),
    Separator,
    Item(GotoItem),
    /// M12: a line of code under a recent location's row.
    Code(locations::CodeRow),
}

#[derive(Clone)]
pub struct GotoItem {
    pub title: SharedString,
    /// Shown after the title in `listItem.text.secondary` (a file's folder).
    pub detail: Option<SharedString>,
    /// Shown right-aligned in `text.secondary` (a symbol's file, an action's
    /// shortcut, a match's `file:line`, a workspace's path).
    pub right: Option<SharedString>,
    /// Shown after `right`, two blanks apart, and kept whole when the
    /// column is cut: `right` gives way first (a recent location's time
    /// after its enclosing symbol).
    pub right_tail: Option<SharedString>,
    pub icon: Option<&'static str>,
    /// A symbol's kind: its row draws the kind's badge in the icon's place
    /// (`structure_tool::badge`, as the Symbols tool does).
    pub kind: Option<SymbolKind>,
    pub target: GotoTarget,
    score: i32,
    /// Highlighted byte ranges in `title`.
    highlights: Vec<Range<usize>>,
    /// Outline depth and whether the row holds members (Symbols in File).
    depth: usize,
    container: bool,
    /// An action that cannot be used where the focus was: greyed, under
    /// the usable ones, and nothing on Enter (Fleet's Actions list).
    disabled: bool,
}

struct ActionQuery<'a> {
    text: &'a str,
    command: Option<String>,
}

impl<'a> ActionQuery<'a> {
    fn new(text: &'a str) -> Self {
        let command = text.contains([' ', '/', '-', '_']).then(|| {
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join("-")
                .replace(['/', '_'], "-")
                .to_ascii_lowercase()
        });
        Self { text, command }
    }

    fn item(&self, id: &str, title: String) -> Option<GotoItem> {
        let target = || GotoTarget::Action(id.to_owned());
        let label = if self.text.contains(['.', '…']) {
            title.as_str()
        } else {
            title.trim_end_matches("...").trim_end_matches('…')
        };
        if let Some(m) = fuzzy_match(self.text, label) {
            return Some(GotoPanel::item(title, &m, target()));
        }
        let mut m = if self.text.eq_ignore_ascii_case(id) {
            fuzzy_match(self.text, id)?
        } else {
            let query = self.command.as_deref()?;
            if !query.chars().any(char::is_alphanumeric) {
                return None;
            }
            let name = id.replace(['/', '_'], "-").to_ascii_lowercase();
            if !name
                .match_indices(query)
                .any(|(i, _)| i == 0 || name[..i].ends_with('-'))
            {
                return None;
            }
            fuzzy_match(query, &name)?
        };
        m.positions.clear();
        let mut item = GotoPanel::item(title, &m, target());
        item.detail = Some(id.to_owned().into());
        Some(item)
    }
}

impl GotoItem {
    fn right_label(&self, ix: usize, root: &Path) -> Option<gpui::AnyElement> {
        let label = crate::label::fitted(self.right.clone()?);
        let name = div().min_w_0().overflow_hidden();
        if let GotoTarget::Workspace(path) = &self.target {
            return Some(
                name.id(("workspace-path", ix))
                    .child(label.middle())
                    .tooltip(Tooltip::text(path.display().to_string()))
                    .into_any_element(),
            );
        }
        let GotoTarget::TextMatch { path, row, .. } = &self.target else {
            return Some(name.child(label).into_any_element());
        };
        let rel = match_paths::relative(root, path);
        Some(
            name.id(("match-path", ix))
                .text_right()
                .child(label.middle())
                .tooltip(Tooltip::text(format!("{rel}:{}", row + 1)))
                .into_any_element(),
        )
    }
}

/// What the workspace hands the panel to search.
pub struct GotoSources {
    pub root: PathBuf,
    pub files: Arc<FileIndex>,
    /// Files opened before, most recent first.
    pub recent: Vec<PathBuf>,
    /// The caret of each open file (the active tab's where a file is open
    /// in several): a file's preview shows it there.
    pub file_carets: HashMap<PathBuf, weep_text::Point>,
    /// The open documents' symbols as Goto searches them, the active file
    /// first.
    pub symbols: Vec<(PathBuf, Vec<Symbol>)>,
    /// The active file's rows in the Symbols tool, which `show-file-symbols`
    /// lists too (Fleet's popup is its tool's tree; seen in Smart Mode).
    pub outline: Vec<Symbol>,
    pub tools: Vec<Tool>,
    /// The tools called and shown otherwise in this workspace than by
    /// their own name and icon (the build tool's tool, by the build tools
    /// present), and the titles of their actions there, by id.
    pub tool_titles: crate::workspace::ToolTitles,
    pub action_titles: Vec<(&'static str, String)>,
    /// The tools in a panel right now, in panel order (the Tools tab's "Active").
    pub active_tools: Vec<Tool>,
    /// M10: the active file's snippets (`weep/insert-live-template`).
    pub snippets: Vec<weep_settings::SnippetDef>,
    /// M12: whether an editor is active (the snippet rows need one).
    pub has_editor: bool,
    /// M12: run.json's rows.
    pub runs: Vec<RunRow>,
    /// M12: the workspace's repository; read only once a query asks.
    pub repo: Option<weep_git::Repo>,
    /// M12: the Snapshots tool's snapshots, newest first.
    pub snapshots: Vec<weep_history::Snapshot>,
    pub preview_hidden: bool,
    /// `goto_panel.showShortcuts`: the Actions tab's shortcut column.
    pub show_shortcuts: bool,
    /// `ff.previewAndPrioritiseFileSymbolsInGotoEverywhere`.
    pub symbols_first: bool,
    /// The open documents' unsaved text, for the Text Search tab.
    pub overrides: Overrides,
    pub exclude: Vec<String>,
    pub search_big_files: bool,
    /// The actions left out of the Actions list, by the start of their ids:
    /// those of a tool the workspace has nothing for yet (rule 4 of
    /// admission; `weep/database/` before a database file is here).
    pub hidden_actions: Vec<&'static str>,
    /// The actions nothing would take where the focus was when the panel
    /// opened: the Actions list greys them and lists them last.
    pub unavailable_actions: std::collections::HashSet<&'static str>,
    /// Packs' actions whose check passed for this opening, as
    /// (`<pack>:<action>`, name): `None` until the Actions list first
    /// shows, when the panel asks ([`GotoEvent::WantPackActions`]), so a
    /// pack is started only when its actions are wanted.
    pub pack_actions: Option<Vec<(String, String)>>,
    /// The packs' Goto groups for this opening of the Goto list, each
    /// listed after WEEP's own groups when a query matches its items.
    pub pack_groups: Vec<weep_pack::shown::GotoGroup>,
    /// M12: the recent locations, newest first, and whether the list
    /// shows only the changed ones; where the caret is (file, line).
    pub locations: Vec<LocationRow>,
    pub changed_only: bool,
    pub here: Option<(PathBuf, usize)>,
}

#[derive(Clone, Debug)]
pub enum GotoEvent {
    /// Enter (or a click): open the target; `split` for Shift+Enter.
    Open {
        target: GotoTarget,
        split: bool,
    },
    Cancel,
    ShowSearch,
    /// `toggle-goto-preview` flipped the preview; the workspace remembers it.
    PreviewToggled(bool),
    /// Text Search: replace every match of the query in the listed files.
    ReplaceAll {
        query: GrepQuery,
        replacement: String,
        files: Arc<[FileMatches]>,
    },
    /// Text Search: replace the selected match alone.
    ReplaceOne(Replacement),
    /// The Actions list shows and the packs' actions were not asked for
    /// yet: the workspace answers with [`GotoPanel::set_pack_actions`].
    WantPackActions,
    /// M12: Delete on a recent location's row: the workspace forgets it.
    RemoveLocation {
        path: PathBuf,
        line: usize,
    },
}

/// Where the preview shows its file: a file at its open editor's caret (at
/// its start when it is not open), a symbol's name, a text match.
#[derive(Clone, Debug, PartialEq)]
enum PreviewLocation {
    File(Option<weep_text::Point>),
    Symbol(Range<usize>),
    TextMatch(usize, Range<usize>),
}

impl GotoTarget {
    fn preview_location(
        &self,
        carets: &HashMap<PathBuf, weep_text::Point>,
    ) -> Option<(&Path, PreviewLocation)> {
        match self {
            Self::File(path) => Some((path, PreviewLocation::File(carets.get(path).copied()))),
            Self::Symbol { path, range } => Some((path, PreviewLocation::Symbol(range.clone()))),
            Self::TextMatch { path, row, range } => {
                Some((path, PreviewLocation::TextMatch(*row, range.clone())))
            }
            _ => None,
        }
    }
}

/// What keeps the preview's scroll (WEEP's rule, an estimate): the preview
/// moves only when the selected row shows another place. (Rows the pointer
/// crosses never take the selection: they are only washed.)
#[derive(Debug, Default)]
struct PreviewPlace {
    shown: Option<(PathBuf, PreviewLocation)>,
}

impl PreviewPlace {
    /// Whether the preview moves to `at` in `path`: not when it shows that
    /// place already.
    fn place(&mut self, path: &Path, at: &PreviewLocation) -> bool {
        if self
            .shown
            .as_ref()
            .is_some_and(|(p, a)| p == path && a == at)
        {
            return false;
        }
        self.shown = Some((path.to_path_buf(), at.clone()));
        true
    }

    /// The preview is gone; the next one is placed afresh.
    fn clear(&mut self) {
        self.shown = None;
    }
}

/// Gives the panel a document to preview: an open one, or one read for the purpose.
pub type OpenDocument = Rc<dyn Fn(&Path, &mut App) -> Option<Entity<Document>>>;

/// The Text Search tab's state.
struct TextSearch {
    replace: Entity<TextInput>,
    folder: Entity<TextInput>,
    mask: Entity<TextInput>,
    replace_mode: bool,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    run: SearchRun,
    resume: Option<Location>,
    report: Option<ReplaceReport>,
}

struct ReplaceReport {
    text: SharedString,
    warning: bool,
}

impl ReplaceReport {
    fn color(&self, theme: &Theme) -> gpui::Hsla {
        match (self.warning, theme.dark) {
            (false, _) => theme.text_secondary,
            (true, true) => theme.problem_warning_underline,
            (true, false) => theme.warning,
        }
    }

    fn label(&self, theme: &Theme) -> gpui::Stateful<gpui::Div> {
        div()
            .id("goto-replace-report")
            .min_w_0()
            .overflow_hidden()
            .text_color(self.color(theme))
            .tooltip(Tooltip::text(self.text.clone()))
            .child(crate::label::fitted(self.text.clone()))
    }
}

pub struct GotoPanel {
    mode: GotoMode,
    input: Entity<TextInput>,
    sources: GotoSources,
    workspaces: std::cell::OnceCell<Vec<crate::layout::Recent>>,
    rows: Vec<Row>,
    selected: usize,
    scroll: ScrollHandle,
    popup_scroll: ScrollHandle,
    focus_handle: FocusHandle,
    /// The selected file shown read-only under the list.
    preview: Option<(PathBuf, Entity<EditorView>)>,
    preview_place: PreviewPlace,
    open_document: OpenDocument,
    search: TextSearch,
    /// The tui skin's list, scrolled in whole rows.
    tui_scroll: RowScroll,
    /// M12: the branches and commits, read once a query asks.
    git: kinds::GitObjects,
    /// The three filter chips, preview, toolbar and replace actions.
    stops: [FocusHandle; 8],
    /// The preview was drawn in the last frame: a stop only then.
    preview_shown: bool,
    page_rows: usize,
}

/// [`GotoPanel::stops`]' places.
const STOP_PREVIEW: usize = 3;
const STOP_TOGGLE: usize = 4;
const STOP_WINDOW: usize = 5;
const STOP_ONE: usize = 6;
const STOP_ALL: usize = 7;

impl EventEmitter<GotoEvent> for GotoPanel {}

impl Focusable for GotoPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

/// `src/main.rs` → ("main.rs", Some("src")).
fn split_rel(rel: &str) -> (String, Option<String>) {
    match rel.rsplit_once('/') {
        Some((dir, name)) => (name.to_string(), Some(dir.to_string())),
        None => (rel.to_string(), None),
    }
}

/// Char positions of a match turned into byte ranges of the title.
fn byte_ranges(title: &str, positions: &[usize]) -> Vec<Range<usize>> {
    let offsets: Vec<usize> = title
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(title.len()))
        .collect();
    positions
        .iter()
        .filter(|p| **p + 1 < offsets.len())
        .map(|&p| offsets[p]..offsets[p + 1])
        .collect()
}

impl GotoPanel {
    pub fn new(
        mode: GotoMode,
        sources: GotoSources,
        initial: &str,
        open_document: OpenDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut input = TextInput::new(mode.placeholder(), cx);
            // The popup draws its own prompt cell in the tui skin.
            input.tui_prompt = false;
            // Tab walks the popup's stops (`popup_tab`).
            input.pass_tab = true;
            input
        });
        if !initial.is_empty() {
            input.update(cx, |i, cx| {
                i.set_text(initial, cx);
                i.select_all(cx);
            });
        }
        cx.subscribe_in(&input, window, Self::on_input).detach();
        let replace = cx.new(|cx| {
            let mut input = TextInput::new("Replace", cx);
            // The popup draws its own prompt cell in the tui skin.
            input.tui_prompt = false;
            input.pass_tab = true;
            input
        });
        let folder = cx.new(|cx| {
            let mut input = TextInput::new("In folder", cx);
            // The popup draws its own prompt cell in the tui skin.
            input.tui_prompt = false;
            input.pass_tab = true;
            input
        });
        let mask = cx.new(|cx| {
            let mut input = TextInput::new("File mask: *.*", cx);
            input.pass_tab = true;
            input
        });
        cx.subscribe_in(&replace, window, Self::on_input).detach();
        cx.subscribe(&folder, Self::on_scope_input).detach();
        cx.subscribe(&mask, Self::on_scope_input).detach();
        let mut panel = GotoPanel {
            mode,
            input,
            sources,
            workspaces: Default::default(),
            rows: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            popup_scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            preview: None,
            preview_place: PreviewPlace::default(),
            tui_scroll: RowScroll::default(),
            git: Default::default(),
            stops: std::array::from_fn(|_| cx.focus_handle()),
            preview_shown: false,
            page_rows: 1,
            open_document,
            search: TextSearch {
                replace,
                folder,
                mask,
                replace_mode: false,
                case_sensitive: false,
                whole_word: false,
                regex: false,
                run: SearchRun::default(),
                resume: None,
                report: None,
            },
        };
        panel.refilter(cx);
        panel
    }

    pub fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string()
    }

    /// Switches the list (a tab or filter click, Tab, or another `goto/*`
    /// chord while open).
    pub fn set_mode(&mut self, mode: GotoMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.search.run = SearchRun::default();
            self.mode = mode;
            if mode == GotoMode::Actions && self.sources.pack_actions.is_none() {
                cx.emit(GotoEvent::WantPackActions);
            }
            self.input
                .update(cx, |i, cx| i.set_placeholder(mode.placeholder(), cx));
            self.refilter(cx);
        }
    }

    pub fn mode(&self) -> GotoMode {
        self.mode
    }

    /// The packs' actions for this opening (asked for by
    /// [`GotoEvent::WantPackActions`]).
    pub fn set_pack_actions(&mut self, rows: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.sources.pack_actions = Some(rows);
        self.refilter(cx);
    }

    pub fn replace_mode(&self) -> bool {
        self.search.replace_mode
    }

    /// Another list's `goto/*` chord while open: that list, the field
    /// emptied ([`Reopen::Switch`]).
    pub fn switch_to(&mut self, mode: GotoMode, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_text("", cx));
        self.selected = 0;
        if self.mode == mode {
            self.refilter(cx);
        } else {
            self.set_mode(mode, cx);
        }
    }

    /// Text Search scoped to `folder` (the Files tool's "Find in Files..."
    /// on a folder): its path relative to the workspace in the "In folder"
    /// field, as Fleet fills it.
    pub fn set_folder(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if let Some(text) = weep_search::scope_text(&self.sources.root, folder) {
            self.search
                .folder
                .update(cx, |f, cx| f.set_text_at_end(&text, cx));
            self.search(true, cx);
        }
    }

    /// `replace-in-path`: the Text Search tab with its Replace field.
    pub fn set_replace_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        self.search.report = None;
        self.search.replace_mode = on;
        cx.notify();
    }

    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.sources.preview_hidden = !self.sources.preview_hidden;
        self.update_preview(cx);
        cx.emit(GotoEvent::PreviewToggled(self.sources.preview_hidden));
        cx.notify();
    }

    fn on_input(
        &mut self,
        field: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed if field == &self.search.replace => {
                self.search.run.cancel_open();
                if self.search.report.take().is_some() {
                    cx.notify();
                }
            }
            InputEvent::Changed => self.refilter(cx),
            InputEvent::Submit { shift } => self.submit(field, *shift, window, cx),
            InputEvent::Cancel => cx.emit(GotoEvent::Cancel),
            // The field passes Tab on (`pass_tab`): `popup_tab` walks.
            InputEvent::Tab { .. } => {}
        }
    }

    /// Tab's stops in the probe's order (§1): the field, the filter chips
    /// (the Goto tab), the preview with its badge, the preview toggle, the
    /// open-in-window icon; the Tools and Actions lists have no other stop
    /// than the field. Text Search keeps its fields' own order.
    fn focus_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut out = vec![self.input.read(cx).focus_handle(cx)];
        if self.mode == GotoMode::TextSearch {
            let s = &self.search;
            if s.replace_mode {
                out.push(s.replace.read(cx).focus_handle(cx));
            }
            out.push(s.folder.read(cx).focus_handle(cx));
            out.push(s.mask.read(cx).focus_handle(cx));
            if s.replace_mode && !s.run.results.is_empty() {
                out.push(self.stops[STOP_ONE].clone());
                if s.run.results.can_replace_all() {
                    out.push(self.stops[STOP_ALL].clone());
                }
            }
        }
        if self.mode.tab() == Tab::Goto && self.mode.title().is_none() {
            out.extend(self.stops[..3].iter().cloned());
        }
        if self.preview_shown && Skin::current(cx) != Skin::Tui {
            out.push(self.stops[STOP_PREVIEW].clone());
        }
        if self.mode.has_preview() && self.mode.title().is_none() {
            out.push(self.stops[STOP_TOGGLE].clone());
            if self.mode == GotoMode::TextSearch || Skin::current(cx) != Skin::Tui {
                out.push(self.stops[STOP_WINDOW].clone());
            }
        }
        out
    }

    fn tab_stop(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.focus_stops(cx);
        crate::focus_cycle::step(&stops, forward, window, cx);
        cx.notify();
    }

    fn popup_tab(&mut self, _: &PopupTab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_stop(true, window, cx);
    }

    fn popup_back_tab(&mut self, _: &PopupBackTab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_stop(false, window, cx);
    }

    /// A chip pressed by Space or Enter: it is the filter (or, on, it
    /// turns off), and the field has the focus again (the probe, §2).
    fn press_filter(&mut self, filter: Filter, window: &mut Window, cx: &mut Context<Self>) {
        let mode = if self.mode.filter() == Some(filter) {
            GotoMode::Everything
        } else {
            filter.mode()
        };
        self.set_mode(mode, cx);
        self.focus_handle(cx).focus(window, cx);
    }

    fn submit(
        &mut self,
        field: &Entity<TextInput>,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.search.run.searching() {
            self.search
                .run
                .open_when_ready(split, field.focus_handle(cx), window, cx, |this| {
                    &mut this.search.run
                });
        } else if self.mode == GotoMode::TextSearch && self.rows.is_empty() {
            self.search(false, cx);
        } else {
            self.open_selected(split, cx);
        }
    }

    fn on_scope_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => self.search(true, cx),
            InputEvent::Submit { .. } => self.search(false, cx),
            InputEvent::Cancel => cx.emit(GotoEvent::Cancel),
            InputEvent::Tab { .. } => {}
        }
    }

    fn open_selected(&mut self, split: bool, cx: &mut Context<Self>) {
        if let Some(Row::Item(item)) = self.rows.get(self.selected) {
            if item.disabled {
                return;
            }
            let line = self.mode.query_parts(self.input.read(cx).text()).1;
            let target = match (&item.target, line) {
                (GotoTarget::File(path), Some((line, column))) => GotoTarget::TextMatch {
                    path: path.clone(),
                    row: line.saturating_sub(1),
                    // The column's byte in the line (clamped to the line).
                    range: column - 1..column - 1,
                },
                (target, _) => target.clone(),
            };
            cx.emit(GotoEvent::Open { target, split });
        }
    }

    fn item_indices(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, Row::Item(_)))
            .map(|(ix, _)| ix)
            .collect()
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !matches!(self.rows.get(ix), Some(Row::Item(_))) {
            return;
        }
        self.selected = ix;
        self.scroll.scroll_to_item(ix);
        self.popup_scroll.scroll_to_bottom();
        self.update_preview(cx);
        cx.notify();
    }

    /// A click on row `ix`: beside a shown preview the first click selects
    /// the row, which shows its preview, and the second goes to it
    /// ([`click_goes`]); elsewhere one click goes.
    fn click(&mut self, ix: usize, clicks: usize, shift: bool, cx: &mut Context<Self>) {
        if click_goes(self.preview_shown, clicks) {
            self.selected = ix;
            self.open_selected(shift, cx);
        } else if self.selected != ix {
            self.select(ix, cx);
        }
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let items = self.item_indices();
        if items.is_empty() {
            return;
        }
        let pos = items
            .iter()
            .position(|&i| i == self.selected)
            .map(|p| p as isize)
            .unwrap_or(0);
        let next = (pos + delta).clamp(0, items.len() as isize - 1) as usize;
        self.select(items[next], cx);
        // A recent location's code under its row comes into view with it.
        if self.mode == GotoMode::RecentLocations && delta > 0 {
            self.scroll.scroll_to_item(self.location_end(items[next]));
        }
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }
    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }
    fn page_up(&mut self, _: &PopupPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-(self.page_rows as isize), cx);
    }
    fn page_down(&mut self, _: &PopupPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(self.page_rows as isize, cx);
    }

    // ---- the lists ---------------------------------------------------------------

    fn item(title: String, m: &FuzzyMatch, target: GotoTarget) -> GotoItem {
        let highlights = byte_ranges(&title, &m.positions);
        GotoItem {
            title: title.into(),
            detail: None,
            right: None,
            right_tail: None,
            icon: None,
            kind: None,
            target,
            score: m.score,
            highlights,
            depth: 0,
            container: false,
            disabled: false,
        }
    }

    fn file_item(&self, rel: &str, m: FuzzyMatch) -> GotoItem {
        let (name, dir) = split_rel(rel);
        let name_start = rel.chars().count() - name.chars().count();
        let positions: Vec<usize> = m
            .positions
            .iter()
            .filter(|p| **p >= name_start)
            .map(|p| p - name_start)
            .collect();
        let mut item = Self::item(
            name.clone(),
            &FuzzyMatch {
                score: m.score,
                positions,
            },
            GotoTarget::File(self.sources.files.absolute(rel)),
        );
        item.icon = Some(file_icon(&name));
        item.detail = dir.map(Into::into);
        item
    }

    fn recent_items(&self, query: &str) -> Vec<GotoItem> {
        let root = &self.sources.root;
        self.sources
            .recent
            .iter()
            .filter(|p| p.exists())
            .filter_map(|path| {
                let name = file_name(path);
                let m = fuzzy_match(query, &name)?;
                let rel = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(|r| r.parent())
                    .map(|d| d.to_string_lossy().replace('\\', "/"))
                    .filter(|d| !d.is_empty());
                let mut item = Self::item(name.clone(), &m, GotoTarget::File(path.clone()));
                item.icon = Some(file_icon(&name));
                item.detail = rel.map(Into::into);
                // Recent files lead the empty list; with a query they rank with the rest.
                item.score += 10;
                Some(item)
            })
            .collect()
    }

    fn file_items(&self, query: &str, limit: usize) -> Vec<GotoItem> {
        self.sources
            .files
            .matches(query, limit)
            .into_iter()
            .map(|(rel, m)| self.file_item(rel, m))
            .collect()
    }

    fn symbol_items(&self, query: &str) -> Vec<GotoItem> {
        let mut out = Vec::new();
        for (file_ix, (path, symbols)) in self.sources.symbols.iter().enumerate() {
            let file = file_name(path);
            for s in symbols {
                let Some(m) = fuzzy_match(query, &s.name) else {
                    continue;
                };
                let mut item = Self::item(
                    s.name.clone(),
                    &m,
                    GotoTarget::Symbol {
                        path: path.clone(),
                        range: s.range.clone(),
                    },
                );
                item.icon = Some(s.kind.icon());
                item.kind = Some(s.kind);
                item.right = Some(file.clone().into());
                // The active file's symbols come first on a tie.
                item.score -= file_ix as i32;
                out.push(item);
            }
        }
        out
    }

    /// The active file's outline: the Symbols tool's rows in source order
    /// with their signatures, indented by depth; a query filters it.
    fn outline_items(&self, query: &str) -> Vec<GotoItem> {
        let Some((path, _)) = self.sources.symbols.first() else {
            return Vec::new();
        };
        let symbols = &self.sources.outline;
        let mut out = Vec::new();
        for (ix, s) in symbols.iter().enumerate() {
            let Some(m) = fuzzy_match(query, &s.signature) else {
                continue;
            };
            let has_members = symbols.get(ix + 1).is_some_and(|n| n.depth > s.depth);
            let mut item = Self::item(
                s.signature.clone(),
                &m,
                GotoTarget::Symbol {
                    path: path.clone(),
                    range: s.range.clone(),
                },
            );
            item.icon = Some(s.kind.icon());
            item.kind = Some(s.kind);
            item.depth = s.depth;
            // A chevron only where rows follow (Fleet's popup: none on a
            // struct with no fields; seen).
            item.container = has_members;
            // Source order, not score order.
            item.score = -(ix as i32);
            out.push(item);
        }
        out
    }

    fn action_items(&self, query: &str, cx: &App) -> Vec<GotoItem> {
        let query = ActionQuery::new(query);
        let hidden = &self.sources.hidden_actions;
        let built_in = ACTION_IDS
            .iter()
            .copied()
            .filter(|id| !is_plain_key(id))
            .filter(|id| !hidden.iter().any(|start| id.starts_with(start)))
            .map(|id| {
                let title = self
                    .sources
                    .action_titles
                    .iter()
                    .find(|(of, _)| *of == id)
                    .map(|(_, title)| title.clone())
                    .unwrap_or_else(|| action_title(id));
                (id, title)
            });
        let packs = self
            .sources
            .pack_actions
            .iter()
            .flatten()
            .map(|(id, title)| (id.as_str(), title.clone()));
        built_in
            .chain(packs)
            .filter_map(|(id, title)| {
                let mut item = query.item(id, title)?;
                item.disabled = self.sources.unavailable_actions.contains(id);
                if self.sources.show_shortcuts {
                    item.right = hint_for(cx, id).map(Into::into);
                }
                Some(item)
            })
            .collect()
    }

    fn tool_item(titles: &crate::workspace::ToolTitles, tool: Tool, m: &FuzzyMatch) -> GotoItem {
        let (label, icon) = crate::workspace::tool_title(titles, tool);
        let mut item = Self::item(label.to_string(), m, GotoTarget::Tool(tool));
        item.icon = Some(icon);
        item
    }

    fn workspace_items(&self, query: &str) -> Vec<GotoItem> {
        self.workspaces
            .get_or_init(|| crate::layout::Layout::recent_workspaces(None))
            .iter()
            .filter_map(|row| Self::workspace_item(row, query))
            .collect()
    }

    fn workspace_item(row: &crate::layout::Recent, query: &str) -> Option<GotoItem> {
        let matched = fuzzy_match(query, &row.name).or_else(|| {
            let mut path = fuzzy_match(query, &row.path)?;
            path.positions.clear();
            Some(path)
        })?;
        let mut item = Self::item(
            row.name.clone(),
            &matched,
            GotoTarget::Workspace(row.root.clone()),
        );
        item.right = Some(row.path.clone().into());
        Some(item)
    }

    /// M10: the snippets by their name (the first prefix), else by their
    /// description, the description shown after the name. With no query
    /// they keep their order (the bundled ones, then the user's).
    fn snippet_items(&self, query: &str) -> Vec<GotoItem> {
        self.sources
            .snippets
            .iter()
            .filter_map(|s| {
                let target = GotoTarget::Snippet(Box::new(s.clone()));
                let mut item = match fuzzy_match(query, s.name()) {
                    Some(m) => Self::item(s.name().to_string(), &m, target),
                    None => {
                        let m = fuzzy_match(query, &s.description)?;
                        let mut item = Self::item(s.name().to_string(), &m, target);
                        item.highlights.clear();
                        item.score -= 1000;
                        item
                    }
                };
                if !s.description.is_empty() {
                    item.detail = Some(s.description.clone().into());
                }
                Some(item)
            })
            .collect()
    }

    fn sorted(mut items: Vec<GotoItem>) -> Vec<GotoItem> {
        // The actions that cannot be used come after all that can (Fleet's
        // Actions list, seen with an empty query; with one, an estimate).
        items.sort_by(|a, b| {
            a.disabled
                .cmp(&b.disabled)
                .then_with(|| b.score.cmp(&a.score))
                .then_with(|| a.title.cmp(&b.title))
        });
        items.truncate(MAX_ROWS);
        items
    }

    /// The Actions list whole: Fleet's scrolls to its last action and on
    /// through the ones that cannot be used (seen), and the table is a few
    /// hundred rows at most.
    fn sorted_actions(mut items: Vec<GotoItem>) -> Vec<GotoItem> {
        items.sort_by_cached_key(|item| {
            (
                item.disabled,
                std::cmp::Reverse(item.score),
                item.title.to_lowercase(),
            )
        });
        items
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let q = self.mode.query_parts(&query).0;
        let mut rows: Vec<Row> = Vec::new();
        // The row to start on when not the first (M12, Recent Locations).
        let mut start: Option<usize> = None;
        let push_items = |rows: &mut Vec<Row>, items: Vec<GotoItem>| {
            rows.extend(items.into_iter().map(Row::Item));
        };
        match self.mode {
            GotoMode::Everything | GotoMode::Files | GotoMode::Symbols => {
                let (files, symbols) = match self.mode {
                    GotoMode::Files => (true, false),
                    GotoMode::Symbols => (false, true),
                    _ => (true, true),
                };
                if q.is_empty() {
                    let mut items = Vec::new();
                    if symbols && self.sources.symbols_first {
                        if let Some((path, syms)) = self.sources.symbols.first() {
                            items.extend(syms.iter().map(|s| {
                                let mut item = Self::item(
                                    s.name.clone(),
                                    &FuzzyMatch {
                                        score: 0,
                                        positions: Vec::new(),
                                    },
                                    GotoTarget::Symbol {
                                        path: path.clone(),
                                        range: s.range.clone(),
                                    },
                                );
                                item.icon = Some(s.kind.icon());
                                item.kind = Some(s.kind);
                                item.right = Some(file_name(path).into());
                                item
                            }));
                        }
                    }
                    if files {
                        items.extend(self.recent_items(q));
                    }
                    if !items.is_empty() {
                        rows.push(Row::Header("Recent".into()));
                        push_items(&mut rows, items);
                    }
                    // A pack's group that asks shows its first items too
                    // (`docs/plugins.md`, step 5).
                    if self.mode == GotoMode::Everything {
                        rows.extend(self.pack_rows_before_query());
                    }
                } else {
                    let mut items = Vec::new();
                    if files {
                        items.extend(self.file_items(q, MAX_ROWS));
                    }
                    if symbols {
                        items.extend(self.symbol_items(q));
                    }
                    let items = Self::sorted(items);
                    // M12: a branch starting with the query leads; the
                    // other kinds follow "Found".
                    let (lead, after) = if self.mode == GotoMode::Everything {
                        self.kind_rows(q, cx)
                    } else {
                        Default::default()
                    };
                    rows.extend(lead);
                    if !items.is_empty() {
                        rows.push(Row::Header("Found".into()));
                        push_items(&mut rows, items);
                    }
                    rows.extend(after);
                }
            }
            GotoMode::SymbolsInFile => {
                let mut items = self.outline_items(q);
                if !q.is_empty() {
                    items = Self::sorted(items);
                }
                push_items(&mut rows, items);
            }
            GotoMode::Actions => {
                push_items(&mut rows, Self::sorted_actions(self.action_items(q, cx)))
            }
            GotoMode::Tools => {
                let active: Vec<GotoItem> = self
                    .sources
                    .active_tools
                    .iter()
                    .filter_map(|t| {
                        let titles = &self.sources.tool_titles;
                        let (label, _) = crate::workspace::tool_title(titles, *t);
                        fuzzy_match(q, &label).map(|m| Self::tool_item(titles, *t, &m))
                    })
                    .collect();
                let all: Vec<GotoItem> = self
                    .sources
                    .tools
                    .iter()
                    .filter_map(|t| {
                        let titles = &self.sources.tool_titles;
                        let (label, _) = crate::workspace::tool_title(titles, *t);
                        fuzzy_match(q, &label).map(|m| Self::tool_item(titles, *t, &m))
                    })
                    .collect();
                if !active.is_empty() {
                    rows.push(Row::Header("Active".into()));
                    push_items(&mut rows, active);
                    rows.push(Row::Separator);
                }
                if !all.is_empty() {
                    rows.push(Row::Header("New".into()));
                    push_items(&mut rows, all);
                }
            }
            GotoMode::Workspaces => push_items(&mut rows, Self::sorted(self.workspace_items(q))),
            GotoMode::Snippets => {
                let mut items = self.snippet_items(q);
                if !q.is_empty() {
                    // Best first, the file's order among equals.
                    items.sort_by_key(|i| std::cmp::Reverse(i.score));
                }
                push_items(&mut rows, items);
            }
            GotoMode::Git => rows.extend(self.git_rows(q, cx)),
            GotoMode::TextSearch => {
                self.search(true, cx);
                return;
            }
            GotoMode::RecentLocations => {
                let (list, from) = self.location_rows(q);
                rows = list;
                start = from;
            }
        }
        self.rows = rows;
        self.selected = self.item_indices().first().copied().unwrap_or(0);
        if let Some(start) = start {
            self.selected = start;
        }
        self.scroll.scroll_to_item(0);
        self.tui_scroll.reset();
        self.update_preview(cx);
        cx.notify();
    }

    // ---- text search ------------------------------------------------------------------

    fn selected_match(&self) -> Option<Location> {
        let (path, line, range) = self.search.run.results.occurrences().nth(self.selected)?;
        Some(Location::Hit {
            path: path.to_path_buf(),
            row: line.row,
            start: range.start,
        })
    }

    pub(crate) fn search_seed(&self, cx: &App) -> SearchSeed {
        let s = &self.search;
        SearchSeed {
            text: self.query(cx),
            options: self.search_options(cx),
            replacement: s
                .replace_mode
                .then(|| s.replace.read(cx).text().to_string()),
            selected: self.selected_match().or_else(|| s.resume.clone()),
        }
    }

    fn search_options(&self, cx: &App) -> GrepOptions {
        let s = &self.search;
        GrepOptions {
            case_sensitive: s.case_sensitive,
            whole_word: s.whole_word,
            regex: s.regex,
            mask: s.mask.read(cx).text().to_string(),
            path: s.folder.read(cx).text().to_string(),
            exclude: self.sources.exclude.clone(),
            search_big_files: self.sources.search_big_files,
            limit: MAX_ROWS,
            context: 0,
        }
    }

    fn search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.search.report = None;
        self.search.resume = None;
        self.start_search(debounce, cx);
    }

    fn start_search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        if self.mode != GotoMode::TextSearch {
            return;
        }
        self.rows.clear();
        self.selected = 0;
        self.drop_preview();
        self.search.run = SearchRun::start(
            &self.sources.root,
            &self.sources.overrides,
            self.query(cx),
            self.search_options(cx),
            debounce,
            cx,
            |this, run, cx| {
                let open = this.search.run.finish(run, cx);
                this.rows = this.match_rows();
                if let Some(Location::Hit { path, row, start }) = this.search.resume.take() {
                    this.selected = this
                        .search
                        .run
                        .results
                        .index_from(&path, row, start)
                        .unwrap_or(0);
                }
                this.scroll.scroll_to_item(this.selected);
                this.popup_scroll.scroll_to_bottom();
                this.tui_scroll.reset();
                if let Some(split) = open {
                    this.open_selected(split, cx);
                } else {
                    this.update_preview(cx);
                }
            },
        );
    }

    /// One row per match, as Fleet lists them: the line without its indent,
    /// the match highlighted, `file:line` at the right.
    fn match_rows(&self) -> Vec<Row> {
        let results = &self.search.run.results;
        let labels = match_paths::labels(
            &self.sources.root,
            results.files().iter().map(|file| file.path.as_path()),
        );
        results
            .occurrences()
            .map(|(path, line, r)| {
                let name = &labels[path];
                let (text, hit) = line.snippet(r);
                Row::Item(GotoItem {
                    title: text.replace('\t', " ").into(),
                    detail: None,
                    right: Some(format!("{name}:{}", line.row + 1).into()),
                    right_tail: None,
                    icon: None,
                    kind: None,
                    target: GotoTarget::TextMatch {
                        path: path.to_path_buf(),
                        row: line.row,
                        range: r.clone(),
                    },
                    score: 0,
                    highlights: vec![hit],
                    depth: 0,
                    container: false,
                    disabled: false,
                })
            })
            .collect()
    }

    fn toggle_search_option(&mut self, which: usize, cx: &mut Context<Self>) {
        match which {
            0 => self.search.case_sensitive = !self.search.case_sensitive,
            1 => self.search.whole_word = !self.search.whole_word,
            2 => self.search.regex = !self.search.regex,
            _ => {
                self.set_replace_mode(!self.search.replace_mode, cx);
                return;
            }
        }
        self.search(false, cx);
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some((query, files)) = self.search.run.results.to_replace() else {
            return;
        };
        cx.emit(GotoEvent::ReplaceAll {
            query,
            replacement: self.search.replace.read(cx).text().to_string(),
            files,
        });
    }

    fn replace_one(&mut self, cx: &mut Context<Self>) {
        let replacement = self.search.replace.read(cx).text();
        if let Some(edit) = self
            .search
            .run
            .results
            .to_replace_one(self.selected, replacement)
        {
            cx.emit(GotoEvent::ReplaceOne(edit));
        }
    }

    pub fn show_replacement(&mut self, message: &str, warning: bool, cx: &mut Context<Self>) {
        self.search.report = Some(ReplaceReport {
            text: message.to_owned().into(),
            warning,
        });
        cx.notify();
    }

    pub fn replaced(&mut self, edit: &Replacement) {
        self.search.report = None;
        let (row, start) = edit.end();
        self.search.resume = Some(Location::Hit {
            path: edit.path.clone(),
            row,
            start,
        });
    }

    pub fn refresh(&mut self, open_document: OpenDocument, cx: &mut Context<Self>) {
        // Replace may have opened a new buffer since the popup was created.
        self.open_document = open_document;
        if self.mode == GotoMode::TextSearch {
            if self.search.resume.is_none() {
                self.search.resume = self.selected_match();
            }
            self.start_search(true, cx);
        }
    }

    fn count_text(&self, cx: &App) -> SharedString {
        if let Some(err) = &self.search.run.error {
            return err.clone().into();
        }
        if self.search.run.searching() {
            return "Searching…".into();
        }
        if self.query(cx).is_empty() {
            return "".into();
        }
        let results = &self.search.run.results;
        if results.is_empty() {
            "No results".into()
        } else {
            results.counter().into()
        }
    }

    // ---- the preview ---------------------------------------------------------------

    fn drop_preview(&mut self) {
        self.preview = None;
        self.preview_place.clear();
    }

    /// Shows the selected row's file in the preview: its own read-only view
    /// on the document, so the file's editor keeps its caret and scroll. The
    /// view stays (and keeps its scroll) while the row shows the same place.
    fn update_preview(&mut self, cx: &mut Context<Self>) {
        if self.sources.preview_hidden || !self.mode.has_preview() {
            self.drop_preview();
            return;
        }
        let Some(Row::Item(item)) = self.rows.get(self.selected) else {
            self.drop_preview();
            return;
        };
        let Some((path, at)) = item.target.preview_location(&self.sources.file_carets) else {
            self.drop_preview();
            return;
        };
        let path = path.to_path_buf();
        let editor = match &self.preview {
            Some((p, e)) if *p == path => e.clone(),
            _ => {
                self.preview_place.clear();
                let Some(document) = (self.open_document)(&path, cx) else {
                    self.drop_preview();
                    return;
                };
                let editor = cx.new(|cx| EditorView::goto_preview(document, cx));
                self.preview = Some((path.clone(), editor.clone()));
                editor
            }
        };
        if !self.preview_place.place(&path, &at) {
            return;
        }
        editor.update(cx, |e, cx| {
            let mut highlight = None;
            match at {
                PreviewLocation::File(caret) => {
                    let caret = caret.unwrap_or_default();
                    e.goto(caret.row, caret.column, cx);
                }
                PreviewLocation::Symbol(range) => e.select_bytes(range, cx),
                PreviewLocation::TextMatch(row, range) => {
                    let buffer = &e.document.read(cx).buffer;
                    let chars = buffer.search_range(row, range);
                    let point = buffer.offset_to_point(chars.start);
                    e.goto(point.row, point.column, cx);
                    highlight = Some(Rc::from([chars]));
                }
            }
            e.set_search(highlight, cx);
        });
    }

    /// The preview's breadcrumb: the path from the root, then the symbol.
    fn breadcrumb(&self, cx: &mut App) -> Vec<SharedString> {
        let Some(Row::Item(item)) = self.rows.get(self.selected) else {
            return Vec::new();
        };
        let (path, tail) = match &item.target {
            GotoTarget::File(p) => (p, None),
            GotoTarget::Symbol { path, .. } => (path, Some(item.title.clone())),
            GotoTarget::TextMatch { path, .. } => {
                let name = self.preview.as_ref().and_then(|(_, editor)| {
                    editor.update(cx, |e, cx| {
                        let at = e.caret(cx);
                        e.document.update(cx, |doc, _| doc.crumb(at))
                    })
                });
                (path, name.map(Into::into))
            }
            _ => return Vec::new(),
        };
        let rel = path.strip_prefix(&self.sources.root).unwrap_or(path);
        let mut crumbs: Vec<SharedString> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_string().into())
            .collect();
        crumbs.extend(tail);
        crumbs
    }

    // ---- rendering -------------------------------------------------------------------

    fn render_row(
        &self,
        ix: usize,
        row: &Row,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        match row {
            Row::Header(text) => div()
                .h(px(m.goto_header_height))
                .px(px(m.popup_row_pad_x))
                .flex_shrink_0()
                .flex()
                .items_center()
                .text_color(theme.text_secondary)
                .child(text.clone())
                .into_any_element(),
            Row::Separator => div()
                .mt(px(m.goto_separator_above - 2.))
                .mb(px(m.goto_separator_below))
                .h(px(1.))
                .flex_shrink_0()
                .bg(theme.popup_separator)
                .into_any_element(),
            Row::Code(code) => self.render_code_row(ix, code, theme, m, cx),
            Row::Item(item) => {
                let selected = ix == self.selected;
                let entity = cx.entity();
                // A disabled action's title is the shortcut column's grey
                // (measured in Fleet Dark: 154 against the hint's 153).
                let text_color = if item.disabled {
                    theme.list_text_secondary
                } else if selected {
                    theme.list_text_focused
                } else {
                    theme.list_text
                };
                let highlights: Vec<(Range<usize>, HighlightStyle)> = item
                    .highlights
                    .iter()
                    .map(|r| {
                        (
                            r.clone(),
                            HighlightStyle {
                                color: Some(theme.search_match_text),
                                background_color: Some(theme.search_match_bg),
                                ..Default::default()
                            },
                        )
                    })
                    .collect();
                let search = self.mode == GotoMode::TextSearch;
                let title = if let Some(hit) = item.highlights.first().filter(|_| search) {
                    div().flex_1().min_w_0().overflow_hidden().child(
                        crate::label::fitted(item.title.clone())
                            .reveal(hit.clone())
                            .highlights(highlights),
                    )
                } else {
                    div()
                        .flex_shrink_0()
                        .child(StyledText::new(item.title.clone()).with_highlights(highlights))
                };
                let indent = item.depth as f32 * m.goto_tree_indent;
                let outline = self.mode == GotoMode::SymbolsInFile;
                div()
                    .h(px(m.goto_row_pitch))
                    .flex_shrink_0()
                    .child(
                        div()
                            .id(ElementId::NamedInteger("goto-row".into(), ix as u64))
                            .h(px(m.goto_row_height))
                            .pl(px(m.popup_row_pad_x + indent))
                            .pr(px(m.popup_row_pad_x))
                            .flex()
                            .items_center()
                            .gap(px(m.popup_row_icon_gap))
                            .rounded(px(m.popup_row_radius))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(text_color)
                            // The selection stays where a key or a click
                            // put it in every list: a row under the pointer
                            // is only washed. Fleet's Actions gave it the
                            // selection (`goto-hover`, 2026-12-07); the owner
                            // has it stay there and in Tools (2026-12-08).
                            .when(selected, |d| d.bg(theme.list_bg_focused))
                            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .on_click(move |event, _, cx| {
                                let shift = event.modifiers().shift;
                                let clicks = event.click_count();
                                entity.update(cx, |this, cx| {
                                    this.click(ix, clicks, shift, cx);
                                })
                            })
                            .when(outline, |d| {
                                d.child(div().size(px(m.icon_size)).flex_shrink_0().when(
                                    item.container,
                                    |d| {
                                        d.child(icon(
                                            "expui/general/chevronDown",
                                            m.icon_size,
                                            theme.icon_secondary,
                                        ))
                                    },
                                ))
                            })
                            .children(match item.kind {
                                Some(kind) => Some(
                                    crate::structure_tool::badge(kind, m, theme).into_any_element(),
                                ),
                                None => item.icon.map(|path| {
                                    icon(path, m.icon_size, theme.icon_secondary).into_any_element()
                                }),
                            })
                            .child(title)
                            .children(item.detail.clone().map(|d| {
                                div()
                                    .ml(px(m.popup_row_icon_gap))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(theme.list_text_secondary)
                                    .child(crate::label::fitted(d))
                            }))
                            .when(!search, |d| d.child(div().flex_1()))
                            .when(item.right.is_some() || item.right_tail.is_some(), |d| {
                                // The tail (a recent location's time) stays
                                // whole; `right` takes the ellipsis.
                                d.child(
                                    div()
                                        .flex_shrink_0()
                                        .map(|d| {
                                            if search {
                                                d.max_w(gpui::relative(0.5))
                                            } else {
                                                d.max_w(px(m.goto_width * 0.6))
                                            }
                                        })
                                        .flex()
                                        .overflow_hidden()
                                        .text_color(theme.text_secondary)
                                        .children(item.right_label(ix, &self.sources.root))
                                        .children(item.right_tail.clone().map(|t| {
                                            let t = if item.right.is_some() {
                                                format!("  {t}")
                                            } else {
                                                t.to_string()
                                            };
                                            div().flex_shrink_0().child(SharedString::from(t))
                                        })),
                                )
                            }),
                    )
                    .into_any_element()
            }
        }
    }

    fn body(&self, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let close = cx.entity();
        div()
            .id("goto-panel")
            .key_context(if self.mode == GotoMode::TextSearch {
                "Popup Goto TextSearchPopup"
            } else {
                "Popup Goto"
            })
            .on_action(cx.listener(|this, _: &crate::list::OpenInTab, _, cx| {
                if this.mode == GotoMode::TextSearch {
                    cx.emit(GotoEvent::ShowSearch);
                } else {
                    cx.propagate();
                }
            }))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::debug_selected))
            .on_action(cx.listener(Self::popup_tab))
            .on_action(cx.listener(Self::popup_back_tab))
            .on_action(cx.listener(|_, _: &PopupCancel, _, cx| cx.emit(GotoEvent::Cancel)))
            .capture_action(cx.listener(Self::location_delete))
            .capture_action(cx.listener(Self::location_backspace))
            .on_mouse_down_out(move |_, _, cx| {
                close.update(cx, |_, cx| cx.emit(GotoEvent::Cancel));
            })
    }

    fn search_tab_button(
        &self,
        button: gpui::Stateful<gpui::Div>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let entity = cx.entity();
        crate::focus_cycle::stop(
            button
                .cursor_pointer()
                .map(|button| match hint_for(cx, "open-in-tab") {
                    Some(hint) => button.tooltip(Tooltip::with_detail("Open in Search", hint)),
                    None => button.tooltip(Tooltip::text("Open in Search")),
                })
                .on_click(cx.listener(|_, _, _, cx| cx.emit(GotoEvent::ShowSearch))),
            &self.stops[STOP_WINDOW],
            move |_, cx| entity.update(cx, |_, cx| cx.emit(GotoEvent::ShowSearch)),
        )
    }

    fn render_tabs(
        &self,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let current = self.mode.tab();
        let preview_hint = hint_for(cx, "toggle-goto-preview");
        let toggle = entity.clone();
        let press_toggle = entity.clone();
        let toggle_focused = self.stops[STOP_TOGGLE].is_focused(window);
        let window_focused = self.stops[STOP_WINDOW].is_focused(window);
        div()
            .pt(px(m.goto_tab_top - 1.))
            .px(px(m.goto_tab_top - 1.))
            .h(px(m.goto_tab_top - 1. + m.goto_tab_height))
            .flex_shrink_0()
            .flex()
            .items_center()
            .children(Tab::ALL.into_iter().enumerate().map(|(ix, tab)| {
                let selected = tab == current;
                let entity = entity.clone();
                div()
                    .id(ElementId::NamedInteger("goto-tab".into(), ix as u64))
                    .h(px(m.goto_tab_height))
                    .px(px(m.goto_tab_pad_x))
                    .mr(px(m.goto_tab_gap))
                    .flex()
                    .items_center()
                    .rounded(px(m.panel_tab_radius))
                    .border(px(m.editor_tab_border))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .map(|d| {
                        if selected {
                            d.bg(theme.tab_bg_selected_focused)
                                .border_color(theme.tab_border_selected_focused)
                                .text_color(theme.tab_text_selected)
                        } else {
                            d.border_color(gpui::transparent_black())
                                .text_color(theme.tab_text)
                                .hover(|s| s.bg(theme.tab_bg_hovered))
                        }
                    })
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |this, cx| {
                            this.set_mode(tab.mode(), cx);
                            this.focus_handle(cx).focus(window, cx);
                        })
                    })
                    .child(crate::tool_tab::panel_label(
                        tab.label().into(),
                        selected,
                        theme,
                        m,
                        window,
                    ))
            }))
            .child(div().flex_1())
            .child(crate::focus_cycle::ring(
                crate::focus_cycle::stop(
                    div()
                        .id("goto-preview-toggle")
                        .size(px(m.goto_icon_button))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(m.button_radius))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.ghost_hovered))
                        .map(|d| match preview_hint {
                            Some(h) => d.tooltip(Tooltip::with_detail("Toggle Preview", h)),
                            None => d.tooltip(Tooltip::text("Toggle Preview")),
                        })
                        .on_click(move |_, _, cx| {
                            toggle.update(cx, |this, cx| this.toggle_preview(cx))
                        })
                        .child(icon(
                            "weep/panel-bottom",
                            m.icon_size,
                            if self.sources.preview_hidden {
                                theme.icon_secondary
                            } else {
                                theme.icon_primary
                            },
                        )),
                    &self.stops[STOP_TOGGLE],
                    move |_, cx| press_toggle.update(cx, |this, cx| this.toggle_preview(cx)),
                ),
                toggle_focused,
                m.button_radius,
                theme,
                m,
            ))
            .child(crate::focus_cycle::ring(
                div()
                    .id("goto-open-window")
                    .size(px(m.goto_icon_button))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .map(|button| {
                        if self.mode == GotoMode::TextSearch {
                            self.search_tab_button(
                                button.hover(|s| s.bg(theme.ghost_hovered)).child(icon(
                                    "weep/open-in-panel",
                                    m.icon_size,
                                    theme.icon_primary,
                                )),
                                cx,
                            )
                        } else {
                            crate::focus_cycle::stop(
                                button
                                    .tooltip(Tooltip::text("Open in Window (not yet)"))
                                    .child(icon(
                                        "expui/general/layout",
                                        m.icon_size,
                                        theme.icon_secondary,
                                    )),
                                &self.stops[STOP_WINDOW],
                                |_, _| {},
                            )
                        }
                    }),
                window_focused,
                m.button_radius,
                theme,
                m,
            ))
    }

    fn render_filters(
        &self,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let current = self.mode.filter();
        div()
            .mt(px(m.goto_chip_top_gap + m.focus_outline))
            .px(px(m.goto_pad - 1.))
            .h(px(m.goto_chip_height))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(m.goto_chip_gap))
            .children(Filter::ALL.into_iter().enumerate().map(|(ix, filter)| {
                let on = current == Some(filter);
                let entity = entity.clone();
                let press = entity.clone();
                let handle = &self.stops[ix];
                let chip = button(
                    ElementId::NamedInteger("goto-filter".into(), ix as u64),
                    filter.label().into(),
                    if on {
                        ButtonKind::Primary
                    } else {
                        ButtonKind::Secondary
                    },
                    handle.is_focused(window),
                    theme,
                    m,
                );
                crate::focus_cycle::stop(chip, handle, move |window, cx| {
                    press.update(cx, |this, cx| this.press_filter(filter, window, cx))
                })
                .on_click(move |_, window, cx| {
                    entity.update(cx, |this, cx| {
                        // The chip that is on turns off: back to everything.
                        let mode = if on {
                            GotoMode::Everything
                        } else {
                            filter.mode()
                        };
                        this.set_mode(mode, cx);
                        this.focus_handle(cx).focus(window, cx);
                    })
                })
            }))
    }

    fn render_field(
        &self,
        focused: bool,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let text_search = self.mode == GotoMode::TextSearch;
        let entity = cx.entity();
        let toggle = |id, glyph, hint, on, which| {
            let entity = entity.clone();
            search_toggle(id, glyph, hint, on, false, theme, m).on_click(move |_, _, cx| {
                entity.update(cx, |this, cx| this.toggle_search_option(which, cx))
            })
        };
        div()
            .mt(px(m.goto_tab_field_gap))
            .px(px(m.goto_pad - 1.))
            .flex_shrink_0()
            .flex()
            .child(
                frame(focused, window, theme, m)
                    .child(div().flex_1().min_w_0().h_full().child(self.input.clone()))
                    .when(text_search, |d| {
                        let s = &self.search;
                        let buttons = m
                            .query_buttons(m.search_field_height, m.search_border(focused, window));
                        d.pr(px(0.)).child(buttons.row([
                            toggle(
                                "goto-case",
                                "weep/match-case",
                                "Match Case",
                                s.case_sensitive,
                                0,
                            ),
                            toggle(
                                "goto-word",
                                "weep/whole-word",
                                "Match Words",
                                s.whole_word,
                                1,
                            ),
                            toggle("goto-regex", "weep/regex", "Use Regex", s.regex, 2),
                            toggle(
                                "goto-replace-toggle",
                                "weep/replace-text",
                                "Replace",
                                s.replace_mode,
                                3,
                            ),
                        ]))
                    }),
            )
    }

    fn replace_button(
        &self,
        all: bool,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let results = &self.search.run.results;
        let (id, label, index, enabled) = if all {
            (
                "goto-replace-all",
                "Replace All",
                STOP_ALL,
                results.can_replace_all(),
            )
        } else {
            ("goto-replace-one", "Replace", STOP_ONE, !results.is_empty())
        };
        let handle = &self.stops[index];
        let focused = handle.is_focused(window);
        let button = if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            let short = if all { "All" } else { label };
            if !enabled {
                return skin::disabled_button(id, short, theme, cell);
            }
            crate::focus_cycle::tui_fill(
                skin::button(id, short, false, theme, cell),
                focused,
                theme,
            )
        } else {
            if !enabled {
                return crate::dialog::disabled_button(id, label.into(), theme, m)
                    .px(px(m.search_replace_all_pad_x));
            }
            button(id, label.into(), ButtonKind::Secondary, focused, theme, m)
                .px(px(m.search_replace_all_pad_x))
        };
        let entity = cx.entity();
        let press = move |window: &mut Window, cx: &mut App| {
            entity.update(cx, |this, cx| {
                if all {
                    this.search
                        .replace
                        .read(cx)
                        .focus_handle(cx)
                        .focus(window, cx);
                    this.replace_all(cx);
                } else {
                    this.replace_one(cx);
                }
            });
        };
        let click = press.clone();
        crate::focus_cycle::stop(
            button.on_click(move |_, window, cx| click(window, cx)),
            handle,
            press,
        )
    }

    fn render_replace_buttons(
        &self,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> gpui::Div {
        div()
            .h(px(m.button_height))
            .flex_shrink_0()
            .flex()
            .gap(px(m.goto_button_gap))
            .child(self.replace_button(false, window, theme, m, cx))
            .child(self.replace_button(true, window, theme, m, cx))
    }

    fn render_search_fields(
        &self,
        inline: bool,
        window: &Window,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut out: Vec<gpui::AnyElement> = Vec::new();
        let s = &self.search;
        if s.replace_mode {
            let focused = s.replace.read(cx).is_focused(window);
            out.push(
                div()
                    .mt(px(m.goto_chip_top_gap + m.focus_outline))
                    .px(px(m.goto_pad - 1.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(m.goto_button_gap))
                    .child(
                        frame(focused, window, theme, m)
                            .child(div().flex_1().min_w_0().h_full().child(s.replace.clone())),
                    )
                    .when(inline, |d| {
                        d.child(self.render_replace_buttons(window, theme, m, cx))
                    })
                    .into_any_element(),
            );
        }
        let folder_focused = s.folder.read(cx).is_focused(window);
        let mask_focused = s.mask.read(cx).is_focused(window);
        let gap = if s.replace_mode {
            m.goto_block_gap
        } else {
            m.goto_chip_top_gap + m.focus_outline
        };
        out.push(
            div()
                .mt(px(gap))
                .px(px(m.goto_pad - 1.))
                .flex_shrink_0()
                .flex()
                .gap(px(m.goto_block_gap))
                .child(
                    frame(folder_focused, window, theme, m)
                        .child(div().flex_1().min_w_0().h_full().child(s.folder.clone()))
                        .child(folder_button(&self.sources.root, &s.folder, theme, m)),
                )
                .child(
                    frame(mask_focused, window, theme, m)
                        .flex_none()
                        .w(px(m.search_mask_width))
                        .max_w(gpui::relative(0.5))
                        .child(mask_field(&s.mask)),
                )
                .into_any_element(),
        );
        if self.search_idle(cx) || self.search_nothing(cx) {
            return out;
        }
        out.push(
            div()
                .h(px(m.search_count_row))
                .pt(px(m.search_count_row - m.goto_row_height))
                .overflow_hidden()
                .px(px(m.goto_pad - 1. + m.popup_row_pad_x))
                .flex_shrink_0()
                .flex()
                .items_center()
                .text_size(px(m.search_count_size))
                .text_color(if s.run.error.is_some() {
                    theme.text_dangerous
                } else {
                    theme.text_secondary
                })
                .whitespace_nowrap()
                .child(self.count_text(cx))
                .when_some(s.report.as_ref(), |row, report| {
                    row.gap(px(m.goto_pad))
                        .child(report.label(theme).flex_1().text_right())
                })
                .when(s.run.results.truncated(), |row| {
                    row.gap(px(m.goto_pad)).child(
                        div()
                            .id("goto-show-search")
                            .text_color(theme.link)
                            .cursor_pointer()
                            .hover(|style| style.underline())
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(GotoEvent::ShowSearch)))
                            .child("Show in Search"),
                    )
                })
                .into_any_element(),
        );
        out
    }

    fn search_idle(&self, cx: &App) -> bool {
        self.mode == GotoMode::TextSearch
            && self.search.run.results.is_empty()
            && self.input.read(cx).is_empty()
    }

    /// Keep the list's space while typing so the popup does not collapse
    /// and expand between keys. The old matches have already been cleared.
    fn search_nothing(&self, cx: &App) -> bool {
        self.mode == GotoMode::TextSearch
            && self.search.run.results.is_empty()
            && !self.search.run.searching()
            && self.search.run.error.is_none()
            && !self.input.read(cx).is_empty()
    }

    /// The link under "Nothing found" when a filter is set.
    fn widen(&self, cx: &App) -> Option<weep_search::Widen> {
        weep_search::Widen::of(
            self.search.folder.read(cx).text(),
            self.search.mask.read(cx).text(),
        )
    }

    /// The link's click: the filters it names emptied, the search run again.
    fn widen_search(&mut self, widen: weep_search::Widen, cx: &mut Context<Self>) {
        let (folder, mask) = widen.clears();
        if folder {
            self.search
                .folder
                .update(cx, |f, cx| f.set_text_at_end("", cx));
        }
        if mask {
            self.search
                .mask
                .update(cx, |f, cx| f.set_text_at_end("", cx));
        }
        self.search(false, cx);
    }

    fn list_top(&self, m: &Metrics, idle: bool) -> f32 {
        let mut y =
            m.goto_tab_top - 1. + m.goto_tab_height + m.goto_tab_field_gap + m.goto_field_height;
        match self.mode {
            GotoMode::Everything
            | GotoMode::Files
            | GotoMode::Symbols
            | GotoMode::SymbolsInFile
            | GotoMode::RecentLocations => {
                y += m.goto_chip_top_gap + m.focus_outline + m.goto_chip_height + m.goto_block_gap;
            }
            GotoMode::TextSearch => {
                if self.search.replace_mode {
                    y += m.goto_chip_top_gap
                        + m.focus_outline
                        + m.goto_field_height
                        + m.goto_block_gap;
                } else {
                    y += m.goto_chip_top_gap + m.focus_outline;
                }
                y += m.goto_field_height + if idle { 0. } else { m.search_count_row };
            }
            // A list led by a header ("Active" in Tools) starts 6 under the
            // ring, as the filter buttons do; a bare list 10 (M10 pass).
            GotoMode::Tools => {
                y += m.goto_chip_top_gap + m.focus_outline;
            }
            GotoMode::Actions | GotoMode::Workspaces | GotoMode::Snippets | GotoMode::Git => {
                y += m.goto_list_field_gap + m.focus_outline;
            }
        }
        y
    }

    fn rows_height(&self, m: &Metrics) -> f32 {
        self.rows
            .iter()
            .map(|r| match r {
                Row::Header(_) => m.goto_header_height,
                Row::Separator => m.goto_separator_above - 2. + 1. + m.goto_separator_below,
                Row::Item(_) => m.goto_row_pitch,
                Row::Code(_) => m.goto_code_row_pitch,
            })
            .sum()
    }
}

/// Keep a full result row and enough room for at least two lines of code
/// above the breadcrumb. The preview preference survives a resize.
fn split_results(m: &Metrics, available: f32, line_height: f32, preview: bool) -> (f32, f32) {
    let room = (available - m.goto_block_gap).max(0.);
    let height = room * GOTO_PREVIEW_SHARE;
    if preview
        && height >= m.goto_preview_footer + 2. * line_height
        && room - height >= m.goto_row_pitch
    {
        (room - height, height)
    } else {
        (available.max(0.), 0.)
    }
}

impl Render for GotoPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_goto(window, cx);
        let viewport = window.viewport_size();
        let margin = px(m.island_margin);
        let width = px(m.goto_width).min(viewport.width - margin * 2.);
        let left = (viewport.width - width) / 2.;
        let idle = self.search_idle(cx);
        let nothing = self.search_nothing(cx);
        let list_top = self.list_top(&m, idle || nothing);
        let full = self.mode.full_height() && !idle && !nothing;
        let replace_buttons = full && self.mode == GotoMode::TextSearch && self.search.replace_mode;
        let controls = m.button_height + 2. * m.goto_buttons_pad;
        let min_rows = list_top + 2. * m.goto_row_pitch + 2.;
        let inline = replace_buttons && viewport.height - margin * 2. < px(min_rows + controls);
        let buttons = if replace_buttons && !inline {
            controls
        } else {
            0.
        };
        let min_height = min_rows + buttons;
        // Even when the tabs have to scroll away, leave the query and a
        // result together on screen.
        let fields = list_top - m.goto_tab_top - m.goto_tab_height;
        let edge =
            ((viewport.height - px(fields + m.goto_row_pitch + 2.)) / 2.).clamp(px(0.), margin);
        let top = (viewport.height - edge - px(min_height))
            .min(px(m.goto_top))
            .max(edge);
        let max_height = px(m.goto_max_height).min(viewport.height - top).max(px(0.));
        // A list as tall as its rows keeps one row for "Nothing found".
        let rows_height = match self.rows_height(&m) {
            0. if !idle => m.goto_row_pitch,
            rows => rows,
        };
        let height = if nothing {
            px(list_top + m.search_nothing_height + 2.).min(max_height)
        } else if full {
            max_height
        } else {
            let bottom = if idle {
                m.search_idle_bottom_pad
            } else {
                m.goto_bottom_pad
            };
            px(list_top + rows_height + bottom + 2.).min(max_height)
        };
        let wants_preview = full
            && !self.sources.preview_hidden
            && self.mode.has_preview()
            && !self.selected_is_kind()
            && self.preview.is_some();
        let available = (f32::from(height) - 2. - list_top - buttons).max(0.);
        let (list_height, preview_height) = if full {
            let pad = if wants_preview && !replace_buttons {
                m.goto_preview_bottom_pad
            } else {
                0.
            };
            let line = m
                .editor_text(&cx.global::<crate::settings::AppSettings>().settings)
                .1;
            split_results(
                &m,
                (available - pad).max(m.goto_row_pitch),
                line,
                wants_preview,
            )
        } else if nothing {
            let lines = if self.widen(cx).is_some() { 2. } else { 1. };
            (
                available.max(m.search_nothing_line * lines + m.search_nothing_drop),
                0.,
            )
        } else {
            (rows_height.min((available - m.goto_bottom_pad).max(0.)), 0.)
        };
        // Let the last row fade into the gap without moving the preview.
        let fade_space = if self.mode == GotoMode::TextSearch && preview_height > 0. {
            m.goto_block_gap / 2.
        } else {
            0.
        };
        let list_height = list_height + fade_space;
        let overflow = list_height > available;
        if overflow
            && (self.stops[STOP_TOGGLE].is_focused(window)
                || self.stops[STOP_WINDOW].is_focused(window))
        {
            self.popup_scroll.scroll_to_item(0);
        }
        let show_preview = preview_height > 0.;
        self.preview_shown = show_preview;
        self.page_rows = (list_height / m.goto_row_pitch).floor().max(2.) as usize - 1;
        let preview_focused = self.stops[STOP_PREVIEW].is_focused(window);
        let field_focused = self.input.read(cx).is_focused(window);
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .map(|(ix, row)| self.render_row(ix, row, &theme, &m, cx))
            .collect();
        let empty = self.rows.is_empty();
        let empty_text: SharedString = match self.mode {
            GotoMode::TextSearch => "".into(),
            // M12: the Git rows are still being read (WEEP's words).
            _ if self.git_reading(cx) => "Reading branches and commits…".into(),
            _ => "Nothing found".into(),
        };
        let nothing_lines: Vec<gpui::AnyElement> = if nothing {
            let line = || {
                div()
                    .h(px(m.search_nothing_line))
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
            };
            let status = match &self.search.report {
                Some(report) => line()
                    .w_full()
                    .child(report.label(&theme).w_full().text_center()),
                None => line()
                    .text_color(theme.text_tertiary)
                    .child("Nothing found"),
            };
            let mut lines = vec![status.into_any_element()];
            if let Some(widen) = self.widen(cx) {
                let click = cx.entity();
                lines.push(
                    line()
                        .id("goto-widen")
                        .text_color(theme.link)
                        .cursor_pointer()
                        .child(widen.label())
                        .on_click(move |_, _, cx| {
                            click.update(cx, |this, cx| this.widen_search(widen, cx))
                        })
                        .into_any_element(),
                );
            }
            lines
        } else {
            Vec::new()
        };
        let crumbs = if show_preview {
            self.breadcrumb(cx)
        } else {
            Vec::new()
        };
        let preview = self.preview.clone();
        let entity = cx.entity();
        deferred(
            self.body(cx)
                .occlude()
                .absolute()
                .left(left)
                .top(top)
                .w(width)
                .h(height)
                .flex()
                .flex_col()
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_goto_bg)
                .map(|d| theme.ui_text(d))
                .text_color(theme.popup_text)
                .overflow_hidden()
                .when(overflow, |d| {
                    d.overflow_y_scroll().track_scroll(&self.popup_scroll)
                })
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .map(|d| {
                    if let Some(title) = self.mode.title() {
                        d.child(
                            div()
                                .pt(px(m.goto_tab_top - 1.))
                                .px(px(m.goto_pad - 1. + m.goto_tab_pad_x))
                                .h(px(m.goto_tab_top - 1. + m.goto_tab_height))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_bright)
                                .child(title),
                        )
                    } else {
                        d.child(self.render_tabs(window, &theme, &m, cx))
                    }
                })
                .child(self.render_field(field_focused, window, &theme, &m, cx))
                .when(
                    self.mode.tab() == Tab::Goto && self.mode.title().is_none(),
                    |d| d.child(self.render_filters(window, &theme, &m, cx)),
                )
                .when(self.mode == GotoMode::RecentLocations, |d| {
                    d.child(self.render_location_chips(&theme, &m, cx))
                })
                .when(self.mode == GotoMode::TextSearch, |d| {
                    d.children(self.render_search_fields(inline, window, &theme, &m, cx))
                })
                .child(
                    div()
                        .mt(px(match self.mode {
                            GotoMode::TextSearch => 0.,
                            GotoMode::Tools => m.goto_chip_top_gap + m.focus_outline,
                            GotoMode::Actions
                            | GotoMode::Workspaces
                            | GotoMode::Snippets
                            | GotoMode::Git => m.goto_list_field_gap + m.focus_outline,
                            _ => m.goto_block_gap,
                        }))
                        .px(px(m.goto_pad - 1.))
                        .h(px(list_height))
                        .flex_shrink_0()
                        .map(|d| {
                            if nothing {
                                d.pt(px(m.search_nothing_drop))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .children(nothing_lines)
                            } else if empty {
                                d.flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(theme.text_secondary)
                                    .child(empty_text)
                            } else {
                                d.relative()
                                    .child(
                                        div()
                                            .id("goto-list")
                                            .size_full()
                                            .overflow_y_scroll()
                                            .track_scroll(&self.scroll)
                                            .when(
                                                cfg!(windows) && self.mode == GotoMode::TextSearch,
                                                |d| d.line_height(theme.search_line_height(window)),
                                            )
                                            .flex()
                                            .flex_col()
                                            .children(rows),
                                    )
                                    .when(self.mode == GotoMode::TextSearch, |d| {
                                        d.child(search_fades(
                                            &self.scroll,
                                            &theme,
                                            &m,
                                            self.selected,
                                        ))
                                    })
                                    .child(popup_scrollbar(
                                        "goto-scrollbar",
                                        &self.scroll,
                                        &theme,
                                        &m,
                                    ))
                            }
                        }),
                )
                .when(show_preview, |d| {
                    let open = entity.clone();
                    let frame = crate::focus_cycle::stop(
                        div()
                            .mt(px(m.goto_block_gap - fade_space))
                            .mx(px(m.goto_pad - 1.))
                            .h(px(preview_height))
                            .flex_shrink_0()
                            .relative()
                            .flex()
                            .flex_col()
                            .rounded(px(m.goto_preview_radius))
                            .bg(theme.island_background),
                        &self.stops[STOP_PREVIEW],
                        // Enter on the preview opened the item and closed
                        // Goto in the probe (§ Surprises, 4).
                        move |_, cx| open.update(cx, |this, cx| this.open_selected(false, cx)),
                    );
                    // Its ring, and the badge the probe saw on it.
                    let frame = crate::focus_cycle::ring(
                        frame,
                        preview_focused,
                        m.goto_preview_radius,
                        &theme,
                        &m,
                    )
                    .when(preview_focused, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(m.goto_pad))
                                .right(px(m.goto_pad))
                                .px(px(m.popup_row_pad_x))
                                .rounded(px(m.button_radius))
                                .border_1()
                                .border_color(theme.popup_border)
                                .bg(theme.popup_bg)
                                .text_color(theme.text_secondary)
                                .whitespace_nowrap()
                                .child("Press Enter to focus Editor"),
                        )
                    });
                    d.child(
                        frame.child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .rounded(px(m.goto_preview_radius))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .relative()
                                        .children(preview.clone().map(|(_, editor)| editor))
                                        // The field keeps the keyboard: clicks on the preview go
                                        // nowhere but to its scroll bar, the wheel scrolls it.
                                        .child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .block_mouse_except_scroll()
                                                .on_mouse_down(
                                                    gpui::MouseButton::Left,
                                                    move |event, _, cx| {
                                                        if let Some((_, editor)) = &preview {
                                                            editor.update(cx, |e, cx| {
                                                                e.press_bar(event, cx);
                                                            });
                                                        }
                                                    },
                                                ),
                                        ),
                                )
                                .when(!crumbs.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .h(px(m.goto_preview_footer))
                                            .px(px(m.goto_pad + m.focus_outline * 2.))
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .text_color(theme.text_secondary)
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .children(crumbs.into_iter().enumerate().flat_map(
                                                |(i, c)| {
                                                    let mut parts = Vec::new();
                                                    if i > 0 {
                                                        parts.push(
                                                            div()
                                                                .px(px(7. * m.zoom))
                                                                .text_color(theme.text_tertiary)
                                                                .child("/"),
                                                        );
                                                    }
                                                    parts.push(div().child(c));
                                                    parts
                                                },
                                            )),
                                    )
                                }),
                        ),
                    )
                })
                .when(replace_buttons && !inline, |d| {
                    d.child(
                        self.render_replace_buttons(window, &theme, &m, cx)
                            .mt(px(m.goto_buttons_pad))
                            .px(px(m.goto_pad - 1.))
                            .justify_end(),
                    )
                }),
        )
        .into_any_element()
    }
}

// ---- the tui skin ------------------------------------------------------------------

fn tui_tab_cols() -> usize {
    Tab::ALL
        .iter()
        .map(|tab| Cell::text_cols(tab.label()) + 2)
        .sum::<usize>()
        + Tab::ALL.len()
        - 1
}

impl GotoPanel {
    fn tui_glyph(item: &GotoItem, theme: &Theme) -> Option<(&'static str, gpui::Hsla)> {
        match &item.target {
            GotoTarget::File(_) => Some(skin::file_glyph(&item.title, theme)),
            // A match has no icon; a recent location (M12) its file's.
            GotoTarget::TextMatch { .. } => item.icon.map(|p| icon_glyph(p, theme)),
            GotoTarget::Workspace(_) => Some(("□", theme.text_secondary)),
            t => Self::kind_glyph(t, theme).or_else(|| item.icon.map(|p| icon_glyph(p, theme))),
        }
    }

    /// The tabs set into the top edge: ` Goto ` and the rest with a cell of
    /// frame line between them, the active one filled.
    fn render_tui_tabs(
        &self,
        room: usize,
        theme: &Theme,
        cell: Cell,
        cx: &Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let bg = theme.popup_goto_bg;
        if let Some(title) = self.mode.title() {
            return vec![skin::title(title, theme.text_primary)];
        }
        let current = self.mode.tab();
        let mut out = Vec::new();
        let compact = room < tui_tab_cols();
        let single = room < tui_tab_cols() - 2 * Tab::ALL.len();
        for (ix, tab) in Tab::ALL.into_iter().enumerate() {
            if single && tab != current {
                continue;
            }
            if !out.is_empty() {
                out.push(div().w(cell.cols(1)).flex_shrink_0().into_any_element());
            }
            let on = tab == current;
            let entity = cx.entity();
            let text = if compact && !single {
                tab.label().to_string()
            } else {
                format!(" {} ", tab.label())
            };
            out.push(
                div()
                    .id(ElementId::NamedInteger("goto-tab".into(), ix as u64))
                    .flex_shrink_0()
                    .w(cell.cols(Cell::text_cols(&text)))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(skin::over_line(theme.tab_bg_selected_focused, bg))
                                .text_color(theme.tab_text_selected)
                                .font_weight(FontWeight::BOLD)
                        } else {
                            d.bg(bg)
                                .text_color(theme.tab_text)
                                .hover(|s| s.bg(theme.tab_bg_hovered))
                        }
                    })
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |this, cx| {
                            this.set_mode(tab.mode(), cx);
                            this.focus_handle(cx).focus(window, cx);
                        })
                    })
                    .child(SharedString::from(text))
                    .into_any_element(),
            );
        }
        out
    }

    /// The scope chips: ` Files  Symbols  Symbols in File `, the active one filled.
    fn render_tui_filters(&self, theme: &Theme, cell: Cell, cx: &Context<Self>) -> gpui::Div {
        let current = self.mode.filter();
        div()
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .pl(cell.cols(1))
            .children(
                Filter::ALL
                    .into_iter()
                    .enumerate()
                    .flat_map(|(ix, filter)| {
                        let on = current == Some(filter);
                        let entity = cx.entity();
                        let text = format!(" {} ", filter.label());
                        [
                            div()
                                .id(ElementId::NamedInteger("goto-filter".into(), ix as u64))
                                .flex_shrink_0()
                                .w(cell.cols(Cell::text_cols(&text)))
                                .whitespace_nowrap()
                                .cursor_pointer()
                                .map(|d| {
                                    if on {
                                        d.bg(theme.toggle_on_bg).text_color(theme.toggle_on_text)
                                    } else {
                                        d.text_color(theme.text_secondary)
                                            .hover(|s| s.bg(theme.list_bg_hovered))
                                    }
                                })
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |this, cx| {
                                        let mode = if on {
                                            GotoMode::Everything
                                        } else {
                                            filter.mode()
                                        };
                                        this.set_mode(mode, cx);
                                        this.focus_handle(cx).focus(window, cx);
                                    })
                                })
                                .child(SharedString::from(text))
                                .into_any_element(),
                            div().w(cell.cols(1)).flex_shrink_0().into_any_element(),
                        ]
                    }),
            )
    }

    /// The rows above the list, inside the frame: the query, the scope
    /// chips (Goto) or the replace and scope fields (Text Search).
    fn render_tui_head(
        &self,
        window: &Window,
        theme: &Theme,
        cell: Cell,
        cx: &Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        use crate::list_popup::{tui_gap, tui_input_row, tui_toggle};
        let mut out = Vec::new();
        let entity = cx.entity();
        let s = &self.search;
        let mut trailing = Vec::new();
        if self.mode == GotoMode::TextSearch {
            let options = [
                ("Aa", s.case_sensitive, 0usize),
                ("W", s.whole_word, 1),
                (".*", s.regex, 2),
                ("↪", s.replace_mode, 3),
            ];
            for (label, on, which) in options {
                let entity = entity.clone();
                trailing.push(tui_gap(cell, 1));
                trailing.push(
                    tui_toggle(
                        ElementId::NamedInteger("goto-option".into(), which as u64),
                        label,
                        on,
                        theme,
                        cell,
                    )
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| this.toggle_search_option(which, cx))
                    })
                    .into_any_element(),
                );
            }
            trailing.push(tui_gap(cell, 1));
        }
        out.push(
            tui_input_row(
                "›",
                self.input.read(cx).is_focused(window),
                self.input.clone(),
                trailing,
                theme,
                cell,
            )
            .into_any_element(),
        );
        if self.mode.tab() == Tab::Goto && self.mode.title().is_none() {
            out.push(self.render_tui_filters(theme, cell, cx).into_any_element());
        }
        if self.mode == GotoMode::RecentLocations {
            out.push(
                self.render_tui_location_chips(theme, cell, cx)
                    .into_any_element(),
            );
        }
        if self.mode == GotoMode::TextSearch {
            if s.replace_mode {
                let m = cx.global::<Metrics>();
                out.push(
                    tui_input_row(
                        "↪",
                        s.replace.read(cx).is_focused(window),
                        s.replace.clone(),
                        vec![
                            tui_gap(cell, 1),
                            self.replace_button(false, window, theme, m, cx)
                                .into_any_element(),
                            tui_gap(cell, 1),
                            self.replace_button(true, window, theme, m, cx)
                                .into_any_element(),
                        ],
                        theme,
                        cell,
                    )
                    .into_any_element(),
                );
            }
            let label = |text: &'static str| {
                div()
                    .flex_shrink_0()
                    .w(cell.cols(Cell::text_cols(text)))
                    .bg(theme.popup_goto_bg)
                    .text_color(theme.text_tertiary)
                    .child(text)
                    .into_any_element()
            };
            let scope_focused =
                s.folder.read(cx).is_focused(window) || s.mask.read(cx).is_focused(window);
            out.push(
                tui_input_row(
                    // The toolbar's painted lens: the font has no `⌕` (rule 3).
                    crate::toolbar::paint_search(
                        cell,
                        if scope_focused {
                            theme.input_focus_border
                        } else {
                            theme.text_tertiary
                        },
                    ),
                    scope_focused,
                    s.folder.clone(),
                    vec![
                        label(" mask "),
                        div()
                            .w(cell.cols(16))
                            .flex_shrink_0()
                            .h_full()
                            .child(s.mask.clone())
                            .into_any_element(),
                    ],
                    theme,
                    cell,
                )
                .into_any_element(),
            );
        }
        out
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        use crate::list_popup::{tui_heading, tui_max_rows, tui_top};
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let bg = theme.popup_goto_bg;
        let idle = self.search_idle(cx);
        let nothing = self.search_nothing(cx);
        let full = self.mode.full_height() && !idle && !nothing;
        let show_preview = full
            && !self.sources.preview_hidden
            && self.mode.has_preview()
            && !self.selected_is_kind();
        let all_cols = Cell::fit(window.viewport_size().width, cell.w);
        let share = if show_preview { 0.8 } else { 0.6 };
        let cols = ((all_cols as f32 * share).round() as usize)
            .max(48)
            .min(all_cols.saturating_sub(2))
            .max(12);
        // The rows to list: separators go (the next heading is a rule), and
        // a heading at the top is set into the frame's rule instead.
        let mut shown: Vec<usize> = (0..self.rows.len())
            .filter(|ix| !matches!(self.rows[*ix], Row::Separator))
            .collect();
        let mut rule_title: Option<SharedString> = None;
        if let Some(Row::Header(text)) = shown.first().map(|ix| &self.rows[*ix]) {
            rule_title = Some(text.clone());
            shown.remove(0);
        }
        if self.mode == GotoMode::TextSearch {
            if let Some(report) = &self.search.report {
                rule_title = Some(report.text.clone());
            } else if !nothing {
                let count = self.count_text(cx);
                rule_title = (!count.is_empty()).then_some(count);
            }
        }
        // Nothing found: its line, and the link's when a filter is set.
        let widen = if nothing { self.widen(cx) } else { None };
        let head = self.render_tui_head(window, &theme, cell, cx);
        let head_rows = head.len();
        let screen = Cell::fit(window.viewport_size().height, cell.h);
        let empty_rows = 1 + usize::from(widen.is_some());
        let min_rows = head_rows + 3 + empty_rows;
        let max_rows = tui_max_rows(cell, &m, window).max(min_rows.min(screen));
        let room = max_rows.saturating_sub(head_rows + 3).max(1);
        let list_rows = if idle {
            0
        } else if nothing {
            if empty_rows > room && rule_title.is_none() {
                rule_title = Some("Nothing found".into());
            }
            empty_rows.min(room)
        } else if full {
            room
        } else {
            shown.len().clamp(1, room)
        };
        self.page_rows = list_rows.saturating_sub(1).max(1);
        let rule_row = 1 + head_rows;
        let rows = if idle {
            head_rows + 2
        } else {
            rule_row + 1 + list_rows + 1
        };
        let split = (cols - 3) * 2 / 5;
        let show_preview = show_preview && self.preview.is_some() && split >= 20 && list_rows >= 2;
        self.preview_shown = show_preview;
        let list_cols = if show_preview { split } else { cols - 2 };
        let vcol = 1 + list_cols;
        let preview_cols = cols.saturating_sub(vcol + 2);
        let selected_pos = shown
            .iter()
            .position(|ix| *ix == self.selected)
            .unwrap_or(0);
        // M12: a recent location's code comes into view with its row.
        let follow = match self.mode {
            GotoMode::RecentLocations => {
                let end = self.location_end(self.selected);
                let end_pos = shown
                    .iter()
                    .position(|ix| *ix == end)
                    .unwrap_or(selected_pos);
                if end_pos >= self.tui_scroll.top + list_rows && selected_pos >= self.tui_scroll.top
                {
                    end_pos
                } else {
                    selected_pos
                }
            }
            _ => selected_pos,
        };
        self.tui_scroll.follow(follow, shown.len(), list_rows);
        let top = self.tui_scroll.top;
        let total = shown.len();
        let entity = cx.entity();
        let list: Vec<gpui::AnyElement> = shown
            .iter()
            .skip(top)
            .take(list_rows)
            .map(|&ix| match &self.rows[ix] {
                Row::Header(text) => tui_heading(text.clone(), list_cols, bg, &theme, cell, m),
                Row::Separator => div().into_any_element(),
                Row::Code(code) => self.render_tui_code_row(ix, code, list_cols, &theme, cell, cx),
                Row::Item(item) => {
                    let outline = self.mode == GotoMode::SymbolsInFile;
                    let mut row = TuiRow::text(item.title.clone());
                    row.glyph = Self::tui_glyph(item, &theme);
                    row.highlights = item.highlights.clone();
                    row.search = self.mode == GotoMode::TextSearch;
                    row.detail = item.detail.clone();
                    row.right = item.right.clone();
                    row.right_tail = item.right_tail.clone();
                    row.dim = item.disabled;
                    row.indent = if outline { item.depth * 2 } else { 0 };
                    let click = entity.clone();
                    tui_row(
                        ElementId::NamedInteger("goto-row".into(), ix as u64),
                        row,
                        list_cols,
                        ix == self.selected,
                        cell,
                        &theme,
                    )
                    .on_click(move |event, _, cx| {
                        let shift = event.modifiers().shift;
                        let clicks = event.click_count();
                        click.update(cx, |this, cx| this.click(ix, clicks, shift, cx))
                    })
                    .into_any_element()
                }
            })
            .collect();
        let empty = list.is_empty();
        let list_area = div()
            .id("goto-list")
            .w(cell.cols(list_cols))
            .h(cell.rows(list_rows))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(move |this, e, _, cx| {
                if this.tui_scroll.wheel(e, cell, total, list_rows) {
                    cx.notify();
                }
            }))
            .map(|d| {
                if nothing {
                    let click = entity.clone();
                    d.items_center()
                        .when(empty_rows <= room, |d| {
                            d.child(
                                div()
                                    .h(px(cell.h))
                                    .text_color(theme.text_tertiary)
                                    .child("Nothing found"),
                            )
                        })
                        .children(widen.map(|widen| {
                            div()
                                .id("goto-widen")
                                .h(px(cell.h))
                                .text_color(theme.link)
                                .cursor_pointer()
                                .child(widen.label())
                                .on_click(move |_, _, cx| {
                                    click.update(cx, |this, cx| this.widen_search(widen, cx))
                                })
                        }))
                } else if empty && self.mode != GotoMode::TextSearch {
                    d.items_center()
                        .justify_center()
                        .text_color(theme.text_tertiary)
                        .child(if self.git_reading(cx) {
                            "Reading branches and commits…"
                        } else {
                            "Nothing found"
                        })
                } else {
                    d.children(list)
                }
            });
        let preview = self.preview.clone().filter(|_| show_preview);
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .children(head)
            .when(!idle, |d| {
                d.child(div().h(px(cell.h)).flex_shrink_0()).child(
                    div().flex().child(list_area).when(show_preview, |d| {
                        d.child(div().w(cell.cols(1)).flex_shrink_0()).child(
                            div()
                                .relative()
                                .w(cell.cols(preview_cols))
                                .h(cell.rows(list_rows))
                                .flex_shrink_0()
                                .overflow_hidden()
                                .children(preview.map(|(_, editor)| editor))
                                // The field keeps the keyboard: clicks on the preview go
                                // nowhere, the wheel scrolls it.
                                .child(div().absolute().inset_0().block_mouse_except_scroll()),
                        )
                    }),
                )
            })
            .into_any_element();
        let frame_color = theme.border_focused;
        let vrule = show_preview.then(|| {
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    skin::paint_vrule(
                        window,
                        bounds.origin,
                        cell,
                        vcol,
                        rule_row,
                        rows - 1,
                        frame_color,
                        &m,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        });
        let mut tools = Vec::new();
        let mut tab_room = cols.saturating_sub(5);
        let text_search = self.mode == GotoMode::TextSearch;
        let search_label = " [Search] ";
        if text_search {
            tab_room = tab_room.saturating_sub(Cell::text_cols(search_label));
        }
        if self.mode.has_preview() {
            let toggle = entity.clone();
            let label = if self.sources.preview_hidden {
                "□"
            } else {
                "■"
            };
            let text = if tab_room >= tui_tab_cols() + Cell::text_cols(" ■ preview ") {
                format!(" {label} preview ")
            } else {
                format!(" {label} ")
            };
            tab_room = tab_room.saturating_sub(Cell::text_cols(&text));
            let handle = &self.stops[STOP_TOGGLE];
            let mark = crate::focus_cycle::stop(
                div()
                    .id("goto-preview-toggle")
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .text_color(theme.text_secondary)
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_preview(cx)))
                    .tooltip(Tooltip::text("Toggle Preview"))
                    .child(SharedString::from(text)),
                handle,
                move |_, cx| toggle.update(cx, |this, cx| this.toggle_preview(cx)),
            );
            tools.push(
                crate::focus_cycle::tui_fill(mark, handle.is_focused(window), &theme)
                    .into_any_element(),
            );
        }
        if text_search {
            let mark = self.search_tab_button(
                div()
                    .id("goto-open-search")
                    .whitespace_nowrap()
                    .text_color(theme.link)
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .child(search_label),
                cx,
            );
            tools.push(
                crate::focus_cycle::tui_fill(
                    mark,
                    self.stops[STOP_WINDOW].is_focused(window),
                    &theme,
                )
                .into_any_element(),
            );
        }
        let crumbs = if show_preview {
            self.breadcrumb(cx)
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join("/")
        } else {
            String::new()
        };
        let hint_cols = if show_preview {
            vcol.saturating_sub(3)
        } else {
            cols.saturating_sub(4)
        };
        let hints: &[(&str, &str)] = match self.mode {
            GotoMode::TextSearch if idle => &[("⏎", "search"), ("⇥", "next tab"), ("esc", "close")],
            GotoMode::Workspaces => &[("⏎", "open"), ("esc", "close")],
            GotoMode::Snippets => &[("⏎", "insert"), ("esc", "close")],
            GotoMode::Git => &[("⏎", "open"), ("esc", "close")],
            GotoMode::RecentLocations => &[("⏎", "open"), ("del", "remove"), ("esc", "close")],
            _ => &[("⏎", "open"), ("⇥", "next tab"), ("esc", "close")],
        };
        let tabs = self.render_tui_tabs(tab_room, &theme, cell, cx);
        let left = skin::centred_x(window.viewport_size().width, cols, cell);
        let boxed = skin::boxed(
            cell,
            cols,
            rows,
            Vec::new(),
            if idle { Vec::new() } else { vec![rule_row] },
            body,
            bg,
            frame_color,
            &theme,
            m,
        )
        .occlude()
        .children(vrule)
        .child(
            div()
                .absolute()
                .top_0()
                .left(cell.cols(2))
                .h(px(cell.h))
                .max_w(cell.cols(tab_room))
                .overflow_hidden()
                .flex()
                .children(tabs),
        )
        .when(!tools.is_empty(), |d| {
            d.child(skin::edge_strip_end(cell, 0, tools, bg))
        })
        .when_some(rule_title.filter(|_| !idle), |d, t| {
            d.child(skin::edge_strip(
                cell,
                rule_row,
                2,
                list_cols.saturating_sub(2),
                vec![skin::title(
                    skin::fit_text(&t, list_cols.saturating_sub(4)),
                    if self.search.run.error.is_some() {
                        theme.text_dangerous
                    } else if let Some(report) = &self.search.report {
                        report.color(&theme)
                    } else {
                        theme.text_tertiary
                    },
                )],
                bg,
            ))
        })
        .child(skin::edge_strip(
            cell,
            rows - 1,
            2,
            hint_cols,
            skin::hints(hints, &theme),
            bg,
        ))
        .when(!crumbs.is_empty(), |d| {
            d.child(skin::edge_strip_end(
                cell,
                rows - 1,
                vec![skin::title(
                    skin::fit_text(&crumbs, preview_cols.saturating_sub(4)),
                    theme.text_secondary,
                )],
                bg,
            ))
        })
        .when(!idle, |d| {
            d.child(tui_scrollbar(
                cell,
                if show_preview { vcol } else { cols - 1 },
                rule_row + 1,
                rows - 1,
                top,
                list_rows,
                total,
                &theme,
                m,
            ))
        });
        deferred(
            self.body(cx)
                .absolute()
                .left(left)
                .top(cell.rows(tui_top(cell, &m).min(screen.saturating_sub(rows))))
                .child(boxed),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recent_workspace_keeps_its_label_when_matching_its_path() {
        let row = crate::layout::Recent {
            name: "Season".into(),
            path: "~/garden/orchard".into(),
            root: "/home/u/garden/orchard".into(),
        };
        let title = GotoPanel::workspace_item(&row, "sea").unwrap();
        assert!(!title.highlights.is_empty());
        let path = GotoPanel::workspace_item(&row, "orchard").unwrap();
        assert_eq!(path.title, "Season");
        assert!(path.highlights.is_empty());
        assert!(matches!(path.target, GotoTarget::Workspace(root) if root==row.root));
        assert!(GotoPanel::workspace_item(&row, "rain").is_none());
    }

    #[test]
    fn find_actions_from_the_keymap_or_command_name() {
        for (query, id) in [
            ("open keymap", "open-keymap"),
            ("Open-Keymap", "open-keymap"),
            (
                "terminal/select-default-profile",
                "terminal/select-default-profile",
            ),
            ("find in path", "find-in-path"),
            ("select-default", "terminal/select-default-profile"),
            ("OPEN   SETTINGS", "open-settings"),
        ] {
            let item = ActionQuery::new(query).item(id, action_title(id)).unwrap();
            assert_eq!(item.detail.as_deref(), Some(id));
            assert!(item.highlights.is_empty());
        }
        let title = || "Restart Language Server".to_string();
        let pack = ActionQuery::new("tools/restart")
            .item("tools/restart", title())
            .unwrap();
        assert_eq!(pack.detail.as_deref(), Some("tools/restart"));
        assert!(ActionQuery::new("x")
            .item("extra/restart", title())
            .is_none());
        assert!(ActionQuery::new("-")
            .item("test-command", title())
            .is_none());
    }

    #[test]
    fn keymap_prefers_the_editor_and_preserves_a_title_match() {
        let items = ["edit-keymap-file", "open-keymap"]
            .into_iter()
            .map(|id| {
                ActionQuery::new("keymap")
                    .item(id, action_title(id))
                    .unwrap()
            })
            .collect();
        let items = GotoPanel::sorted_actions(items);
        assert_eq!(&*items[0].title, "Edit Keymap...");
        assert_eq!(items[0].detail, None);
        assert!(!items[0].highlights.is_empty());
        assert!(ActionQuery::new("edit keymap...")
            .item("open-keymap", action_title("open-keymap"))
            .is_some());
    }

    #[test]
    fn a_short_list_uses_the_space_instead_of_showing_only_the_breadcrumb() {
        for zoom in [0.8, 1., 1.35, 2.] {
            let m = Metrics::at(zoom);
            let line = m.editor_line_height;
            let fit = m.goto_block_gap + (m.goto_preview_footer + 2. * line) / GOTO_PREVIEW_SHARE;
            assert_eq!(split_results(&m, fit - 1., line, true), (fit - 1., 0.));
            let (rows, editor) = split_results(&m, fit + 1., line, true);
            assert!(rows >= m.goto_row_pitch && editor >= m.goto_preview_footer + 2. * line);
            assert_eq!(split_results(&m, fit + 1., line, false), (fit + 1., 0.));
            assert_eq!(split_results(&m, fit + 1., line * 2., true), (fit + 1., 0.));
        }
    }

    #[test]
    fn beside_a_preview_one_click_selects_and_two_go() {
        assert!(!click_goes(true, 1));
        assert!(click_goes(true, 2));
        assert!(click_goes(true, 3));
        assert!(click_goes(false, 1));
    }

    #[test]
    fn an_open_files_preview_is_at_its_caret_and_a_closed_ones_at_its_start() {
        let open = PathBuf::from("src/main.rs");
        let closed = PathBuf::from("src/lib.rs");
        let caret = weep_text::Point::new(5, 10);
        let carets = HashMap::from([(open.clone(), caret)]);
        assert_eq!(
            GotoTarget::File(open.clone()).preview_location(&carets),
            Some((open.as_path(), PreviewLocation::File(Some(caret))))
        );
        assert_eq!(
            GotoTarget::File(closed.clone()).preview_location(&carets),
            Some((closed.as_path(), PreviewLocation::File(None)))
        );
        // A symbol or a match shows its own place, whatever the caret.
        let symbol = GotoTarget::Symbol {
            path: open.clone(),
            range: 80..89,
        };
        assert_eq!(
            symbol.preview_location(&carets),
            Some((open.as_path(), PreviewLocation::Symbol(80..89)))
        );
        let hit = GotoTarget::TextMatch {
            path: open.clone(),
            row: 18,
            range: 4..9,
        };
        assert_eq!(
            hit.preview_location(&carets),
            Some((open.as_path(), PreviewLocation::TextMatch(18, 4..9)))
        );
    }

    #[test]
    fn the_preview_keeps_its_scroll_while_its_row_shows_the_same_place() {
        let a = PathBuf::from("a.rs");
        let b = PathBuf::from("b.rs");
        let start = PreviewLocation::File(None);
        let mut place = PreviewPlace::default();
        assert!(place.place(&a, &start));
        // The same file again (the row reselected): no move, the scroll stays.
        assert!(!place.place(&a, &start));
        // Another place in it, or another file, moves it.
        assert!(place.place(&a, &PreviewLocation::Symbol(3..5)));
        assert!(place.place(&b, &PreviewLocation::Symbol(3..5)));
        // A preview gone and back is placed afresh.
        place.clear();
        assert!(place.place(&b, &PreviewLocation::Symbol(3..5)));
    }

    #[test]
    fn a_pasted_file_position_survives_trailing_spaces() {
        for mode in [GotoMode::Everything, GotoMode::Files] {
            assert_eq!(
                mode.query_parts("  main.rs:21:5 "),
                ("main.rs", Some((21, 5)))
            );
        }
        assert_eq!(GotoMode::Actions.query_parts("go:12"), ("go:12", None));
    }

    #[test]
    fn a_chord_closes_its_own_list_and_switches_to_another() {
        // Batch 13: Go to Action's chord on the Actions tab closes the panel.
        assert_eq!(GotoMode::Actions.reopen(GotoMode::Actions), Reopen::Close);
        assert_eq!(GotoMode::Files.reopen(GotoMode::Files), Reopen::Close);
        // Estimate: another list's chord shows that list.
        assert_eq!(GotoMode::Actions.reopen(GotoMode::Files), Reopen::Switch);
        assert_eq!(GotoMode::Everything.reopen(GotoMode::Files), Reopen::Switch);
        assert_eq!(GotoMode::Tools.reopen(GotoMode::Actions), Reopen::Switch);
    }
}
