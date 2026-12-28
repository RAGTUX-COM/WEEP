//! The Search tool: `find-in-path` and `replace-in-path` in the panel, in
//! Fleet's form (M10, the search-forms lane; `docs/fleet-probe.md`, "M10
//! forms: search-forms"). One field, focused on opening, its placeholder
//! "Search (Alt+Up for history)" in the UI face, Aa · W · .* inside; a
//! chevron at its left opens a Replace field and "Replace All". Under it a
//! row with the counter ("8 results in 1 file") and a sliders button whose
//! menu holds "Filter: Scope, File Mask" (each adds its field: "In folder"
//! with a folder button, "File mask: *.*") and "Group By: Folder". The
//! results are a row per match under file rows with count badges; nothing
//! typed says "Type a search query to find text in files", nothing found
//! "Nothing found", centred in the space below. The panel tab's title
//! becomes the query (`workspace`). Fleet's stored query has `text`,
//! `caseSensitive`, `words`, `regex`, a `mask`, a `path`, a `limit` of 100
//! and a `searchMode` (its local storage); the engine is `weep-search`'s
//! `grep`, the tool's plain logic its `tool` module. The tool searches as
//! the query changes, on a background thread, with the open documents'
//! unsaved text in place of the disk's.

use crate::actions::{
    GoToNextHistoryItem, GoToPrevHistoryItem, NextOccurrence, PopupCancel, PopupDown, PopupUp,
    PrevOccurrence,
};
use crate::assets::{file_icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::settings::AppSettings;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    deferred, div, point, prelude::*, px, uniform_list, AnyElement, App, BoxShadow, Context, Div,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    PathPromptOptions, ScrollHandle, SharedString, Stateful, UniformListScrollHandle, Window,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use weep_search::{FileMatches, GrepOptions, GrepQuery, QueryHistory, ResultRow};

/// The panel starts at Fleet’s “1000+ results” (see `docs/fleet-probe.md`).
const FIRST_PAGE: usize = 1_000;

mod excerpt;
mod run;
mod tree;
pub(crate) use run::SearchRun;
pub(crate) use tree::Location;
use tree::Tree;

pub(crate) struct SearchSeed {
    pub text: String,
    pub options: GrepOptions,
    pub replacement: Option<String>,
    pub selected: Option<Location>,
}

/// Fleet's words (`search-tool-fleet-*`).
const PLACEHOLDER: &str = "Search (Alt+Up for history)";
const EMPTY_QUERY: &str = "Type a search query to find text in files";
const NOTHING_FOUND: &str = "Nothing found";

#[derive(Clone, Debug)]
pub enum SearchToolEvent {
    /// Open the file at the match: `range` is the byte range inside the line.
    OpenMatch {
        path: PathBuf,
        row: usize,
        range: Range<usize>,
        split: bool,
        /// Keep focus in Search while showing the match in the editor.
        preview: bool,
    },
    /// Replace every match of the current query in the listed files.
    ReplaceAll {
        query: GrepQuery,
        replacement: String,
        files: Arc<[FileMatches]>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggle {
    Case,
    Word,
    Regex,
    Context,
}

/// The sliders menu's check rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    Scope,
    Mask,
    Folder,
}

/// Snapshot the ropes on the UI thread. Only flatten documents the search reads.
pub type Overrides = Rc<dyn Fn(&mut App) -> HashMap<PathBuf, weep_text::Rope>>;

pub struct SearchTool {
    /// The stops besides the fields and the list (`focus_cycle.rs`): Aa,
    /// W, .*, Replace All, the options button.
    toggle_focus: [FocusHandle; 4],
    replace_all_focus: FocusHandle,
    sliders_focus: FocusHandle,
    more_focus: FocusHandle,
    root: PathBuf,
    query: Entity<TextInput>,
    replace: Entity<TextInput>,
    /// "In folder": the path scope (Filter: Scope).
    scope: Entity<TextInput>,
    /// "File mask: *.*" (Filter: File Mask).
    mask: Entity<TextInput>,
    replace_mode: bool,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    scope_on: bool,
    mask_on: bool,
    menu_open: bool,
    history: QueryHistory,
    run: SearchRun,
    stale: bool,
    limit: usize,
    tree: Tree,
    resume: Option<Location>,
    /// The open documents' current text, searched instead of the disk's.
    overrides: Overrides,
    focus_handle: FocusHandle,
    fields_scroll: ScrollHandle,
    scroll: UniformListScrollHandle,
    size: Rc<std::cell::Cell<gpui::Size<gpui::Pixels>>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's first shown result: the results scroll by whole rows (rule 6).
    tui_scroll: RowScroll,
    /// A result row the tui skin brings into view when it next lays out.
    tui_reveal: Option<usize>,
}

impl EventEmitter<SearchToolEvent> for SearchTool {}

impl Focusable for SearchTool {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query.read(cx).focus_handle(cx)
    }
}

impl SearchTool {
    pub fn new(root: PathBuf, overrides: Overrides, cx: &mut Context<Self>) -> Self {
        let mut field = |placeholder| {
            cx.new(|cx| {
                let mut field = TextInput::new(placeholder, cx);
                field.pass_tab = true;
                field
            })
        };
        let query = field(PLACEHOLDER);
        let scope = field("In folder");
        let mask = field("File mask: *.*");
        let replace = cx.new(|cx| {
            let mut field = TextInput::new("Replace", cx).multiline();
            field.pass_tab = true;
            field
        });
        cx.subscribe(&query, Self::on_query_input).detach();
        cx.subscribe(&scope, Self::on_filter_input).detach();
        cx.subscribe(&mask, Self::on_filter_input).detach();
        SearchTool {
            root,
            query,
            replace,
            scope,
            mask,
            replace_mode: false,
            case_sensitive: false,
            whole_word: false,
            regex: false,
            scope_on: false,
            mask_on: false,
            menu_open: false,
            history: QueryHistory::default(),
            run: SearchRun::default(),
            stale: false,
            limit: FIRST_PAGE,
            tree: Tree::default(),
            resume: None,
            overrides,
            focus_handle: cx.focus_handle(),
            toggle_focus: std::array::from_fn(|_| cx.focus_handle()),
            replace_all_focus: cx.focus_handle(),
            sliders_focus: cx.focus_handle(),
            more_focus: cx.focus_handle(),
            fields_scroll: ScrollHandle::new(),
            scroll: UniformListScrollHandle::new(),
            size: Rc::default(),
            tui_bars: Default::default(),
            tui_scroll: RowScroll::default(),
            tui_reveal: None,
        }
    }

    pub fn select_query(&self, cx: &mut Context<Self>) {
        self.query.update(cx, |input, cx| input.select_all(cx));
    }

    pub(crate) fn load(&mut self, seed: SearchSeed, cx: &mut Context<Self>) {
        self.case_sensitive = seed.options.case_sensitive;
        self.whole_word = seed.options.whole_word;
        self.regex = seed.options.regex;
        self.scope_on = !seed.options.path.is_empty();
        self.mask_on = !seed.options.mask.is_empty();
        self.replace_mode = seed.replacement.is_some();
        self.query
            .update(cx, |field, cx| field.set_text_at_end(&seed.text, cx));
        self.scope.update(cx, |field, cx| {
            field.set_text_at_end(&seed.options.path, cx)
        });
        self.mask.update(cx, |field, cx| {
            field.set_text_at_end(&seed.options.mask, cx)
        });
        if let Some(text) = seed.replacement {
            self.replace
                .update(cx, |field, cx| field.set_text_at_end(&text, cx));
        }
        self.update_placeholder(cx);
        self.resume = seed.selected;
        self.start_search(false, cx);
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).text().to_string()
    }

    /// The panel tab's title: the query once one is typed (Fleet's tab
    /// shows it after a magnifier), else none.
    pub fn tab_title(&self, cx: &App) -> Option<SharedString> {
        let text = self.query_text(cx);
        (!text.is_empty()).then(|| text.into())
    }

    fn options(&self, cx: &App) -> GrepOptions {
        let settings = &cx.global::<AppSettings>().settings;
        GrepOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            mask: if self.mask_on {
                self.mask.read(cx).text().to_string()
            } else {
                String::new()
            },
            path: if self.scope_on {
                self.scope.read(cx).text().to_string()
            } else {
                String::new()
            },
            exclude: settings.files_exclude(),
            search_big_files: settings.ff_search_in_big_unindexed_files(),
            limit: self.limit,
            context: if self.tree.layout.context { 2 } else { 0 },
        }
    }

    fn search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.limit = FIRST_PAGE;
        self.resume = None;
        self.start_search(debounce, cx);
    }

    fn start_search(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.stale = false;
        self.tree.rows.clear();
        self.tui_reveal = None;
        self.run = SearchRun::start(
            &self.root,
            &self.overrides,
            self.query_text(cx),
            self.options(cx),
            debounce,
            cx,
            |this, run, cx| {
                let text = this.query_text(cx);
                if run.error.is_none() && this.history.shown() != Some(text.as_str()) {
                    this.history.record(&text);
                }
                this.run = run;
                let location = this.resume.take();
                this.tree
                    .rebuild(this.run.results.files(), &this.root, location);
                this.reveal(cx);
            },
        );
    }

    fn on_query_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => {
                self.history.stop();
                self.search(true, cx);
            }
            InputEvent::Submit { shift } => {
                if self.run.results.is_empty() {
                    self.search(false, cx);
                } else {
                    if self
                        .tree
                        .selected()
                        .and_then(|row| row.position(0))
                        .is_none()
                    {
                        if !self.tree.advance(self.run.results.files(), true) {
                            return;
                        }
                        self.reveal(cx);
                    }
                    self.open_row(*shift, false, cx);
                }
            }
            InputEvent::Tab { .. } | InputEvent::Cancel => {}
        }
    }

    fn on_filter_input(
        &mut self,
        _: Entity<TextInput>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => self.search(true, cx),
            InputEvent::Submit { .. } => {
                self.search(false, cx);
            }
            InputEvent::Tab { .. } | InputEvent::Cancel => {}
        }
    }

    /// Tab's stops, top to bottom and around: the query field and its
    /// three toggles, the replace field and Replace All, the folder and
    /// mask fields, the options button, the results.
    fn focus_stops(&self, cx: &App) -> Vec<FocusHandle> {
        let field = |input: &Entity<TextInput>| input.read(cx).focus_handle(cx);
        let mut out = vec![field(&self.query)];
        out.extend(self.toggle_focus[..3].iter().cloned());
        if self.replace_mode {
            out.push(field(&self.replace));
            if self.run.results.can_replace_all() {
                out.push(self.replace_all_focus.clone());
            }
        }
        if self.scope_on {
            out.push(field(&self.scope));
        }
        if self.mask_on {
            out.push(field(&self.mask));
        }
        if self.run.results.truncated() {
            out.push(self.more_focus.clone());
        }
        out.push(self.toggle_focus[Toggle::Context as usize].clone());
        out.push(self.sliders_focus.clone());
        if !self.tree.rows.is_empty() {
            out.push(self.focus_handle.clone());
        }
        out
    }

    fn focus_next(
        &mut self,
        _: &crate::focus_cycle::FocusNext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stops = self.focus_stops(cx);
        crate::focus_cycle::step(&stops, true, window, cx);
        cx.notify();
    }

    fn focus_prev(
        &mut self,
        _: &crate::focus_cycle::FocusPrev,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stops = self.focus_stops(cx);
        crate::focus_cycle::step(&stops, false, window, cx);
        cx.notify();
    }

    fn toggle(&mut self, which: Toggle, cx: &mut Context<Self>) {
        match which {
            Toggle::Case => self.case_sensitive = !self.case_sensitive,
            Toggle::Word => self.whole_word = !self.whole_word,
            Toggle::Regex => self.regex = !self.regex,
            Toggle::Context => {
                self.tree.layout.context = !self.tree.layout.context;
                self.invalidate(cx);
                cx.notify();
                return;
            }
        }
        self.update_placeholder(cx);
        self.search(false, cx);
    }

    fn update_placeholder(&self, cx: &mut Context<Self>) {
        let hint = match (self.case_sensitive, self.whole_word, self.regex) {
            (false, false, false) => PLACEHOLDER,
            (true, false, false) => "Match case",
            (false, true, false) => "Match words",
            (false, false, true) => "Use regex",
            (true, true, false) => "Match case and words",
            (true, false, true) => "Match case and regex",
            (false, true, true) => "Match words and regex",
            (true, true, true) => "Match case, words, and regex",
        };
        self.query.update(cx, |q, cx| q.set_placeholder(hint, cx));
    }

    /// A check row of the sliders menu: the menu stays open, as Fleet's.
    fn toggle_filter(&mut self, which: Filter, cx: &mut Context<Self>) {
        match which {
            Filter::Scope => {
                self.scope_on = !self.scope_on;
                if !self.scope.read(cx).is_empty() {
                    self.search(false, cx);
                }
            }
            Filter::Mask => {
                self.mask_on = !self.mask_on;
                if !self.mask.read(cx).is_empty() {
                    self.search(false, cx);
                }
            }
            Filter::Folder => {
                let files = self.run.results.files();
                self.tree.layout.grouped = !self.tree.layout.grouped;
                self.tree
                    .rebuild(files, &self.root, self.tree.location(files));
                self.reveal(cx);
            }
        }
        cx.notify();
    }

    /// The folder button of "In folder": the platform's folder picker; a
    /// folder inside the workspace is written relative to it.
    fn pick_scope(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = path
                .strip_prefix(&root)
                .map(Path::to_path_buf)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            let _ = this.update(cx, |this, cx| {
                this.scope.update(cx, |s, cx| s.set_text_at_end(&text, cx));
                this.search(false, cx);
            });
        })
        .detach();
    }

    /// Alt+Up: the query before (Fleet's `go-to-prev-history-item`).
    fn history_prev(&mut self, _: &GoToPrevHistoryItem, _: &mut Window, cx: &mut Context<Self>) {
        let current = self.query_text(cx);
        if let Some(text) = self.history.older(&current).map(str::to_string) {
            self.set_query(&text, cx);
        }
    }

    /// Alt+Down: the query after, then what was typed before stepping.
    fn history_next(&mut self, _: &GoToNextHistoryItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.history.newer().map(str::to_string) {
            self.set_query(&text, cx);
        }
    }

    fn set_query(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_text_at_end(text, cx));
        self.search(true, cx);
        cx.notify();
    }

    /// The chevron: the Replace row comes and goes; the field keeps the
    /// focus (Fleet's does).
    fn toggle_replace(&mut self, cx: &mut Context<Self>) {
        self.replace_mode = !self.replace_mode;
        cx.notify();
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some((query, files)) = self.run.results.to_replace() else {
            return;
        };
        cx.emit(SearchToolEvent::ReplaceAll {
            query,
            replacement: self.replace.read(cx).text().to_string(),
            files,
        });
    }

    /// Inactive tabs should not scan the workspace on every file change.
    pub fn invalidate(&mut self, cx: &mut Context<Self>) {
        if self.stale || self.query.read(cx).text().is_empty() {
            return;
        }
        if !self.run.searching() {
            self.resume = self.tree.location(self.run.results.files());
        }
        self.run = SearchRun::default();
        self.tree.rows.clear();
        self.stale = true;
        cx.notify();
    }

    fn show_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.run.results.truncated() {
            self.limit = self.limit.saturating_mul(5);
            if self.more_focus.is_focused(window) {
                self.focus_handle.focus(window, cx);
            }
            self.invalidate(cx);
        }
    }

    fn more_button(&self, theme: &Theme, cx: &Context<Self>) -> Stateful<Div> {
        let entity = cx.entity();
        let press = entity.clone();
        crate::focus_cycle::stop(
            div()
                .id("search-more")
                .flex_shrink_0()
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(theme.link)
                .hover(|s| s.underline())
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_click(move |_, window, cx| {
                    entity.update(cx, |this, cx| this.show_more(window, cx))
                })
                .tooltip(Tooltip::text(
                    "Show more results. Replace All needs the full list.",
                )),
            &self.more_focus,
            move |window, cx| press.update(cx, |this, cx| this.show_more(window, cx)),
        )
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        if let Some(ix) = self.tree.cursor() {
            let strategy = if self.tree.layout.context {
                gpui::ScrollStrategy::Center
            } else {
                gpui::ScrollStrategy::Nearest
            };
            self.scroll.scroll_to_item(ix, strategy);
            self.tui_reveal = Some(ix);
        }
        cx.notify();
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        self.reveal(cx);
        if self
            .tree
            .selected()
            .and_then(|row| row.position(0))
            .is_some()
        {
            self.open_row(false, true, cx);
        }
    }

    fn occurrence(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.tree.advance(self.run.results.files(), forward) {
            self.preview(cx);
        }
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let size = self.size.clone();
        let measure = gpui::canvas(
            move |bounds, window, _| {
                if size.replace(bounds.size) != bounds.size {
                    skin::redraw(window);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        crate::list::keys(div(), cx)
            .relative()
            .child(measure)
            .key_context(crate::list::context("SearchTool"))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .on_action(cx.listener(|this, _: &PopupUp, _, cx| this.occurrence(false, cx)))
            .on_action(cx.listener(|this, _: &PopupDown, _, cx| this.occurrence(true, cx)))
            .on_action(cx.listener(|this, _: &NextOccurrence, _, cx| this.occurrence(true, cx)))
            .on_action(cx.listener(|this, _: &PrevOccurrence, _, cx| this.occurrence(false, cx)))
            .on_action(cx.listener(|this, _: &PopupCancel, window, cx| {
                this.menu_open = false;
                this.focus_handle(cx).focus(window, cx);
                cx.notify();
            }))
            .on_action(cx.listener(Self::history_prev))
            .on_action(cx.listener(Self::history_next))
            .size_full()
    }

    fn result_list(&self, focused: bool, entity: Entity<Self>, cx: &App) -> ResultList<'_> {
        ResultList {
            id: "search-row",
            root: &self.root,
            files: self.run.results.files(),
            collapsed: &self.tree.collapsed,
            selected: self.tree.selected(),
            occurrence: self.tree.occurrence,
            tab_size: cx.global::<AppSettings>().settings.editor_tab_size(),
            focused,
            on_click: Rc::new(move |row, occurrence, event, window, cx| {
                entity.update(cx, |this, cx| {
                    let Some(ix) = this.tree.rows.iter().position(|r| *r == row) else {
                        return;
                    };
                    this.tree.select(ix);
                    this.tree.occurrence = occurrence;
                    this.focus_handle.focus(window, cx);
                    this.reveal(cx);
                    let split = event.modifiers().shift;
                    this.open_row(split, !split && event.click_count() == 1, cx);
                })
            }),
        }
    }

    fn open_row(&mut self, split: bool, preview: bool, cx: &mut Context<Self>) {
        let Some(row) = self.tree.selected() else {
            return;
        };
        let files = self.run.results.files();
        if let Some((file, line, range)) = row.position(self.tree.occurrence) {
            let file = &files[file];
            let line = &file.lines[line];
            cx.emit(SearchToolEvent::OpenMatch {
                path: file.path.clone(),
                row: line.row,
                range: line.ranges.get(range).cloned().unwrap_or(0..0),
                split,
                preview,
            });
        } else if let Some(key) = fold_key(files, row) {
            self.tree.toggle(files, &self.root, key);
            self.reveal(cx);
        }
    }

    /// The results counter or a search error.
    fn counter(&self, theme: &Theme, cx: &App) -> (SharedString, gpui::Hsla) {
        if let Some(err) = &self.run.error {
            return (err.clone().into(), theme.text_dangerous);
        }
        if self.query_text(cx).is_empty() {
            return ("".into(), theme.line_number);
        }
        if self.run.searching() {
            return ("Searching…".into(), theme.line_number);
        }
        let total = self.run.results.counter();
        let text = match self
            .tree
            .selected()
            .and_then(|row| row.number(self.tree.occurrence))
        {
            Some(n) => format!("{n}/{total}"),
            None => total,
        };
        // The counter's ink is `#7C7D7F` on the island: the alpha of
        // `editor.lineNumber.default` (M10 forms).
        (text.into(), theme.line_number)
    }

    /// The empty state's words, when there is no result to list.
    fn empty_text(&self, cx: &App) -> Option<&'static str> {
        if self.run.error.is_some() || !self.run.results.is_empty() {
            return None;
        }
        if self.query_text(cx).is_empty() {
            Some(EMPTY_QUERY)
        } else if self.run.searching() {
            None
        } else {
            Some(NOTHING_FOUND)
        }
    }

    /// The sliders menu (`search-tool-fleet-sliders-*`): two groups under
    /// their headers, a check before each row that is on.
    fn render_menu(&self, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let header = |text: &'static str| {
            div()
                .h(px(m.search_menu_header))
                .pl(px(m.menu_row_pad_x))
                .flex()
                .items_center()
                .text_color(theme.text_secondary)
                .child(text)
        };
        let row = |id: &'static str, label: &'static str, on: bool, which: Filter| {
            let entity = entity.clone();
            div()
                .id(id)
                .relative()
                .h(px(m.menu_row_height))
                .flex()
                .items_center()
                .rounded(px(m.tree_row_radius))
                .cursor_pointer()
                .text_color(theme.popup_text)
                .hover(|s| s.bg(theme.list_bg_focused))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| this.toggle_filter(which, cx))
                })
                .when(on, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(m.search_menu_check_x - m.panel_pad_x))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(icon("weep/check", m.icon_size, theme.icon_primary)),
                    )
                })
                .child(
                    div()
                        .pl(px(m.search_menu_label_x - m.panel_pad_x))
                        .child(label),
                )
        };
        let dismiss = entity.clone();
        deferred(
            div()
                .id("search-sliders-menu")
                .occlude()
                .absolute()
                .top_0()
                .left(px(m.search_sliders_button + m.search_menu_gap))
                .w(px(m.search_menu_width))
                .p(px(m.panel_pad_x))
                .flex()
                .flex_col()
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_mouse_down_out(move |_, _, cx| {
                    dismiss.update(cx, |this, cx| {
                        this.menu_open = false;
                        cx.notify();
                    })
                })
                .child(header("Filter"))
                .child(row(
                    "search-filter-scope",
                    "Scope",
                    self.scope_on,
                    Filter::Scope,
                ))
                .child(row(
                    "search-filter-mask",
                    "File Mask",
                    self.mask_on,
                    Filter::Mask,
                ))
                .child(header("Group By"))
                .child(row(
                    "search-group-folder",
                    "Folder",
                    self.tree.layout.grouped,
                    Filter::Folder,
                )),
        )
        .with_priority(1)
        .into_any_element()
    }
}

