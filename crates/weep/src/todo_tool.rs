//! The TODO tool (M12, the common tools; `docs/roadmap.md`, "TODO | A TODO
//! tool on Text Search's engine"): every TODO and FIXME in the comments of
//! the workspace's files, in the Search tool's form. Fleet has no TODO
//! tool, id or key, so the tool, its actions and its setting are WEEP's own
//! (`docs/weep-ids.md`).
//!
//! - The scan is `weep-search`'s `todo` (the Search tool's walk: git's
//!   ignores and `files.exclude` apply, the open documents' unsaved text is
//!   read), on the background executor, cancelled by a newer one. Only a
//!   file with a match is asked for its comments ([`comments_of`]): the
//!   syntax tree's comment nodes where WEEP has a grammar, else the comment
//!   marks of the file's row in the language table, else every match.
//! - It scans the first time the tool is drawn, on its refresh button
//!   (`weep/todo/refresh`), when files are created, moved or deleted, and
//!   when `weep.todo.patterns` changes; an open file edited or saved is
//!   scanned again alone (`workspace/todo.rs`).
//! - Navigation follows Search. Preview leaves focus on the list,
//!   Enter opens the result and Shift+Enter splits the editor.
//! - Nothing found: Fleet's empty tool with a Refresh button.
//!
//! The tui skin: a rule with the counter set in and `[Refresh]` at its right end,
//! the rows as the Search tool's tui rows, the empty state as rows.

use crate::assets::icon;
use crate::empty_state::{EmptyButton, EmptyState};
use crate::rust_tools::ToolShell;
use crate::search_tool::{OpenMatch, OpenMode, Overrides, ResultList, Tree};
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, Entity, EventEmitter, FocusHandle,
    Focusable, SharedString, Task, UniformListScrollHandle, Window,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use weep_search::todo::{
    comment_spans, put_file, scan, CommentMarks, Comments, ScanOptions, TodoPatterns,
};
use weep_search::{counter, FileMatches};
use weep_text::Rope;

/// How long an open file rests after an edit before it is scanned again
/// (estimate, `docs/fleet-probe.md`, "M12: the TODO tool").
const RESCAN_MS: u64 = 300;
/// The tui skin's button on the heading's rule.
const TUI_REFRESH: &str = "[Refresh]";

/// Where a file's TODOs count: in the comments of its syntax tree when
/// WEEP has a grammar for it, else in those its language's comment marks
/// give, else (no known language, or one with no marks) everywhere.
pub fn comments_of(path: &Path, text: &str) -> Comments {
    if let Some(language) = weep_syntax::Language::from_path(path) {
        if let Some(tree) = weep_syntax::SyntaxTree::parse(language, text) {
            return Comments::Spans(tree.comments(text));
        }
    }
    let marks = weep_lang::of_path(path).map(|row| CommentMarks {
        line: row.line_comment,
        block: row.block_comment,
    });
    match marks.filter(|m| !m.is_empty()) {
        Some(marks) => Comments::Spans(comment_spans(text, marks)),
        None => Comments::Everywhere,
    }
}

/// The patterns and the walk's options the settings give for `root`.
fn settings_for(root: &Path, cx: &App) -> (Option<Vec<String>>, ScanOptions) {
    let settings = crate::settings::for_root(cx, root);
    let options = ScanOptions {
        exclude: settings.files_exclude(),
        search_big_files: settings.ff_search_in_big_unindexed_files(),
    };
    (settings.weep_todo_patterns(), options)
}

// The built-in patterns include the rest of the comment. Select just
// the marker so a long task opens at its beginning. Custom matches are exact.
fn mark_tasks<'a>(files: impl IntoIterator<Item = &'a mut FileMatches>, defaults: bool) {
    if !defaults {
        return;
    }
    for file in files {
        for line in &mut file.lines {
            for hit in &mut line.ranges {
                if let Some(len) = line.text[hit.clone()].find(|c: char| !c.is_alphabetic()) {
                    hit.end = hit.start + len;
                }
            }
        }
    }
}

pub struct TodoTool {
    shell: ToolShell,
    root: PathBuf,
    files: Vec<FileMatches>,
    total: usize,
    /// The patterns of the last scan, for one file's rescan.
    patterns: Option<Arc<TodoPatterns>>,
    options: Arc<ScanOptions>,
    /// `weep.todo.patterns` as last read, to notice a change.
    setting: Option<Vec<String>>,
    /// The first scan was asked for (the tool was drawn).
    started: bool,
    /// Results from documents edited after a full scan took its snapshot.
    during_scan: Option<HashMap<PathBuf, Option<FileMatches>>>,
    error: Option<String>,
    generation: u64,
    cancel: Arc<AtomicBool>,
    /// One file's rescan waiting for the edits to rest, by path.
    rescans: HashMap<PathBuf, Task<()>>,
    tree: Tree,
    overrides: Overrides,
    scroll: UniformListScrollHandle,
    tui_scroll: RowScroll,
    reveal_row: Option<usize>,
}

