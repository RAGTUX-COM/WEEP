//! The Problems tool (M12, the common tools): every problem WEEP knows in
//! the workspace, by file. What it lists is [`crate::problem_store`]'s
//! (the servers' publishes for files open or not, the open documents' own
//! problems, the last build's messages, one problem once);
//! `workspace/problems.rs` fills it and answers [`ProblemsEvent`].
//!
//! - The header counts the problems as the problems widget's header does:
//!   a tag per kind in the widget's colours ("2 errors", "1 warning",
//!   "3 weak warnings", infos among the last). A click on the warnings'
//!   or the weak warnings' tag takes its kind out of the list or puts it
//!   back (the filter; errors cannot be hidden, as in both IDEs probed);
//!   a kind left out keeps its count, without the tag's fill. Then three
//!   buttons, the first two after RustRover's Problems window
//!   (`rust-rover-probe/reports/live-editor.md`, 1.7: "eye (view options),
//!   preview toggle"; behaviour only, the icons the expui set's, the words
//!   and the place in the header WEEP's): Show, a menu of the kinds listed
//!   (Warnings, Weak Warnings, and a proofreader's Grammar Errors, Typos
//!   and Style Suggestions while it reports any); Editor Preview, which
//!   puts the selected problem's file beside the list at its line (under
//!   it where the tool is tall and narrow), read-only; and the sliders
//!   button with the widget's "Sort by" menu (Line Number, Severity), the
//!   same choice.
//! - A file's row: the chevron, the file's icon and name, its folder under
//!   the workspace in the secondary colour, and how many problems of it
//!   are listed. A problem's row: the widget's outline icon of its
//!   severity, or for a proofreader's problem the icon the editor's
//!   counters give its kind (grammar error, typo, style suggestion:
//!   `editor/corner.rs`), the message on one line, who reports it (`rustc E0308`) in
//!   the secondary colour, and `:line:column` at the right. The whole
//!   message is the row's tooltip.
//! - A click selects a row (both IDEs: a click selects only); Enter or a
//!   double click goes to a problem's place, or folds a file, as a click
//!   on its chevron does. Up and Down move, Left closes a file or goes to
//!   it, Right opens it.
//!
//! The tool starts nothing: it reads what the servers, checks and builds
//! already running have sent (rule 4 of admission), and with none shows
//! Fleet's empty tool. Fleet 1.48 has no such tool (its `actions.txt` has
//! `editor/go-to-next-problem` and the widget alone; the "Problems Panel"
//! in its documentation is rust-analyzer's own text): the rows are the
//! Breakpoints and Debug tools' tree rows, the tags and icons the problems
//! widget's, the layout and words estimates (`docs/fleet-probe.md`, M12).

use crate::assets::{file_icon, icon};
use crate::document::Severity;
use crate::editor::corner::kind_icon;
use crate::editor::problems::{one_line, problem_sort, severity_glyph_text};
use crate::editor::EditorView;
use crate::empty_state::EmptyState;
use crate::git_tool::tui_list;
use crate::label::fitted;
use crate::problem_store::{
    file_label, rows, show_rows, Counts, Entry, FileProblems, Filter, Kind, Row, Shown,
};
use crate::rust_tools::{header_form, measure_width, HeaderForm, ToolShell};
use crate::scrollbar::scrollbar;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    canvas, div, point, prelude::*, px, uniform_list, AnyElement, App, Bounds, Context, ElementId,
    Entity, EventEmitter, FocusHandle, Focusable, Hsla, Pixels, Point, Render, SharedString,
    UniformListScrollHandle, Window,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

/// What the tool asks of the workspace.
#[derive(Clone, Debug)]
pub enum ProblemsEvent {
    /// Go to the 0-based `line` and `column` of `path`.
    Open {
        path: PathBuf,
        line: u32,
        column: u32,
    },
    /// The "Sort by" menu, its top right corner at `at`.
    SortMenu { at: Point<Pixels> },
    /// The Show menu, its top right corner at `at`: `rows` with whether
    /// each is listed.
    ShowMenu {
        at: Point<Pixels>,
        rows: Vec<(Shown, bool)>,
    },
}

/// A row's identity through a new list: its file, and for a problem its
/// place and words.
type RowKey = (PathBuf, Option<(u32, u32, String)>);