fn toggle_box(id: &'static str, m: &Metrics) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(m.find_bar_toggle))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(m.button_radius))
        .cursor_pointer()
        .group(id)
}

/// A 20 px toggle button, as the find bar's, holding a 16 px glyph: Fleet's
/// Aa, W and .* are drawings on the icon grid with 1 px strokes, not text
/// (the A 9 wide where Inter's is 8 at the same height; seventeenth pass),
/// hence WEEP's own `weep/match-case`, `weep/whole-word` and `weep/regex`.
pub fn toggle_button(
    id: &'static str,
    glyph: &'static str,
    on: bool,
    theme: &Theme,
    m: &Metrics,
) -> Stateful<Div> {
    let (color, hovered) = if on {
        (theme.toggle_on_text, theme.toggle_on_text)
    } else {
        (theme.toggle_off_text, theme.toggle_off_text_hovered)
    };
    toggle_box(id, m)
        .border_1()
        .map(|d| {
            if on {
                d.bg(theme.toggle_on_bg)
                    .border_color(theme.toggle_on_border)
                    .hover(|s| s.bg(theme.toggle_on_bg_hovered))
            } else {
                d.bg(theme.toggle_off_bg)
                    .border_color(gpui::transparent_black())
                    .hover(|s| s.bg(theme.toggle_off_bg_hovered))
                    .active(|s| s.bg(theme.toggle_off_bg_pressed))
            }
        })
        .child(icon(glyph, m.icon_size, color).group_hover(id, move |s| s.text_color(hovered)))
}