impl EventEmitter<OpenMatch> for TodoTool {}

impl Focusable for TodoTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// Nothing found (WEEP's words: Fleet has no such tool).
fn nothing(cx: &mut Context<TodoTool>) -> EmptyState {
    let this = cx.weak_entity();
    EmptyState {
        icon: "expui/toolwindows/todo",
        // `□`: the tui font has no `☐` (rule 3).
        glyph: "□",
        title: "No TODO items",
        description: "TODO and FIXME comments in the workspace's files are listed here",
        button: Some(EmptyButton {
            id: "todo-refresh-empty",
            label: "Refresh",
            chord: crate::keymap::hint_for(cx, "weep/todo/refresh"),
            on_click: Rc::new(move |_, cx| {
                let _ = this.update(cx, |this, cx| this.refresh(cx));
            }),
        }),
    }
}

impl TodoTool {
    pub fn new(root: PathBuf, overrides: Overrides, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<crate::settings::AppSettings>(|this, cx| {
            if !this.started {
                return;
            }
            let (setting, options) = settings_for(&this.root, cx);
            if setting != this.setting || options != *this.options {
                this.refresh(cx);
            }
        })
        .detach();
        TodoTool {
            shell: ToolShell::new(cx),
            root,
            files: Vec::new(),
            total: 0,
            patterns: None,
            setting: None,
            started: false,
            during_scan: None,
            options: Arc::default(),
            error: None,
            generation: 0,
            cancel: Arc::default(),
            rescans: HashMap::new(),
            tree: Tree::default(),
            overrides,
            scroll: UniformListScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal_row: None,
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    pub fn started(&self) -> bool {
        self.started
    }

    /// Scans the whole workspace again; one still running is cancelled.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.started = true;
        self.generation += 1;
        self.cancel.store(true, Ordering::Relaxed);
        self.rescans.clear();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        let (setting, options) = settings_for(&self.root, cx);
        self.setting = setting;
        let options = Arc::new(options);
        self.options = options.clone();
        let patterns = match TodoPatterns::from_setting(self.setting.as_deref()) {
            Ok(p) => Arc::new(p),
            Err(message) => {
                self.error = Some(message);
                self.files.clear();
                self.total = 0;
                self.patterns = None;
                self.during_scan = None;
                self.tree.rows.clear();
                self.reveal_row = None;
                cx.notify();
                return;
            }
        };
        self.error = None;
        self.patterns = Some(patterns.clone());
        self.during_scan = Some(HashMap::new());
        let root = self.root.clone();
        let overrides = (self.overrides)(cx);
        let generation = self.generation;
        let defaults = self.setting.is_none();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let mut files = scan(
                        &root,
                        &patterns,
                        &options,
                        &|path| overrides.get(path).map(ToString::to_string),
                        &comments_of,
                        &|| cancel.load(Ordering::Relaxed),
                    )?;
                    mark_tasks(&mut files, defaults);
                    Some(files)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(mut files) = found else { return };
                if this.generation != generation {
                    return;
                }
                let location = this.tree.location(&this.files);
                if let Some(changes) = this.during_scan.take() {
                    for (path, found) in changes {
                        put_file(&mut files, &path, found);
                    }
                }
                this.files = files;
                this.rebuild(location);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// An open file was edited or saved: it alone is scanned again once
    /// its edits rest, with `text` (its document's).
    pub fn file_changed(&mut self, path: PathBuf, text: Rope, cx: &mut Context<Self>) {
        if !path.starts_with(&self.root) {
            return;
        }
        let Some(patterns) = self.patterns.clone() else {
            return;
        };
        let generation = self.generation;
        let defaults = self.setting.is_none();
        let key = path.clone();
        let root = self.root.clone();
        let options = self.options.clone();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(RESCAN_MS))
                .await;
            let scanned = path.clone();
            let found = cx
                .background_spawn(async move {
                    let mut file = options.scan_open(
                        &root,
                        &patterns,
                        &path,
                        || text.to_string(),
                        &comments_of,
                    );
                    mark_tasks(&mut file, defaults);
                    file
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.rescans.remove(&scanned);
                if let Some(changes) = &mut this.during_scan {
                    changes.insert(scanned, found);
                    return;
                }
                let location = this.tree.location(&this.files);
                put_file(&mut this.files, &scanned, found);
                this.rebuild(location);
                cx.notify();
            });
        });
        self.rescans.insert(key, task);
    }

    fn rebuild(&mut self, location: Option<crate::search_tool::Location>) {
        self.total = self.files.iter().map(FileMatches::count).sum();
        self.tree.rebuild(&self.files, &self.root, location);
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        self.reveal_row = self.tree.cursor();
        cx.notify();
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        self.reveal(cx);
        if let Some(target) = self.tree.target(&self.files, OpenMode::Preview) {
            cx.emit(target);
        }
    }

    fn activate(&mut self, mode: OpenMode, cx: &mut Context<Self>) {
        if let Some(target) = self.tree.activate(&self.files, &self.root, mode) {
            cx.emit(target);
        }
        self.reveal(cx);
    }

    fn result_list(&self, focused: bool, entity: Entity<Self>) -> ResultList<'_> {
        ResultList {
            id: "todo-row",
            root: &self.root,
            files: &self.files,
            short_folders: &[],
            collapsed: &self.tree.collapsed,
            selected: self.tree.selected(),
            occurrence: 0,
            tab_size: weep_text::TAB_WIDTH,
            focused,
            on_click: Rc::new(move |row, _, event, window, cx| {
                entity.update(cx, |this, cx| {
                    let Some(ix) = this.tree.rows.iter().position(|r| *r == row) else {
                        return;
                    };
                    this.tree.select(ix);
                    this.shell.focus_handle().focus(window, cx);
                    this.activate(OpenMode::click(event), cx);
                })
            }),
        }
    }

    /// The counter: a pattern's error, or the Search tool's words once a
    /// scan has landed.
    fn counter(&self, theme: &Theme) -> (SharedString, gpui::Hsla) {
        if let Some(err) = &self.error {
            return (err.clone().into(), theme.text_dangerous);
        }
        if self.during_scan.is_some() {
            return ("Scanning…".into(), theme.line_number);
        }
        (
            counter(self.total, self.files.len()).into(),
            theme.line_number,
        )
    }
}