pub struct ProblemsTool {
    shell: ToolShell,
    /// The workspace's folder.
    root: PathBuf,
    files: Rc<Vec<FileProblems>>,
    counts: Counts,
    filter: Filter,
    /// The files whose problems are folded away.
    collapsed: HashSet<PathBuf>,
    selected: usize,
    scroll: UniformListScrollHandle,
    tui_scroll: RowScroll,
    reveal: bool,
    /// Where the sliders button was last laid out, for its menu.
    sort_anchor: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The same for the Show button.
    show_anchor: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The fleet skin's width as last laid out, for the header's form.
    width: Rc<std::cell::Cell<f32>>,
    /// Editor Preview is on.
    previewing: bool,
    /// The preview: the file it shows and its read-only view.
    preview: Option<(PathBuf, Entity<EditorView>)>,
    /// The place the preview was last taken to; it moves only when the
    /// selected row names another (its scroll is the user's meanwhile).
    preview_place: Option<(PathBuf, u32, u32)>,
    /// How the preview reads a file (`Workspace::open_document_fn`).
    open_document: Option<crate::goto::OpenDocument>,
    /// The list's and the preview's room as last laid out: wide, the
    /// preview is beside the list, else under it.
    body_bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
}

/// Whether the preview lies beside the list (else under it) in a body
/// `width` by `height`: beside while each half is wider than it is tall
/// would be stacked, so a bottom panel splits left and right and a side
/// panel top and bottom. Before the first layout (no size): beside.
fn preview_beside(width: f32, height: f32) -> bool {
    width <= 0. || height <= 0. || width >= height
}

/// The tui skin: the list's columns of `cols` with the preview beside it
/// (one column between them), or none where there is no room for both.
fn tui_preview_cols(cols: usize) -> Option<(usize, usize)> {
    const LEAST: usize = 24;
    let list = cols.saturating_sub(1) / 2;
    let preview = cols.saturating_sub(1 + list);
    (list >= LEAST && preview >= LEAST).then_some((list, preview))
}

/// The header's three buttons in the tui skin: the word, the glyph.
const TUI_WORDS: [&str; 3] = ["[Show]", "[Preview]", "[Sort]"];
const TUI_GLYPHS: [&str; 3] = ["[◉]", "[◫]", "[≡]"];
const TUI_BARE: [&str; 3] = ["◉", "◫", "≡"];

/// The tui header's form in `cols` cells, whichever is the widest that
/// fits: whether the counts keep their words (else `✗ 2`), and the
/// buttons. `words` and `short` are the counts' cells, the two after each
/// included; a blank cell stands at the row's ends and before each button.
fn tui_header_form(cols: usize, words: usize, short: usize) -> (bool, &'static [&'static str; 3]) {
    let fits = |counts: usize, buttons: &[&str; 3]| {
        let buttons: usize = buttons.iter().map(|b| 1 + Cell::text_cols(b)).sum();
        1 + counts + buttons < cols
    };
    // Before the first layout nothing is known: the ordinary form.
    if cols == 0 || fits(words, &TUI_WORDS) {
        (true, &TUI_WORDS)
    } else if fits(words, &TUI_GLYPHS) {
        (true, &TUI_GLYPHS)
    } else if fits(short, &TUI_GLYPHS) {
        (false, &TUI_GLYPHS)
    } else {
        (false, &TUI_BARE)
    }
}

/// A kind's glyph in the tui header's short counts.
fn kind_glyph(kind: Kind) -> &'static str {
    severity_glyph_text(match kind {
        Kind::Error => Severity::Error,
        Kind::Warning => Severity::Warning,
        Kind::Other => Severity::Weak,
    })
}

impl EventEmitter<ProblemsEvent> for ProblemsTool {}

impl Focusable for ProblemsTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// The tool with no problem to list. The title is the words of Fleet's
/// status badge on a clean file ("No problems found").
fn nothing() -> EmptyState {
    EmptyState {
        icon: "weep/check",
        glyph: "✓",
        title: "No problems found",
        description: "Problems that language servers, checks and builds report in the workspace are listed here",
        button: None,
    }
}

/// A kind's tag in the problems widget's colours: fill, hovered fill, text.
fn tag_colors(kind: Kind, theme: &Theme) -> (Hsla, Hsla, Hsla) {
    match kind {
        Kind::Error => (
            theme.problems_error_tag_bg,
            theme.problems_error_tag_bg_hovered,
            theme.problems_error_tag_text,
        ),
        Kind::Warning => (
            theme.problems_warning_tag_bg,
            theme.problems_warning_tag_bg_hovered,
            theme.problems_warning_tag_text,
        ),
        Kind::Other => (
            theme.problems_weak_tag_bg,
            theme.problems_weak_tag_bg,
            theme.problems_weak_tag_text,
        ),
    }
}

/// The tui skin's colour of a severity's glyph (the widget's icons').
fn glyph_color(severity: Severity, theme: &Theme) -> Hsla {
    match severity {
        Severity::Error => theme.icon_red,
        Severity::Warning => theme.icon_yellow,
        Severity::Weak => theme.icon_secondary,
        Severity::Info => theme.icon_blue,
    }
}