/// A field's frame with the focus ring (batch 5's find field).
pub fn frame(focused: bool, window: &Window, theme: &Theme, m: &Metrics) -> Div {
    div()
        .h(px(m.search_field_height))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .pl(px(m.find_bar_pad_left))
        .pr(px(m.find_bar_pad_right))
        .rounded(px(m.input_radius))
        .bg(theme.input_bg)
        .map(|d| {
            if focused {
                // The ring as a border outside the field's (a 0-blur shadow
                // paints nothing under wgpu, M10 pass); the field stays clear.
                let border = crate::theme::device_line(window, m.input_focus_border);
                d.relative()
                    .border(border)
                    .border_color(theme.input_focus_border)
                    .child(crate::dialog::focus_ring(
                        border,
                        m.focus_outline,
                        m.input_radius,
                        theme.input_focus_outline,
                    ))
            } else {
                d.border(px(m.control_border))
                    .border_color(theme.input_border)
            }
        })
}

impl Render for SearchTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.stale {
            self.start_search(false, cx);
        }
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_search(window, cx);
        let entity = cx.entity();
        let input_frame = |input: &Entity<TextInput>| {
            let input = input.read(cx);
            frame(input.is_focused(window), window, &theme, &m)
                .relative()
                .child(crate::focus_cycle::reveal(&input.focus_handle(cx)))
        };
        let toggle_focus = self.toggle_focus.clone();
        let toggle = |id, label, on, which: Toggle| {
            let entity = entity.clone();
            let press = entity.clone();
            let handle = &toggle_focus[which as usize];
            let button = toggle_box(id, &m)
                .w(px(m.search_tool_button_width))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.toggle(which, cx)));
            let button = if on {
                button
                    .bg(theme.ghost_on_bg)
                    .hover(|s| s.bg(theme.ghost_on_hovered))
                    .active(|s| s.bg(theme.ghost_on_pressed))
                    .child(icon(label, m.icon_size, theme.ghost_on_text))
            } else {
                button
                    .hover(|s| s.bg(theme.ghost_hovered))
                    .active(|s| s.bg(theme.ghost_pressed))
                    .child(
                        icon(label, m.icon_size, theme.ghost_text)
                            .group_hover(id, |s| s.text_color(theme.ghost_text_hovered)),
                    )
            };
            crate::focus_cycle::ring(
                crate::focus_cycle::stop(button, handle, move |_, cx| {
                    press.update(cx, |this, cx| this.toggle(which, cx))
                }),
                handle.is_focused(window),
                m.button_radius,
                &theme,
                &m,
            )
        };
        let chevron = {
            let entity = entity.clone();
            div()
                .id("search-toggle-replace")
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .w(px(m.search_tool_button_width))
                .h(px(m.find_bar_toggle))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.button_radius))
                .cursor_pointer()
                .hover(|s| s.bg(theme.ghost_hovered))
                .tooltip(Tooltip::text("Toggle Replace"))
                .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.toggle_replace(cx)))
                .child(icon(
                    if self.replace_mode {
                        "expui/general/chevronDown"
                    } else {
                        "expui/general/chevronRight"
                    },
                    m.icon_size,
                    theme.icon_primary,
                ))
        };
        // A row of the fields: the chevron's column, then the field.
        let field_row = |lead: Option<AnyElement>| {
            div().flex().items_center().child(
                div()
                    .w(px(m.search_tool_field_x - m.search_tool_chevron_x))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .children(lead),
            )
        };
        let query_row = field_row(Some(chevron.into_any_element()))
            .flex_shrink_0()
            .child(
                input_frame(&self.query)
                    .h(px(m.search_query_height))
                    .pr(px(m.search_query_pad_right))
                    .child(div().flex_1().min_w_0().h_full().child(self.query.clone()))
                    .child(div().w(px(m.find_bar_separator_gap_left)).flex_shrink_0())
                    .child(toggle(
                        "search-case",
                        "weep/match-case",
                        self.case_sensitive,
                        Toggle::Case,
                    ))
                    .child(div().w(px(m.find_bar_toggle_gap)).flex_shrink_0())
                    .child(toggle(
                        "search-word",
                        "weep/whole-word",
                        self.whole_word,
                        Toggle::Word,
                    ))
                    .child(div().w(px(m.find_bar_toggle_gap)).flex_shrink_0())
                    .child(toggle(
                        "search-regex",
                        "weep/regex",
                        self.regex,
                        Toggle::Regex,
                    )),
            );
        let replace_row = self.replace_mode.then(|| {
            let all = entity.clone();
            let extra = self.replace.read(cx).visible_lines() - 1;
            let height =
                m.search_query_height + extra as f32 * crate::input::multiline_line_height(&m);
            field_row(None)
                .h(px(height))
                .min_h(px(m.search_query_height))
                .child(
                    input_frame(&self.replace).h_full().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.replace.clone()),
                    ),
                )
                .child(div().w(px(m.search_replace_all_gap)).flex_shrink_0())
                .child({
                    if !self.run.results.can_replace_all() {
                        crate::dialog::disabled_button(
                            "search-replace-all",
                            "Replace All".into(),
                            &theme,
                            &m,
                        )
                        .px(px(m.search_replace_all_pad_x))
                        .when(self.run.results.truncated(), |d| {
                            d.tooltip(Tooltip::text("Show all results before replacing"))
                        })
                    } else {
                        let press = all.clone();
                        crate::focus_cycle::stop(
                            crate::dialog::button(
                                "search-replace-all",
                                "Replace All".into(),
                                crate::dialog::ButtonKind::Secondary,
                                self.replace_all_focus.is_focused(window),
                                &theme,
                                &m,
                            )
                            .px(px(m.search_replace_all_pad_x))
                            .on_click(move |_, _, cx| {
                                all.update(cx, |this, cx| this.replace_all(cx))
                            }),
                            &self.replace_all_focus,
                            move |_, cx| press.update(cx, |this, cx| this.replace_all(cx)),
                        )
                    }
                })
        });
        let scope_row = self.scope_on.then(|| {
            let pick = entity.clone();
            field_row(None).flex_shrink_0().child(
                input_frame(&self.scope)
                    .h(px(m.search_filter_height))
                    .child(div().flex_1().min_w_0().h_full().child(self.scope.clone()))
                    .child(
                        div()
                            .id("search-scope-pick")
                            .size(px(m.find_bar_toggle))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m.button_radius))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .on_click(move |_, _, cx| {
                                pick.update(cx, |this, cx| this.pick_scope(cx))
                            })
                            .child(icon("weep/folder-outline", m.icon_size, theme.icon_primary)),
                    ),
            )
        });
        let mask_row = self.mask_on.then(|| {
            field_row(None).flex_shrink_0().child(
                input_frame(&self.mask)
                    .h(px(m.search_filter_height))
                    .child(div().flex_1().min_w_0().h_full().child(self.mask.clone())),
            )
        });
        let (counter, counter_color) = self.counter(&theme, cx);
        let sliders = {
            let entity = entity.clone();
            let press = entity.clone();
            let sliders_focused = self.sliders_focus.is_focused(window);
            div()
                .relative()
                .flex_shrink_0()
                .child(crate::focus_cycle::ring(
                    crate::focus_cycle::stop(
                        div()
                            .id("search-sliders")
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .size(px(m.search_sliders_button))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m.button_radius))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .when(self.menu_open, |d| d.bg(theme.ghost_hovered))
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |this, cx| {
                                    this.menu_open = !this.menu_open;
                                    cx.notify();
                                })
                            })
                            .child(icon(
                                "weep/sliders-outline",
                                m.icon_size,
                                theme.icon_primary,
                            )),
                        &self.sliders_focus,
                        move |_, cx| {
                            press.update(cx, |this, cx| {
                                this.menu_open = !this.menu_open;
                                cx.notify();
                            })
                        },
                    ),
                    sliders_focused,
                    m.button_radius,
                    &theme,
                    &m,
                ))
                .when(self.menu_open, |d| {
                    d.child(self.render_menu(&theme, &m, cx))
                })
        };
        let counter_row = div()
            .mt(px(m.search_counter_top - m.search_field_gap))
            .flex_shrink_0()
            .h(px(m.search_counter_row))
            .pl(px(m.panel_pad_x - m.search_tool_chevron_x))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(counter_color)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(counter),
            )
            .when(self.run.results.truncated(), |d| {
                d.child(crate::focus_cycle::ring(
                    self.more_button(&theme, cx)
                        .px(px(m.panel_pad_x))
                        .child("Show more"),
                    self.more_focus.is_focused(window),
                    m.button_radius,
                    &theme,
                    &m,
                ))
            })
            .child(
                toggle(
                    "search-context",
                    "weep/search-context",
                    self.tree.layout.context,
                    Toggle::Context,
                )
                .mr(px(m.tree_icon_gap))
                .tooltip(Tooltip::text("Show surrounding lines")),
            )
            .child(sliders);
        // The list holds the focus once clicked (Fleet's selection turns
        // `listItem.background.focused` and the field lets go).
        let list_focused = self.focus_handle.is_focused(window);
        let base = self.scroll.0.borrow().base_handle.clone();
        let row_theme = theme.clone();
        let list = uniform_list(
            "search-results",
            self.tree.rows.len(),
            move |range, _, cx| {
                let this = entity.read(cx);
                let list = this.result_list(list_focused, entity.clone(), cx);
                range
                    .map(|ix| list.row(ix, &this.tree.rows[ix], &row_theme, &m))
                    .collect()
            },
        )
        .track_scroll(&self.scroll)
        .size_full();
        let empty = self.empty_text(cx);
        // Keep a file name and its first hit visible as the replacement
        // grows. Even a shallow panel leaves room for one focused field.
        let field =
            m.search_filter_height.max(m.search_query_height) + m.search_tool_top + m.focus_outline;
        let space = f32::from(self.size.get().height) - field - m.search_results_top;
        let results = space.clamp(m.search_result_row, 2. * m.search_result_row);
        let fields = div()
            .id("search-fields")
            .pl(px(m.search_tool_chevron_x))
            .pr(px(m.panel_pad_x))
            .pt(px(m.search_tool_top))
            .flex()
            .flex_col()
            .gap(px(m.search_field_gap))
            .child(query_row)
            .children(replace_row)
            .children(scope_row)
            .children(mask_row)
            .child(counter_row);
        self.body(cx)
            .font_weight(crate::theme::UI_LABEL_WEIGHT)
            .flex()
            .flex_col()
            .child(crate::focus_cycle::scrolls(&self.fields_scroll))
            .child(
                crate::scrollbar::scrolling_list(fields, &self.fields_scroll)
                    .min_h(px(field))
                    .child(crate::scrollbar::scrollbar(
                        "search-fields-scrollbar",
                        &self.fields_scroll,
                        m.scrollbar_thumb,
                        &theme,
                        &m,
                    )),
            )
            .child(crate::focus_cycle::scrolls_end())
            .child(
                div()
                    .when(cfg!(windows), |d| {
                        let text = window.text_system();
                        let font = text.resolve_font(&theme.ui_font);
                        let size = window.rem_size();
                        let height = text.ascent(font, size) + text.descent(font, size).abs();
                        d.line_height(px(skin::snap(window, height.into())))
                    })
                    .relative()
                    .flex_1()
                    .min_h(px(results))
                    .mt(px(m.search_results_top))
                    .px(px(m.panel_pad_x))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(!self.tree.rows.is_empty(), |d| d.child(list))
                    .when(!self.tree.rows.is_empty(), |d| {
                        d.child(crate::scrollbar::top_fade(&base, &theme, &m))
                            .child(crate::scrollbar::scrollbar(
                                "search-scrollbar",
                                &base,
                                m.scrollbar_thumb,
                                &theme,
                                &m,
                            ))
                    })
                    .when_some(empty, |d, text| {
                        d.child(
                            div()
                                .flex_1()
                                .pb(px(m.search_empty_lift))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme.text_tertiary)
                                .child(text),
                        )
                    }),
            )
            .into_any_element()
    }
}