impl crate::list::ListKeys for TodoTool {
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.tree.rows.len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.tree.cursor()
    }
    fn list_page(&self, window: &Window, cx: &App) -> usize {
        if Skin::current(cx) == Skin::Tui {
            return self.shell.tui_grid().1.saturating_sub(1).max(1);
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
        self.tree.branch(&self.files, &self.root, false);
        self.reveal(cx);
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.tree.branch(&self.files, &self.root, true);
        self.preview(cx);
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(OpenMode::Open, cx);
    }
    fn list_alternative_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(OpenMode::Split, cx);
    }
    fn list_select(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.activate(OpenMode::Preview, cx);
    }
}

impl Render for TodoTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The first scan waits for the tool to be shown.
        if !self.started {
            self.refresh(cx);
        }
        let root = crate::list::keys(self.shell.list_root("TodoTool", cx), cx);
        let empty = self.during_scan.is_none() && self.error.is_none() && self.files.is_empty();
        if empty {
            let state = self.shell.empty(nothing(cx), cx);
            return root.child(state);
        }
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(window, cx)
        } else {
            self.render_fleet(window, cx)
        };
        root.child(body)
    }
}

impl TodoTool {
    /// The Search tool's counter row and result list, the refresh button
    /// where its sliders button is.
    fn render_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_search(window, cx);
        let (counter, counter_color) = self.counter(&theme);
        let refresh = div()
            .id("todo-refresh")
            .size(px(m.search_sliders_button))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.button_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.ghost_hovered))
            .tooltip(Tooltip::text("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
            .child(icon(
                "expui/general/refresh",
                m.icon_size,
                theme.icon_primary,
            ));
        let compact = (self.error.is_none() && self.during_scan.is_none()).then(|| {
            let noun = if self.total == 1 { "result" } else { "results" };
            SharedString::from(format!("{} {noun}", self.total))
        });
        let counter_row = div()
            .mt(px(m.search_counter_top))
            .h(px(m.search_counter_row))
            .pl(px(m.panel_pad_x - m.search_tool_chevron_x))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .id("todo-count")
                    .mr(px(m.panel_pad_x))
                    .text_color(counter_color)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .tooltip(Tooltip::text(counter.clone()))
                    .child(crate::label::fitted(counter).compact(compact)),
            )
            .child(refresh);
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let base = self.scroll.0.borrow().base_handle.clone();
        if let Some(row) = self.reveal_row.take() {
            self.scroll
                .scroll_to_item(row, gpui::ScrollStrategy::Nearest);
        }
        let row_theme = theme.clone();
        let list = uniform_list("todo-results", self.tree.rows.len(), move |range, _, cx| {
            let this = entity.read(cx);
            let list = this.result_list(focused, entity.clone());
            range
                .map(|ix| list.task_row(ix, &this.tree.rows[ix], &row_theme, &m))
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .child(
                div()
                    .flex_shrink_0()
                    .pl(px(m.search_tool_chevron_x))
                    .pr(px(m.panel_pad_x))
                    .child(counter_row),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mt(px(m.search_results_top))
                    .px(px(m.panel_pad_x))
                    .overflow_hidden()
                    .when(cfg!(windows), |d| {
                        d.line_height(theme.search_line_height(window))
                    })
                    .when(!self.tree.rows.is_empty(), |d| {
                        d.child(list)
                            .child(crate::scrollbar::top_fade(&base, &theme, &m))
                            .child(crate::scrollbar::scrollbar(
                                "todo-scrollbar",
                                &base,
                                m.scrollbar_thumb,
                                &theme,
                                &m,
                            ))
                    }),
            )
            .into_any_element()
    }

    /// A rule with the counter set in and `[Refresh]` at its right end (the
    /// Problems tool's `[Sort]`: the tui font has no `↻`, rule 3), then the
    /// rows that fit, moved by whole rows.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let (cols, fit) = self.shell.tui_grid();
        let (counter, counter_color) = self.counter(&theme);
        let refresh = div()
            .id("todo-refresh")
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
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
            .child(TUI_REFRESH);
        let heading = skin::section(
            cell,
            cols,
            if counter.is_empty() {
                Vec::new()
            } else {
                let counter = skin::section_title(&counter, cols, Cell::text_cols(TUI_REFRESH));
                vec![skin::title(counter, counter_color)]
            },
            theme.border,
            theme.island_background,
            m,
        )
        .child(refresh);
        let all_rows = &self.tree.rows;
        let total = all_rows.len();
        let visible = if fit == 0 {
            total
        } else {
            fit.saturating_sub(1).max(1)
        };
        let reveal = self.reveal_row.take();
        crate::file_tree::reveal_rows(&mut self.tui_scroll, reveal, total, visible);
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let bar = {
            let entity = cx.entity();
            self.shell
                .tui_bars()
                .add(top, visible, total, move |to, cx| {
                    entity.update(cx, |this, cx| {
                        this.tui_scroll.top = to;
                        cx.notify();
                    })
                })
        };
        let list = self.result_list(self.shell.focus_handle().is_focused(window), cx.entity());
        let rows: Vec<AnyElement> = all_rows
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
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(heading)
            .child(
                div()
                    .id("todo-results")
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
                    .child(bar)
                    .children(rows),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_markers_open_at_the_label_and_custom_patterns_keep_their_range() {
        let path = Path::new("x.rs");
        let text = "/* Январь: FiXmE — include the store. */ let n = 1; // Todo: count\n";
        let selected = |patterns, defaults| {
            let mut file =
                weep_search::todo::scan_file(&patterns, path, text, &comments_of).unwrap();
            mark_tasks([&mut file], defaults);
            let line = &file.lines[0];
            line.ranges
                .iter()
                .map(|r| line.text[r.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(selected(TodoPatterns::default(), true), ["FiXmE", "Todo"]);
        let numbered = TodoPatterns::new(&["Todo: count".into()]).unwrap();
        assert_eq!(selected(numbered, false), ["Todo: count"]);
    }

    fn kept(path: &str, text: &str) -> Vec<String> {
        let patterns = TodoPatterns::default();
        weep_search::todo::scan_text(&patterns, text, &comments_of(Path::new(path), text))
            .into_iter()
            .map(|l| l.text.trim().to_string())
            .collect()
    }

    /// A grammar's tree, else the row's marks, else every match.
    #[test]
    fn a_files_comments_come_from_what_weep_knows_of_its_language() {
        let rust = "// TODO a\nfn todo() { let s = \"TODO\"; } /* FIXME b */\n";
        assert_eq!(
            kept("src/x.rs", rust),
            ["// TODO a", "fn todo() { let s = \"TODO\"; } /* FIXME b */"]
        );
        assert_eq!(
            kept("x.ts", "const todo = 'TODO'; // fixme\n"),
            ["const todo = 'TODO'; // fixme"]
        );
        assert!(kept("x.ts", "const todo = 'TODO';\n").is_empty());
        assert_eq!(kept("Cargo.toml", "a = \"TODO\" # TODO\n").len(), 1);
        assert_eq!(kept("q.sql", "select 'todo'; -- TODO\n").len(), 1);
        assert_eq!(
            kept("README.md", "TODO prose\n<!-- TODO -->\n"),
            ["<!-- TODO -->"]
        );
        // JSON has no comments: none counts.
        assert!(kept("package.json", "{\"todo\": \"TODO\"}\n").is_empty());
        // No grammar and no marks, or no known language: every match.
        assert_eq!(kept("t.csv", "id,todo\n").len(), 1);
        assert_eq!(kept("notes.txt", "TODO one\nfixme two\n").len(), 2);
    }
}