impl ProblemsTool {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        ProblemsTool {
            shell: ToolShell::new(cx),
            root,
            files: Rc::new(Vec::new()),
            counts: Counts::default(),
            filter: Filter::default(),
            collapsed: HashSet::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal: false,
            sort_anchor: Default::default(),
            show_anchor: Default::default(),
            width: Default::default(),
            previewing: false,
            preview: None,
            preview_place: None,
            open_document: None,
            body_bounds: Default::default(),
        }
    }

    /// How the preview reads a file; the workspace hands it over again
    /// when its open documents change.
    pub fn set_open_documents(&mut self, open: crate::goto::OpenDocument) {
        self.open_document = Some(open);
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.previewing = !self.previewing;
        if !self.previewing {
            self.drop_preview();
        }
        cx.notify();
    }

    fn drop_preview(&mut self) {
        self.preview = None;
        self.preview_place = None;
    }

    /// Shows the selected row's place in the preview: a problem's line
    /// and column, a file's start. The view stays, with its scroll, while
    /// the row names the same place.
    fn update_preview(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        if !self.previewing {
            return;
        }
        let place = match rows.get(self.selected) {
            Some(Row::File { file, .. }) => self.files.get(*file).map(|f| (f.path.clone(), 0, 0)),
            Some(Row::Problem { file, entry }) => self.files.get(*file).and_then(|f| {
                let e = f.entries.get(*entry)?;
                Some((f.path.clone(), e.line, e.column))
            }),
            None => None,
        };
        let Some((path, line, column)) = place else {
            self.drop_preview();
            return;
        };
        let editor = match &self.preview {
            Some((p, e)) if *p == path => e.clone(),
            _ => {
                self.preview_place = None;
                let document = self.open_document.clone().and_then(|open| open(&path, cx));
                let Some(document) = document else {
                    self.drop_preview();
                    return;
                };
                let wash = cx.global::<Theme>().interline_match_bg.opacity(0.4);
                let editor = cx.new(|cx| {
                    let mut e = EditorView::new(document, cx);
                    e.read_only = true;
                    e.bare = true;
                    e.line_wash = Some(wash);
                    e
                });
                self.preview = Some((path.clone(), editor.clone()));
                editor
            }
        };
        let place = (path, line, column);
        if self.preview_place.as_ref() == Some(&place) {
            return;
        }
        self.preview_place = Some(place);
        editor.update(cx, |e, cx| e.goto(line as usize, column as usize, cx));
    }

    /// The Show menu under its button, the right edges level.
    fn show_menu(&mut self, cx: &mut Context<Self>) {
        let b = self.show_anchor.get();
        let at = point(b.origin.x + b.size.width, b.origin.y + b.size.height);
        let rows = show_rows(&self.files)
            .into_iter()
            .map(|row| (row, self.filter.shows_row(row)))
            .collect();
        cx.emit(ProblemsEvent::ShowMenu { at, rows });
    }

    /// The Show menu's row was chosen: its kind leaves the list or comes
    /// back.
    pub fn toggle_shown(&mut self, row: Shown, cx: &mut Context<Self>) {
        let sort = problem_sort(cx);
        let key = self.key_of(self.selected, sort);
        self.filter.toggle_row(row);
        let now = self.rows(sort);
        let kept = key.and_then(|key| {
            (0..now.len()).find(|&ix| self.key_in(&now, ix).as_ref() == Some(&key))
        });
        self.selected = kept.unwrap_or(0);
        self.reveal = true;
        cx.notify();
    }

    /// The focus, the tui grid and the tui scroll bars (`rust_tools.rs`).
    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    /// The workspace's problems, read again: the selected row stays on
    /// its problem (or its file) where that is still listed.
    pub fn set_files(&mut self, files: Vec<FileProblems>, cx: &mut Context<Self>) {
        if *self.files == files {
            return;
        }
        let sort = problem_sort(cx);
        let key = self.key_of(self.selected, sort);
        self.counts = Counts::of(&files);
        // A file without problems any more is open again when it has some.
        self.collapsed
            .retain(|path| files.iter().any(|f| f.path == *path));
        self.files = Rc::new(files);
        let now = self.rows(sort);
        let kept = key.and_then(|key| {
            (0..now.len()).find(|&ix| self.key_in(&now, ix).as_ref() == Some(&key))
        });
        self.selected = kept.unwrap_or(self.selected.min(now.len().saturating_sub(1)));
        cx.notify();
    }

    fn rows(&self, sort: crate::editor::problems::ProblemSort) -> Vec<Row> {
        rows(&self.files, self.filter, sort, &self.collapsed)
    }

    fn key_of(&self, ix: usize, sort: crate::editor::problems::ProblemSort) -> Option<RowKey> {
        self.key_in(&self.rows(sort), ix)
    }

    fn key_in(&self, rows: &[Row], ix: usize) -> Option<RowKey> {
        Some(match rows.get(ix)? {
            Row::File { file, .. } => (self.files[*file].path.clone(), None),
            Row::Problem { file, entry } => {
                let f = &self.files[*file];
                let e = &f.entries[*entry];
                (f.path.clone(), Some((e.line, e.column, e.message.clone())))
            }
        })
    }

    fn toggle_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let sort = problem_sort(cx);
        let key = self.key_of(self.selected, sort);
        self.filter.toggle(kind);
        let now = self.rows(sort);
        let kept = key.and_then(|key| {
            (0..now.len()).find(|&ix| self.key_in(&now, ix).as_ref() == Some(&key))
        });
        self.selected = kept.unwrap_or(0);
        self.reveal = true;
        cx.notify();
    }

    fn toggle_file(&mut self, file: usize, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(file).map(|f| f.path.clone()) else {
            return;
        };
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        cx.notify();
    }

    fn open(&mut self, file: usize, entry: usize, cx: &mut Context<Self>) {
        let Some(f) = self.files.get(file) else {
            return;
        };
        let Some(e) = f.entries.get(entry) else {
            return;
        };
        cx.emit(ProblemsEvent::Open {
            path: f.path.clone(),
            line: e.line,
            column: e.column,
        });
    }

    /// A click selects (both IDEs probed: a click selects only, Enter
    /// opens); the second of a double click does what Enter does. A click
    /// on a file's chevron folds it.
    fn click(&mut self, ix: usize, count: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows(problem_sort(cx)).get(ix).cloned() else {
            return;
        };
        self.selected = ix;
        if count >= 2 {
            match row {
                Row::File { file, .. } => self.toggle_file(file, cx),
                Row::Problem { file, entry } => self.open(file, entry, cx),
            }
        }
        cx.notify();
    }

    fn sort_menu(&mut self, cx: &mut Context<Self>) {
        // Under the button, the menu's right edge on the button's (the
        // widget's menu hangs 3.5 under its own).
        let b = self.sort_anchor.get();
        let at = point(b.origin.x + b.size.width, b.origin.y + b.size.height);
        cx.emit(ProblemsEvent::SortMenu { at });
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.reveal = true;
        cx.notify();
    }

    fn right(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(problem_sort(cx));
        match rows.get(self.selected) {
            Some(Row::File {
                file, open: false, ..
            }) => self.toggle_file(*file, cx),
            Some(Row::File { open: true, .. }) => {
                self.select((self.selected + 1).min(rows.len().saturating_sub(1)), cx)
            }
            _ => {}
        }
    }

    fn left(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(problem_sort(cx));
        match rows.get(self.selected) {
            Some(Row::File {
                file, open: true, ..
            }) => self.toggle_file(*file, cx),
            Some(Row::Problem { file, .. }) => {
                let own = rows
                    .iter()
                    .position(|r| matches!(r, Row::File { file: f, .. } if f == file));
                if let Some(at) = own {
                    self.select(at, cx);
                }
            }
            _ => {}
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.rows(problem_sort(cx)).get(self.selected) {
            Some(Row::File { file, .. }) => self.toggle_file(*file, cx),
            Some(Row::Problem { file, entry }) => self.open(*file, *entry, cx),
            None => {}
        }
    }
}