// ---- the tui skin ------------------------------------------------------------

/// The fields' label column in the tui skin: a chevron cell, a gap, the
/// label in four cells, a gap.
const TUI_LABEL: usize = 7;
/// The sliders menu's group labels in the tui skin (" Group By" and a gap).
const TUI_MENU_LABEL: usize = 10;
/// The sliders button on the results' rule in the tui skin.
const TUI_SLIDERS: &str = "[≡]";

impl SearchTool {
    /// The scroll bars this view's lists set on its island's frame.
    pub fn tui_bars(&self) -> crate::skin::FrameBars {
        self.tui_bars.clone()
    }

    fn tui_fixed_rows(&self) -> usize {
        2 + self.scope_on as usize + self.mask_on as usize + 2 * self.menu_open as usize
    }

    fn tui_replace_rows(&self, fit: usize, cx: &App) -> usize {
        if !self.replace_mode {
            return 0;
        }
        let room = fit.saturating_sub(self.tui_fixed_rows() + 2);
        self.replace.read(cx).visible_lines().min(room.max(1))
    }

    fn tui_page_rows(&self, fit: usize, cx: &App) -> usize {
        fit.saturating_sub(self.tui_fixed_rows() + self.tui_replace_rows(fit, cx))
            .max(1)
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        self.tui_bars.clear();
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = Cell::fit(self.size.get().width, cell.w);
        let fit = Cell::fit(self.size.get().height, cell.h);
        let replace_rows = self.tui_replace_rows(fit, cx);
        let entity = cx.entity();
        let field = |label: &'static str,
                     chevron: Option<gpui::AnyElement>,
                     input: Entity<TextInput>,
                     focused: bool| {
            div()
                .h(px(cell.h))
                .w_full()
                .flex()
                .flex_shrink_0()
                .child(div().w(px(cell.w)).flex_shrink_0().children(chevron))
                .child(
                    div()
                        .w(cell.cols(TUI_LABEL - 1))
                        .flex_shrink_0()
                        .text_color(if focused {
                            theme.text_primary
                        } else {
                            theme.text_tertiary
                        })
                        .child(SharedString::from(format!(" {label}"))),
                )
                .when(input.read(cx).is_multiline(), |d| {
                    d.child(
                        div()
                            .w(px(cell.w))
                            .flex_shrink_0()
                            .text_color(theme.input_focus_border)
                            .when(focused, |d| d.child("›")),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(theme.input_bg)
                        .child(input),
                )
        };
        let toggle_focus = self.toggle_focus.clone();
        let toggle = |id: &'static str, label: &'static str, on: bool, which: Toggle| {
            let entity = entity.clone();
            let press = entity.clone();
            let handle = &toggle_focus[which as usize];
            crate::focus_cycle::tui_fill(
                crate::focus_cycle::stop(
                    skin::toggle(id, label, on, &theme, cell).on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| this.toggle(which, cx))
                    }),
                    handle,
                    move |_, cx| press.update(cx, |this, cx| this.toggle(which, cx)),
                ),
                handle.is_focused(window),
                &theme,
            )
        };
        let check = |id: &'static str, label: &'static str, on: bool, which: Filter| {
            let entity = entity.clone();
            div()
                .id(id)
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .flex_shrink_0()
                .flex()
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(theme.list_bg_hovered))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| this.toggle_filter(which, cx))
                })
                .child(SharedString::from(format!(
                    "{} {label}",
                    skin::checkbox(on)
                )))
        };
        let gap = || div().w(px(cell.w)).flex_shrink_0();
        let chevron = {
            let entity = entity.clone();
            div()
                .id("search-toggle-replace")
                .w(px(cell.w))
                .h(px(cell.h))
                .cursor_pointer()
                .text_color(theme.icon_secondary)
                .hover(|s| s.bg(theme.list_bg_hovered))
                .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.toggle_replace(cx)))
                .child(if self.replace_mode { "▾" } else { "▸" })
                .into_any_element()
        };
        let query_row = field(
            "find",
            Some(chevron),
            self.query.clone(),
            self.query.read(cx).is_focused(window),
        )
        .child(gap())
        .child(toggle(
            "search-case",
            "Aa",
            self.case_sensitive,
            Toggle::Case,
        ))
        .child(gap())
        .child(toggle("search-word", "W", self.whole_word, Toggle::Word))
        .child(gap())
        .child(toggle("search-regex", ".*", self.regex, Toggle::Regex));
        let replace_row = self.replace_mode.then(|| {
            let all = entity.clone();
            field(
                "repl",
                None,
                self.replace.clone(),
                self.replace.read(cx).is_focused(window),
            )
            .h(cell.rows(replace_rows))
            .child(gap())
            .child({
                if !self.run.results.can_replace_all() {
                    skin::disabled_button("search-replace-all", "Replace All", &theme, cell)
                } else {
                    let press = all.clone();
                    crate::focus_cycle::tui_fill(
                        crate::focus_cycle::stop(
                            skin::button("search-replace-all", "Replace All", false, &theme, cell)
                                .on_click(move |_, _, cx| {
                                    all.update(cx, |this, cx| this.replace_all(cx))
                                }),
                            &self.replace_all_focus,
                            move |_, cx| press.update(cx, |this, cx| this.replace_all(cx)),
                        ),
                        self.replace_all_focus.is_focused(window),
                        &theme,
                    )
                }
            })
        });
        let scope_row = self.scope_on.then(|| {
            field(
                "dir",
                None,
                self.scope.clone(),
                self.scope.read(cx).is_focused(window),
            )
        });
        let mask_row = self.mask_on.then(|| {
            field(
                "mask",
                None,
                self.mask.clone(),
                self.mask.read(cx).is_focused(window),
            )
        });
        let (counter, counter_color) = self.counter(&theme, cx);
        let menu_mark = {
            let entity = entity.clone();
            let press = entity.clone();
            let mark = div()
                .id("search-sliders")
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .absolute()
                .top_0()
                .right(cell.cols(1))
                .h(px(cell.h))
                .flex_shrink_0()
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(theme.island_background)
                .text_color(theme.icon_primary)
                .hover(|s| s.bg(theme.list_bg_hovered))
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })
                })
                .child(TUI_SLIDERS);
            crate::focus_cycle::tui_fill(
                crate::focus_cycle::stop(mark, &self.sliders_focus, move |_, cx| {
                    press.update(cx, |this, cx| {
                        this.menu_open = !this.menu_open;
                        cx.notify();
                    })
                }),
                self.sliders_focus.is_focused(window),
                &theme,
            )
        };
        let context = toggle(
            "search-context",
            "±",
            self.tree.layout.context,
            Toggle::Context,
        )
        .absolute()
        .top_0()
        .right(cell.cols(Cell::text_cols(TUI_SLIDERS) + 2))
        .when(!self.tree.layout.context, |d| d.bg(theme.island_background))
        .tooltip(Tooltip::text("Show surrounding lines"));
        let more = self.run.results.truncated().then(|| {
            crate::focus_cycle::tui_fill(
                self.more_button(&theme, cx)
                    .absolute()
                    .top_0()
                    .right(cell.cols(Cell::text_cols(TUI_SLIDERS) + 6))
                    .bg(theme.island_background)
                    .child("[+]"),
                self.more_focus.is_focused(window),
                &theme,
            )
        });
        let heading = skin::section(
            cell,
            cols,
            if counter.is_empty() {
                Vec::new()
            } else {
                let end = Cell::text_cols(TUI_SLIDERS) + 4 + if more.is_some() { 4 } else { 0 };
                let counter = skin::section_title(&counter, cols, end);
                vec![skin::title(counter, counter_color)]
            },
            theme.border,
            theme.island_background,
            m,
        )
        .children(more)
        .child(context)
        .child(menu_mark);
        let menu_line = |label: &'static str| {
            div()
                .h(px(cell.h))
                .flex_shrink_0()
                .flex()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(theme.text_primary)
                .child(
                    div()
                        .w(cell.cols(TUI_MENU_LABEL))
                        .flex_shrink_0()
                        .text_color(theme.text_tertiary)
                        .child(label),
                )
        };
        // The menu's two groups as two rows under the rule.
        let menu_rows = self.menu_open.then(|| {
            [
                menu_line(" Filter")
                    .child(check(
                        "search-filter-scope",
                        "Scope",
                        self.scope_on,
                        Filter::Scope,
                    ))
                    .child(gap())
                    .child(check(
                        "search-filter-mask",
                        "File Mask",
                        self.mask_on,
                        Filter::Mask,
                    )),
                menu_line(" Group By").child(check(
                    "search-group-folder",
                    "Folder",
                    self.tree.layout.grouped,
                    Filter::Folder,
                )),
            ]
        });
        let all_rows = &self.tree.rows;
        let total = all_rows.len();
        let visible = self.tui_page_rows(fit, cx);
        let reveal = self.tui_reveal.take();
        if let Some(ix) = reveal {
            let top = self.tui_scroll.top;
            if self.tree.layout.context && !(top..top + visible).contains(&ix) {
                self.tui_scroll.top = ix.saturating_sub(visible / 2);
            }
        }
        crate::file_tree::reveal_rows(&mut self.tui_scroll, reveal, total, visible);
        let top = self.tui_scroll.top;
        let bar = {
            let entity = cx.entity();
            self.tui_bars.add(top, visible, total, move |to, cx| {
                entity.update(cx, |this, cx| {
                    this.tui_scroll.top = to;
                    cx.notify();
                })
            })
        };
        let list = self.result_list(self.focus_handle.is_focused(window), cx.entity(), cx);
        let rows: Vec<gpui::AnyElement> = all_rows
            .iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .enumerate()
            .map(|(slot, (ix, row))| {
                let last = all_rows
                    .get(ix + 1)
                    .is_none_or(|next| next.depth() < row.depth());
                list.tui_row(row, (slot, last), cell, &theme, &m)
            })
            .collect();
        let empty = self.empty_text(cx);
        self.body(cx)
            .flex()
            .flex_col()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .child(query_row)
            .children(replace_row)
            .children(scope_row)
            .children(mask_row)
            .child(heading)
            .children(menu_rows.into_iter().flatten())
            .child(
                div()
                    .id("search-results")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_scroll(cx.listener(move |this, e, _, cx| {
                        if this.tui_scroll.wheel(e, cell, total, visible) {
                            cx.notify();
                        }
                    }))
                    // The scroll bar is the panel frame's right edge (workspace).
                    .child(bar)
                    .children(rows)
                    .when_some(empty, |d, text| {
                        d.child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme.text_tertiary)
                                .child(text),
                        )
                    }),
            )
            .into_any_element()
    }
}