impl crate::list::ListKeys for ProblemsTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::uniform_page(&self.scroll, cx.global::<Metrics>().tree_row_height, cx)
    }
    fn list_len(&mut self, cx: &mut Context<Self>) -> usize {
        self.rows(problem_sort(cx)).len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        Some(self.selected)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.select(ix, cx);
    }
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.left(cx);
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.right(cx);
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm(cx);
    }
}

impl Render for ProblemsTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows(problem_sort(cx));
        if self.selected >= rows.len() {
            self.selected = rows.len().saturating_sub(1);
        }
        self.update_preview(&rows, cx);
        let root = crate::list::keys(self.shell.list_root("ProblemsTool", cx), cx);
        if self.counts.total() == 0 {
            let empty = self.shell.empty(nothing(), cx);
            return root.child(empty);
        }
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(rows, window, cx)
        } else {
            self.render_fleet(rows, window, cx)
        };
        root.child(body)
    }
}

/// What a row's click and its drawing need, shared with the list's rows.
struct RowContext {
    files: Rc<Vec<FileProblems>>,
    root: PathBuf,
    selected: usize,
    focused: bool,
    theme: Theme,
    m: Metrics,
    entity: gpui::Entity<ProblemsTool>,
}

/// A problem's tooltip: the whole message, then who reports it.
fn tooltip_of(e: &Entry) -> String {
    let origin = e.origin();
    if origin.is_empty() {
        e.message.trim_end().to_string()
    } else {
        format!("{}\n{origin}", e.message.trim_end())
    }
}

fn fleet_row(ix: usize, row: &Row, c: &RowContext) -> AnyElement {
    let (theme, m) = (&c.theme, &c.m);
    let is_selected = ix == c.selected;
    let click = c.entity.clone();
    let outer = div()
        .id(ElementId::NamedInteger("problems-row".into(), ix as u64))
        .h(px(m.tree_row_height))
        .w_full()
        .flex_shrink_0()
        .py(px(m.tree_row_inset))
        .on_click(move |e, _, cx| {
            let count = e.click_count();
            click.update(cx, |this, cx| this.click(ix, count, cx));
        });
    let inner = div()
        .size_full()
        .pr(px(m.debug_row_pad))
        .flex()
        .items_center()
        .gap(px(m.debug_chevron_gap))
        .rounded(px(m.tree_row_radius))
        .cursor_pointer()
        .whitespace_nowrap()
        .overflow_hidden()
        .when(is_selected && c.focused, |d| d.bg(theme.list_bg_focused))
        .when(is_selected && !c.focused, |d| d.bg(theme.list_bg_selected))
        .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)));
    let secondary = |text: String| {
        div()
            .flex_shrink_0()
            .text_color(theme.list_text_secondary)
            .child(SharedString::from(text))
    };
    match row {
        Row::File { file, count, open } => {
            let f = &c.files[*file];
            let (name, folder) = file_label(&f.path, &c.root);
            let chevron = if *open {
                "expui/general/chevronDown"
            } else {
                "expui/general/chevronRight"
            };
            let fold = c.entity.clone();
            let file = *file;
            outer
                .child(
                    inner
                        .pl(px(m.debug_row_pad))
                        .child(
                            div()
                                .id(ElementId::NamedInteger(
                                    "problems-chevron".into(),
                                    ix as u64,
                                ))
                                .size(px(m.icon_size))
                                .flex_shrink_0()
                                .child(icon(chevron, m.icon_size, theme.icon_primary))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    fold.update(cx, |this, cx| {
                                        this.selected = ix;
                                        this.toggle_file(file, cx);
                                    });
                                }),
                        )
                        .child(icon(file_icon(&name), m.icon_size, theme.icon_primary))
                        .child(
                            // The folder's box is what is left of the row
                            // (its basis is nothing), so the name is cut
                            // only once the folder is gone.
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .text_color(theme.list_text)
                                .child(fitted(name)),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .overflow_hidden()
                                .text_color(theme.list_text_secondary)
                                .child(fitted(folder).vanishing()),
                        )
                        .child(secondary(count.to_string())),
                )
                .into_any_element()
        }
        Row::Problem { file, entry } => {
            let e = &c.files[*file].entries[*entry];
            let origin = e.origin();
            outer
                .tooltip(Tooltip::text(tooltip_of(e)))
                .child(
                    inner
                        // Under the file's name: past the chevron.
                        .pl(px(m.debug_row_pad + m.debug_indent))
                        .child(kind_icon(e.shown_kind(), theme, m))
                        .child(
                            // The place always; who reports it while the
                            // message keeps half of what is left, as the
                            // grid's rows.
                            div()
                                .min_w_0()
                                .flex_1()
                                .flex()
                                .gap(px(m.debug_chevron_gap))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .truncate()
                                        .text_color(theme.list_text)
                                        .child(SharedString::from(one_line(&e.message))),
                                )
                                .when(!origin.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .flex_shrink_0()
                                            .max_w(gpui::relative(0.5))
                                            .overflow_hidden()
                                            .text_color(theme.list_text_secondary)
                                            .child(fitted(origin).vanishing()),
                                    )
                                }),
                        )
                        .child(secondary(e.place())),
                )
                .into_any_element()
        }
    }
}