// ---- the result rows, shared with the TODO tool (M12) ------------------------

impl crate::list::ListKeys for SearchTool {
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.tree.rows.len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.tree.cursor()
    }
    fn list_page(&self, window: &Window, cx: &App) -> usize {
        if Skin::current(cx) == Skin::Tui {
            let fit = Cell::fit(self.size.get().height, Cell::current(cx).h);
            return self.tui_page_rows(fit, cx);
        }
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        (f32::from(height) / Metrics::for_search(window, cx).search_result_row)
            .floor()
            .max(1.) as usize
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.tree.select(ix);
        self.preview(cx);
    }
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.tree
            .branch(self.run.results.files(), &self.root, false);
        self.reveal(cx);
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.tree.branch(self.run.results.files(), &self.root, true);
        self.preview(cx);
    }
    /// The fields above keep their keys: the list's act only while the
    /// list itself has the focus.
    fn list_focus(&self) -> Option<FocusHandle> {
        Some(self.focus_handle.clone())
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_row(false, false, cx);
    }
    fn list_alternative_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_row(true, false, cx);
    }
    /// Space: the match in the preview tab, the focus staying in the
    /// results (the keyboard probe, §2).
    fn list_select(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.open_row(false, true, cx);
    }
}

/// The key a header row folds under: a folder's path relative to the root
/// (empty for the root's row), a file's full path; none for a match.
pub fn fold_key(files: &[FileMatches], row: &ResultRow) -> Option<PathBuf> {
    match row {
        ResultRow::Folder { dir, .. } => Some(dir.clone()),
        ResultRow::File { file, .. } => Some(files[*file].path.clone()),
        ResultRow::Match { .. } | ResultRow::Source { .. } => None,
    }
}