impl ProblemsTool {
    fn render_fleet(
        &mut self,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let entity = cx.entity();
        if self.reveal {
            self.reveal = false;
            self.scroll
                .scroll_to_item(self.selected, gpui::ScrollStrategy::Nearest);
        }
        let numbers = {
            let tag = |text: &str| {
                let text = theme.ui_text_width(text, window);
                (text + 2. * m.file_status_tag_pad_x).max(m.file_status_size) + m.problems_tag_gap
            };
            let (mut words, mut numbers) = (0., 0.);
            for kind in Kind::ALL {
                let n = self.counts.get(kind);
                if n > 0 {
                    words += tag(&kind.counted(n));
                    numbers += tag(&n.to_string());
                }
            }
            let room = match self.width.get() {
                w if w > 0. => (w - 2. * (m.panel_pad_x + m.debug_section_pad_x)).max(1.),
                _ => 0.,
            };
            let buttons = 3. * m.file_status_size + 2. * m.problems_tag_gap;
            // The spacer between the tags and the buttons has a gap too.
            let gap = m.problems_tag_gap;
            header_form(room, words, numbers, gap, buttons) != HeaderForm::Words
        };
        // The widget's tags (its `box_20`), one per kind that has a
        // problem; a kind the filter leaves out keeps its words without
        // the fill.
        let tags = Kind::ALL
            .into_iter()
            .filter(|kind| self.counts.get(*kind) > 0)
            .map(|kind| {
                let (bg, hovered, text) = tag_colors(kind, &theme);
                let shown = self.filter.shows(kind);
                let counted = kind.counted(self.counts.get(kind));
                // Folded to its number, the tag's words are its tooltip's.
                let tip = match (kind, shown) {
                    (Kind::Error, _) => String::new(),
                    (_, true) => "Hide".to_string(),
                    (_, false) => "Show".to_string(),
                };
                let tip = match (numbers, tip.is_empty()) {
                    (false, _) => tip,
                    (true, true) => counted.clone(),
                    (true, false) => format!("{tip} {counted}"),
                };
                let toggle = entity.clone();
                div()
                    .id(ElementId::NamedInteger("problems-kind".into(), kind as u64))
                    .h(px(m.file_status_size))
                    .min_w(px(m.file_status_size))
                    .flex_shrink_0()
                    .rounded(px(m.file_status_radius))
                    .px(px(m.file_status_tag_pad_x))
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|d| {
                        if shown && kind == Kind::Error {
                            d.bg(bg).text_color(text)
                        } else if shown {
                            d.bg(bg).hover(move |s| s.bg(hovered)).text_color(text)
                        } else {
                            d.hover(|s| s.bg(theme.ghost_hovered))
                                .text_color(theme.text_tertiary)
                        }
                    })
                    .when(!tip.is_empty(), |d| d.tooltip(Tooltip::text(tip)))
                    .when(kind != Kind::Error, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            toggle.update(cx, |this, cx| this.toggle_kind(kind, cx));
                        })
                    })
                    .child(SharedString::from(if numbers {
                        self.counts.get(kind).to_string()
                    } else {
                        counted
                    }))
            });
        // A header button: the widget's sliders button's box, filled while
        // `on`, where it is laid out kept in `anchor` for its menu.
        let button = |id: &'static str,
                      icon_path: &'static str,
                      title: &'static str,
                      on: bool,
                      anchor: Option<Rc<std::cell::Cell<Bounds<Pixels>>>>| {
            div()
                .id(id)
                .relative()
                .size(px(m.file_status_size))
                .flex_shrink_0()
                .rounded(px(m.file_status_radius))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |d| d.bg(theme.problems_weak_tag_bg))
                .hover(|s| s.bg(theme.ghost_hovered))
                .tooltip(Tooltip::text(title))
                .children(anchor.map(|anchor| {
                    canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .size_full()
                }))
                .child(icon(
                    icon_path,
                    m.icon_size,
                    if on {
                        theme.icon_primary
                    } else {
                        theme.icon_secondary
                    },
                ))
        };
        let (show, preview, sort) = (entity.clone(), entity.clone(), entity.clone());
        let header = div()
            .flex_shrink_0()
            .h(px(m.breakpoints_header))
            .mt(px(m.breakpoints_top))
            .mx(px(m.panel_pad_x))
            .pl(px(m.debug_section_pad_x))
            .pr(px(m.debug_section_pad_x))
            .flex()
            .items_center()
            .gap(px(m.problems_tag_gap))
            .overflow_hidden()
            .children(tags)
            .child(div().flex_1())
            .child(
                button(
                    "problems-show",
                    "expui/general/show",
                    "Show",
                    false,
                    Some(self.show_anchor.clone()),
                )
                .on_click(move |_, _, cx| show.update(cx, |this, cx| this.show_menu(cx))),
            )
            .child(
                button(
                    "problems-preview",
                    "expui/general/splitVertically",
                    "Editor Preview",
                    self.previewing,
                    None,
                )
                .on_click(move |_, _, cx| preview.update(cx, |this, cx| this.toggle_preview(cx))),
            )
            .child(
                button(
                    "problems-sort",
                    "weep/sliders",
                    "Sort by",
                    false,
                    Some(self.sort_anchor.clone()),
                )
                .on_click(move |_, _, cx| sort.update(cx, |this, cx| this.sort_menu(cx))),
            );
        let total = rows.len();
        let context = Rc::new(RowContext {
            files: self.files.clone(),
            root: self.root.clone(),
            selected: self.selected,
            focused: self.shell.focus_handle().is_focused(window),
            theme: theme.clone(),
            m,
            entity,
        });
        let rows = Rc::new(rows);
        let list = uniform_list("problems-rows", total, move |range, _window, _cx| {
            range.map(|ix| fleet_row(ix, &rows[ix], &context)).collect()
        })
        .track_scroll(&self.scroll)
        .size_full();
        let base = self.scroll.0.borrow().base_handle.clone();
        let list = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .child(div().size_full().px(px(m.panel_pad_x)).child(list))
            .child(crate::scrollbar::top_fade(&base, &theme, &m))
            .child(scrollbar(
                "problems-scrollbar",
                &base,
                m.scrollbar_thumb,
                &theme,
                &m,
            ));
        // Editor Preview: the selected row's file beside the list, or under
        // it in a tall tool. The list keeps the keyboard: a click on the
        // preview goes nowhere but to its scroll bar, the wheel scrolls it.
        let size = self.body_bounds.get().size;
        let beside = preview_beside(f32::from(size.width), f32::from(size.height));
        let preview = self
            .preview
            .clone()
            .filter(|_| self.previewing)
            .map(|(_, editor)| {
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .map(|d| match beside {
                        true => d.border_l_1(),
                        false => d.border_t_1(),
                    })
                    .border_color(theme.border)
                    .child(editor)
                    .child(div().absolute().inset_0().block_mouse_except_scroll())
            });
        let bounds = self.body_bounds.clone();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(measure_width(&self.width))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .when(!beside, |d| d.flex_col())
                    .child(
                        canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(list)
                    .children(preview),
            )
            .into_any_element()
    }

    /// The tool on the grid: ` 2 errors  1 warning  [Show] [Preview] [Sort] `, then
    /// a row per file (`▾ name folder  count`) and per problem
    /// (`   ✗ message  rustc E0308 :8:5`).
    fn render_tui(
        &mut self,
        rows: Vec<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (all_cols, grid_rows) = self.shell.tui_grid();
        // Editor Preview: the list in the left half, the preview beside it.
        let split =
            tui_preview_cols(all_cols).filter(|_| self.previewing && self.preview.is_some());
        let cols = split.map_or(all_cols, |(list, _)| list);
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let visible = grid_rows.saturating_sub(1);
        let total = rows.len();
        if self.reveal {
            self.reveal = false;
            crate::file_tree::reveal_rows(
                &mut self.tui_scroll,
                Some(self.selected),
                total,
                visible,
            );
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let present = || Kind::ALL.into_iter().filter(|k| self.counts.get(*k) > 0);
        let short = |kind: Kind| format!("{} {}", kind_glyph(kind), self.counts.get(kind));
        let (words, buttons) = tui_header_form(
            all_cols,
            present()
                .map(|k| Cell::text_cols(&k.counted(self.counts.get(k))) + 2)
                .sum(),
            present().map(|k| Cell::text_cols(&short(k)) + 2).sum(),
        );
        let tags = Kind::ALL
            .into_iter()
            .filter(|kind| self.counts.get(*kind) > 0)
            .map(|kind| {
                // No fill on the grid: the words in the kind's icon colour,
                // as the editor's status counts are.
                let text = match kind {
                    Kind::Error => theme.icon_red,
                    Kind::Warning => theme.icon_yellow,
                    Kind::Other => theme.text_secondary,
                };
                let shown = self.filter.shows(kind);
                let toggle = entity.clone();
                div()
                    .id(ElementId::NamedInteger("problems-kind".into(), kind as u64))
                    .flex_shrink_0()
                    .mr(cell.cols(2))
                    .text_color(if shown { text } else { theme.text_tertiary })
                    .when(kind != Kind::Error, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme.list_bg_hovered))
                            .on_click(move |_, _, cx| {
                                toggle.update(cx, |this, cx| this.toggle_kind(kind, cx));
                            })
                    })
                    .child(SharedString::from(if words {
                        kind.counted(self.counts.get(kind))
                    } else {
                        short(kind)
                    }))
            });
        let word = |id: &'static str,
                    text: &'static str,
                    title: &'static str,
                    on: bool,
                    anchor: Option<Rc<std::cell::Cell<Bounds<Pixels>>>>| {
            div()
                .id(id)
                .relative()
                .flex_shrink_0()
                .ml(cell.cols(1))
                .text_color(if on {
                    theme.text_primary
                } else {
                    theme.text_secondary
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme.list_bg_hovered))
                .when(buttons != &TUI_WORDS, |d| d.tooltip(Tooltip::text(title)))
                .children(anchor.map(|anchor| {
                    canvas(move |bounds, _, _| anchor.set(bounds), |_, _, _, _| {})
                        .absolute()
                        .size_full()
                }))
                .child(text)
        };
        let (show, preview, sort) = (entity.clone(), entity.clone(), entity.clone());
        let header = div()
            .h(px(cell.h))
            .w(cell.cols(all_cols))
            .flex_shrink_0()
            .flex()
            .whitespace_nowrap()
            .overflow_hidden()
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .overflow_hidden()
                    .children(tags),
            )
            .child(
                word(
                    "problems-show",
                    buttons[0],
                    "Show",
                    false,
                    Some(self.show_anchor.clone()),
                )
                .on_click(move |_, _, cx| show.update(cx, |this, cx| this.show_menu(cx))),
            )
            .child(
                word(
                    "problems-preview",
                    buttons[1],
                    "Editor Preview",
                    self.previewing,
                    None,
                )
                .on_click(move |_, _, cx| preview.update(cx, |this, cx| this.toggle_preview(cx))),
            )
            .child(
                word(
                    "problems-sort",
                    buttons[2],
                    "Sort by",
                    false,
                    Some(self.sort_anchor.clone()),
                )
                .on_click(move |_, _, cx| sort.update(cx, |this, cx| this.sort_menu(cx))),
            )
            .child(div().w(px(cell.w)).flex_shrink_0());
        let selected = self.selected;
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .map(|(ix, row)| {
                let is_selected = ix == selected;
                let click = entity.clone();
                let line = div()
                    .id(ElementId::NamedInteger(
                        "problems-row".into(),
                        (ix - top) as u64,
                    ))
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(ix, count, cx));
                    });
                let text = |color: Hsla, s: String| {
                    div()
                        .flex_shrink_0()
                        .text_color(color)
                        .child(SharedString::from(s))
                };
                match row {
                    Row::File { file, count, open } => {
                        let (name, folder) = file_label(&self.files[*file].path, &self.root);
                        let count = count.to_string();
                        // ` ▾ name folder` ... `count `.
                        let room = cols.saturating_sub(3 + Cell::text_cols(&count) + 2);
                        let name = skin::fit_text(&name, room);
                        let left = room.saturating_sub(Cell::text_cols(&name) + 1);
                        let folder = skin::fit_text(&folder, left);
                        line.child(text(
                            theme.icon_primary,
                            (if *open { " ▾ " } else { " ▸ " }).to_string(),
                        ))
                        .child(text(theme.list_text, name))
                        .when(!folder.is_empty(), |d| {
                            d.child(text(theme.list_text_secondary, format!(" {folder}")))
                        })
                        .child(div().flex_1())
                        .child(text(theme.list_text_secondary, format!("{count} ")))
                        .into_any_element()
                    }
                    Row::Problem { file, entry } => {
                        let e = &self.files[*file].entries[*entry];
                        let place = e.place();
                        let origin = e.origin();
                        // `   ✗ message` ... ` origin` ` :8:5 `.
                        let room = cols.saturating_sub(5 + Cell::text_cols(&place) + 2);
                        // The place always; the origin while the message
                        // keeps half the row.
                        let origin = skin::fit_text(&origin, room / 2);
                        let origin_cols = match Cell::text_cols(&origin) {
                            0 => 0,
                            n => n + 1,
                        };
                        let message =
                            skin::fit_text(&one_line(&e.message), room.saturating_sub(origin_cols));
                        line.child(text(
                            glyph_color(e.severity, &theme),
                            format!("   {} ", severity_glyph_text(e.severity)),
                        ))
                        .child(text(theme.list_text, message))
                        .child(div().flex_1())
                        .when(!origin.is_empty(), |d| {
                            d.child(text(theme.list_text_secondary, format!(" {origin}")))
                        })
                        .child(text(theme.list_text_secondary, format!(" {place} ")))
                        .into_any_element()
                    }
                }
            })
            .collect();
        let list = tui_list(
            "problems-list",
            &entity,
            |this: &mut ProblemsTool| &mut this.tui_scroll,
            top,
            total,
            cols,
            visible,
            div()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element(),
            cell,
            &self.shell.tui_bars(),
        );
        let preview = split
            .zip(self.preview.clone())
            .map(|((_, cols), (_, editor))| {
                div()
                    .relative()
                    .ml(cell.cols(1))
                    .w(cell.cols(cols))
                    .h(cell.rows(visible))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .child(editor)
                    .child(div().absolute().inset_0().block_mouse_except_scroll())
            });
        div()
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex().child(list).children(preview))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_is_beside_a_wide_list_and_under_a_tall_one() {
        // A bottom panel; a side panel; before the first layout.
        assert!(preview_beside(1200., 300.));
        assert!(!preview_beside(320., 900.));
        assert!(preview_beside(0., 0.));
        // The grid: both halves or the list alone.
        assert_eq!(tui_preview_cols(101), Some((50, 50)));
        assert_eq!(tui_preview_cols(100), Some((49, 50)));
        assert_eq!(tui_preview_cols(40), None);
    }

    #[test]
    fn a_narrow_grids_header_folds_its_buttons_then_its_counts() {
        // "2 errors  1 warning  3 weak warnings  " and `✗ 2  ▲ 1  △ 3  `.
        let form = |cols| tui_header_form(cols, 38, 15);
        assert_eq!(form(0), (true, &TUI_WORDS));
        assert_eq!(form(64), (true, &TUI_WORDS));
        assert_eq!(form(63), (true, &TUI_GLYPHS));
        assert_eq!(form(52), (true, &TUI_GLYPHS));
        assert_eq!(form(42), (false, &TUI_GLYPHS));
        assert_eq!(form(29), (false, &TUI_GLYPHS));
        // The least panel.
        assert_eq!(form(22), (false, &TUI_BARE));
    }
}