pub type OnRow = Rc<dyn Fn(ResultRow, usize, &gpui::ClickEvent, &mut Window, &mut App)>;

/// A tool's results as the Search tool draws them (a file row with its
/// count badge, a row per match with the match filled), for any list of
/// [`FileMatches`]: the Search tool's and the TODO tool's (M12).
pub struct ResultList<'a> {
    /// The rows' element ids' name.
    pub id: &'static str,
    pub root: &'a Path,
    pub files: &'a [FileMatches],
    pub collapsed: &'a HashSet<PathBuf>,
    pub selected: Option<&'a ResultRow>,
    pub occurrence: usize,
    pub tab_size: usize,
    /// The list has the focus (the selection's fill is the focused one).
    pub focused: bool,
    pub on_click: OnRow,
}

impl ResultList<'_> {
    /// A file's name and the folder it is in, relative to the root.
    fn rel(&self, path: &Path) -> (String, Option<String>) {
        let rel = path
            .strip_prefix(self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        match rel.rsplit_once('/') {
            Some((dir, name)) => (name.to_string(), Some(dir.to_string())),
            None => (rel, None),
        }
    }

    /// A folder row's name: the workspace's for the root, else the path.
    fn folder_name(&self, dir: &Path) -> String {
        if dir.as_os_str().is_empty() {
            self.root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.root.to_string_lossy().to_string())
        } else {
            dir.to_string_lossy().replace('\\', "/")
        }
    }

    fn is_collapsed(&self, row: &ResultRow) -> bool {
        fold_key(self.files, row).is_some_and(|k| self.collapsed.contains(&k))
    }

    /// The count badge: a 16 px pill in `search.counter.background`.
    fn badge(count: usize, theme: &Theme, m: &Metrics) -> Div {
        div()
            .h(px(m.search_badge))
            .min_w(px(m.search_badge))
            .px(px(m.search_badge / 4.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(theme.search_counter_bg)
            .text_color(theme.text_primary)
            .text_size(px(m.search_badge_font))
            .child(SharedString::from(count.to_string()))
    }

    /// A row in the Fleet skin.
    pub fn row(&self, ix: usize, row: &ResultRow, theme: &Theme, m: &Metrics) -> Stateful<Div> {
        match row {
            ResultRow::Match {
                file, line, range, ..
            } => self.match_row(ix, row, (*file, *line, *range), theme, m),
            ResultRow::Source { file, line, .. } => {
                self.source_row(ix, row, &self.files[*file], *line, theme, m)
            }
            _ => self.header_row(ix, row, theme, m),
        }
    }

    fn clickable(
        &self,
        base: Stateful<Div>,
        row: &ResultRow,
        pick: Option<excerpt::Pick>,
    ) -> Stateful<Div> {
        let on_click = self.on_click.clone();
        let clicked = row.clone();
        base.on_click(move |event, window, cx| {
            let occurrence = pick.as_ref().map_or(0, |p| p.at(event.position().x));
            on_click(clicked.clone(), occurrence, event, window, cx)
        })
    }

    /// A row's frame: 26 apart, the selection 24 tall inside it.
    fn row_frame(
        &self,
        ix: usize,
        row: &ResultRow,
        theme: &Theme,
        m: &Metrics,
    ) -> (Stateful<Div>, Div) {
        let selected = self.selected == Some(row);
        let outer = div()
            .id(ElementId::NamedInteger(self.id.into(), ix as u64))
            .h(px(m.search_result_row))
            .pt(px(m.search_result_fill_inset))
            .flex_shrink_0()
            .cursor_pointer();
        let inner = div()
            .w_full()
            .h(px(m.search_row_height))
            .flex()
            .items_center()
            .rounded(px(m.tree_row_radius))
            .whitespace_nowrap()
            .overflow_hidden()
            .when(selected, |d| {
                d.bg(if self.focused {
                    theme.list_bg_focused
                } else {
                    theme.list_bg_selected
                })
            })
            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)));
        (outer, inner)
    }

    fn header_row(&self, ix: usize, row: &ResultRow, theme: &Theme, m: &Metrics) -> Stateful<Div> {
        let (outer, inner) = self.row_frame(ix, row, theme, m);
        let collapsed = self.is_collapsed(row);
        let (glyph, name, dir, count, bold) = match row {
            ResultRow::Folder { dir, count, .. } => (
                "weep/folder-outline",
                self.folder_name(dir),
                None,
                *count,
                false,
            ),
            ResultRow::File { file, .. } => {
                let f = &self.files[*file];
                let (name, dir) = self.rel(&f.path);
                (file_icon(&name), name, dir, f.count(), true)
            }
            ResultRow::Match { .. } | ResultRow::Source { .. } => {
                unreachable!("a match row is not a header")
            }
        };
        let indent = m.search_result_chevron_x + m.search_result_header_indent * row.depth() as f32;
        self.clickable(outer, row, None).child(
            inner
                .pl(px(indent))
                .pr(px(m.search_badge_right))
                .gap(px(m.tree_icon_gap))
                .child(icon(
                    if collapsed {
                        "expui/general/chevronRight"
                    } else {
                        "expui/general/chevronDown"
                    },
                    m.icon_size,
                    theme.icon_primary,
                ))
                .child(icon(glyph, m.icon_size, theme.icon_primary))
                // A long name is cut off with no ellipsis, as Fleet's.
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_color(theme.list_text)
                        .when(bold, |d| {
                            d.flex_shrink_0().font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(SharedString::from(name)),
                )
                .children(dir.map(|d| {
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_color(theme.list_text_secondary)
                        .child(crate::label::fitted(d))
                }))
                .child(div().flex_1().min_w_0())
                .child(Self::badge(count, theme, m)),
        )
    }

    /// A match's row; `at` is the file's index, the line's in it and the
    /// match's in the line.
    fn match_row(
        &self,
        ix: usize,
        row: &ResultRow,
        at: (usize, usize, usize),
        theme: &Theme,
        m: &Metrics,
    ) -> Stateful<Div> {
        let (file, line, range) = at;
        let (outer, inner) = self.row_frame(ix, row, theme, m);
        let line = &self.files[file].lines[line];
        let x = m.search_result_line_x + m.search_result_line_indent * row.depth() as f32;
        self.clickable(outer, row, None).child(
            inner.pl(px(x)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(theme.list_text)
                    .child(match_label(
                        line,
                        range,
                        theme.interline_match_text,
                        theme.interline_match_bg,
                    )),
            ),
        )
    }

    /// A result row in the tui skin: a header `▾ ◆ name  dir` with its count
    /// at the right end, or a match `├─ 12│ text with the match filled`.
    /// Its id is its place on screen, whether it shows a file or a line, so
    /// the hover gpui keeps per element stays with the pointer when the rows
    /// scroll or fold under it.
    pub fn tui_row(
        &self,
        row: &ResultRow,
        (slot, last): (usize, bool),
        cell: Cell,
        theme: &Theme,
        m: &Metrics,
    ) -> gpui::AnyElement {
        let selected = self.selected == Some(row);
        let base = div()
            .id(ElementId::NamedInteger(self.id.into(), slot as u64))
            .h(px(cell.h))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .when(selected, |d| {
                d.bg(if self.focused {
                    theme.list_bg_focused
                } else {
                    theme.list_bg_selected
                })
            })
            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
            .child(div().w(cell.cols(2 * row.depth())).flex_shrink_0());
        if let ResultRow::Source { file, line, .. } = row {
            return self.tui_source_row(base, row, &self.files[*file], *line, theme, cell);
        }
        let base = self.clickable(base, row, None);
        let mark = |text: &'static str, color| {
            div()
                .w(px(cell.w))
                .flex_shrink_0()
                .text_color(color)
                .child(text)
        };
        if let ResultRow::Match {
            file, line, range, ..
        } = row
        {
            let (number, _) = excerpt::line_number(&self.files[*file], *line);
            let line = &self.files[*file].lines[*line];
            return base
                .child(skin::guides(
                    cell,
                    Vec::new(),
                    last,
                    theme.text_tertiary,
                    *m,
                ))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(theme.line_number)
                        .child(SharedString::from(number)),
                )
                .child(skin::vrule(cell, 1, theme.border, *m))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_color(theme.list_text)
                        .child(match_label(
                            line,
                            *range,
                            theme.search_match_text,
                            theme.search_match_bg,
                        )),
                )
                .into_any_element();
        }
        let collapsed = self.is_collapsed(row);
        let (glyph, glyph_color, name, dir, count) = match row {
            ResultRow::Folder { dir, count, .. } => (
                "▪",
                theme.icon_secondary,
                self.folder_name(dir),
                None,
                *count,
            ),
            ResultRow::File { file, .. } => {
                let f = &self.files[*file];
                let (name, dir) = self.rel(&f.path);
                let (glyph, color) = skin::file_glyph(&name, theme);
                (glyph, color, name, dir, f.count())
            }
            ResultRow::Match { .. } | ResultRow::Source { .. } => unreachable!(),
        };
        base.child(mark(
            if collapsed { "▸" } else { "▾" },
            theme.icon_secondary,
        ))
        // `▾ ◆ name`: a blank cell between the chevron and the glyph, as
        // the Bookmarks and Symbols tools' rows have.
        .child(div().w(px(cell.w)).flex_shrink_0())
        .child(mark(glyph, glyph_color))
        .child(div().w(px(cell.w)).flex_shrink_0())
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.list_text)
                .child(SharedString::from(name)),
        )
        .children(dir.map(|d| {
            div()
                .ml(cell.cols(2))
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.text_tertiary)
                .child(SharedString::from(d))
        }))
        .child(div().flex_1().min_w(px(cell.w)))
        .child(
            div()
                .flex_shrink_0()
                .text_color(theme.text_tertiary)
                .child(SharedString::from(count.to_string())),
        )
        .into_any_element()
    }
}

fn match_label(
    line: &weep_search::LineMatch,
    index: usize,
    color: gpui::Hsla,
    background: gpui::Hsla,
) -> crate::label::Fitted {
    let (text, hit) = line.snippet(&line.ranges[index]);
    let style = HighlightStyle {
        color: Some(color),
        background_color: Some(background),
        ..Default::default()
    };
    crate::label::fitted(text.replace('\t', " "))
        .reveal(hit.clone())
        .highlights([(hit, style)])
}
