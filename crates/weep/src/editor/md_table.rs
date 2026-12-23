//! A Markdown table in the editor, as RustRover edits one (a live probe,
//! `rust-rover-probe/reports/live-mdtable.md`; Fleet 1.48 has nothing for
//! tables): the keys in a table's cells, the table formatted as one types
//! (off by default, as RustRover's), and the handles above its columns and
//! left of its rows whose click opens a floating toolbar of the column's or
//! row's actions. What each does to the text is `weep_markdown::table`,
//! tested there; the actions' ids are WEEP's own (`weep/markdown/...`,
//! `docs/weep-ids.md`), run by the workspace (`workspace/markdown.rs`).
//!
//! The keys, only in a Markdown file, with one caret and nothing else
//! claiming them first (the completion popup, a snippet's tabstops, a
//! snippet's prefix; in vim mode only insert mode's): Tab and Shift+Tab
//! step through the cells (`weep.markdown.tableCellNavigation`), Enter puts
//! `<br/>` in a cell (`weep.markdown.tableLineBreak`), Shift+Enter adds a
//! row (`weep.markdown.tableNewRow`). With `weep.markdown.tableFormatOnType`
//! a typed char in a table whose rows all have both pipes formats it, in
//! one undo step with the typing, the caret kept after the char.
//!
//! A table so drawn never soft-wraps (RustRover's do not either): its rows
//! are left whole (`DisplayMap::no_wrap`) and a view that wraps scrolls
//! sideways while one is wider than it (`EditorView::scrolls_sideways`).
//!
//! The handles (`weep.markdown.tableHandles`) are drawn on tables whose rows
//! all have both pipes (RustRover's, which flags the others): a bar over
//! each column's cells on the line above the header, one left of each row
//! (the delimiter's drawn too, opening nothing), a circle where two meet
//! and on each free end; the pointer on one lights it, a click opens the
//! toolbar above it, which an action, a key, an edit or a caret's move
//! closes. Sizes are WEEP's estimates (`docs/fleet-probe.md`, "Markdown
//! tables"); colours Fleet's tokens; icons WEEP's own drawings and the expui
//! set's; the tui skin draws the bars on cells and the toolbar as a row of
//! marks.

use super::*;
use crate::skin::{Cell as GridCell, Skin};
use gpui::AnyElement;
use weep_markdown::table::{self, Op, Table, DELIMITER};

/// The bars' thickness (WEEP's estimate).
const HANDLE: f32 = 5.;
/// The bars' gap to the text (WEEP's estimate).
const HANDLE_GAP: f32 = 2.;
/// What the pointer hits round a bar (WEEP's estimate).
const HANDLE_HIT: f32 = 9.;
/// A bar from `from` to `to` run `reach` past both ends: with round caps
/// of that radius, two bars that share an end lie over each other in a
/// circle on it.
fn meet(from: f32, to: f32, reach: f32) -> (f32, f32) {
    (from - reach, to.max(from) + reach)
}

/// The toolbar's gap above its bar (WEEP's estimate).
const TOOLBAR_GAP: f32 = 3.;

/// The view's table state.
#[derive(Default)]
pub(super) struct TableState {
    /// The tables of the text at a buffer version.
    tables: Option<(u64, Arc<Vec<Table>>)>,
    /// The open toolbar.
    toolbar: Option<Toolbar>,
    /// A run of typing formatted as it went: the undo depth its one step
    /// starts at, and the buffer's version after its last char.
    run: Option<(usize, u64)>,
}

/// The toolbar, open on a column or a row of the table whose header is on
/// the line `header`.
#[derive(Clone, Debug, PartialEq)]
struct Toolbar {
    header: usize,
    column: bool,
    index: usize,
    /// What closes it: another version of the text, other selections.
    version: u64,
    selections: Vec<Range<usize>>,
}

/// Whether a view draws its Markdown tables' cells padded so the pipes
/// line up (`weep.markdown.tableAlignVisually`, on as RustRover's "Align
/// table cells visually"): the room is inlay text, never the buffer's.
pub(super) fn aligns_visually(view: &EditorView, cx: &App) -> bool {
    view.language(cx) == Some(Language::Markdown)
        && !view.bare
        && on(cx, "weep.markdown.tableAlignVisually", true)
}

/// `hints` with the tables' room among them, in order, and the rows of
/// the tables so drawn (sorted): those never soft-wrap, as RustRover's
/// aligned tables never do (a wrapped row would scatter the room over its
/// pieces), so a table wider than the view is scrolled to.
pub(super) fn with_pads(
    hints: &[weep_lsp::inlay::Hint],
    buffer: &Buffer,
) -> (Vec<weep_lsp::inlay::Hint>, Vec<usize>) {
    use weep_lsp::inlay::{Hint, Side};
    let text = buffer.text();
    let mut all = hints.to_vec();
    let mut rows = Vec::new();
    for t in Table::all(&text) {
        if !t.bordered() {
            continue;
        }
        rows.extend(t.rows.iter().map(|r| r.line));
        all.extend(table::pads(&text, &t, None).into_iter().map(|p| Hint {
            offset: p.offset,
            label: " ".repeat(p.cols),
            side: if p.after { Side::Previous } else { Side::Next },
            padding_left: false,
            padding_right: false,
        }));
    }
    all.sort_by_key(|h| (h.offset, h.side));
    rows.sort_unstable();
    (all, rows)
}

/// A WEEP setting of the table's, `default` when unset.
fn on(cx: &App, key: &str, default: bool) -> bool {
    cx.global::<AppSettings>()
        .settings
        .bool(key)
        .unwrap_or(default)
}

/// A button of the toolbar: what it does, its action's id, its icon and its
/// mark on the tui grid.
struct Button {
    op: Option<Op>,
    id: &'static str,
    icon: &'static str,
    mark: &'static str,
}

/// The column's buttons, in RustRover's groups, those that cannot be done
/// left out.
fn column_buttons(t: &Table, index: usize) -> Vec<Option<Button>> {
    let b = |op: Option<Op>, id, icon, mark| Some(Button { op, id, icon, mark });
    let mut out = Vec::new();
    for (op, id, icon, mark) in [
        (
            Op::MoveColumn(-1),
            "weep/markdown/move-column-left",
            "weep/arrow-left",
            "\u{2190}",
        ),
        (
            Op::MoveColumn(1),
            "weep/markdown/move-column-right",
            "weep/arrow-right",
            "\u{2192}",
        ),
    ] {
        if op.applies(t, index) {
            out.push(b(Some(op), id, icon, mark));
        }
    }
    out.push(None);
    out.push(b(
        Some(Op::InsertColumn { after: false }),
        "weep/markdown/insert-column-left",
        "weep/table-column-before",
        "+\u{2190}",
    ));
    out.push(b(
        Some(Op::InsertColumn { after: true }),
        "weep/markdown/insert-column-right",
        "weep/table-column-after",
        "+\u{2192}",
    ));
    out.push(None);
    out.push(b(
        None,
        "weep/markdown/select-column",
        "expui/actions/inSelection",
        "\u{22a1}",
    ));
    out.push(None);
    for (align, id, icon, mark) in [
        (
            weep_markdown::Align::Left,
            "weep/markdown/align-column-left",
            "weep/align-left",
            "L",
        ),
        (
            weep_markdown::Align::Center,
            "weep/markdown/align-column-center",
            "weep/align-center",
            "C",
        ),
        (
            weep_markdown::Align::Right,
            "weep/markdown/align-column-right",
            "weep/align-right",
            "R",
        ),
    ] {
        out.push(b(Some(Op::Align(align)), id, icon, mark));
    }
    if Op::DeleteColumn.applies(t, index) {
        out.push(None);
        out.push(b(
            Some(Op::DeleteColumn),
            "weep/markdown/delete-column",
            "expui/general/delete",
            "\u{d7}",
        ));
    }
    out
}

/// A row's buttons (the header's: insert below and select).
fn row_buttons(t: &Table, index: usize) -> Vec<Option<Button>> {
    let b = |op: Option<Op>, id, icon, mark| Some(Button { op, id, icon, mark });
    let mut out = Vec::new();
    for (op, id, icon, mark) in [
        (
            Op::MoveRow(-1),
            "weep/markdown/move-row-up",
            "weep/arrow-up",
            "\u{2191}",
        ),
        (
            Op::MoveRow(1),
            "weep/markdown/move-row-down",
            "weep/arrow-down",
            "\u{2193}",
        ),
    ] {
        if op.applies(t, index) {
            out.push(b(Some(op), id, icon, mark));
        }
    }
    if !out.is_empty() {
        out.push(None);
    }
    let above = Op::InsertRow { below: false };
    if above.applies(t, index) {
        out.push(b(
            Some(above),
            "weep/markdown/insert-row-above",
            "weep/table-row-above",
            "+\u{2191}",
        ));
    }
    out.push(b(
        Some(Op::InsertRow { below: true }),
        "weep/markdown/insert-row-below",
        "weep/table-row-below",
        "+\u{2193}",
    ));
    out.push(None);
    out.push(b(
        None,
        "weep/markdown/select-row",
        "expui/actions/inSelection",
        "\u{22a1}",
    ));
    if Op::DeleteRow.applies(t, index) {
        out.push(None);
        out.push(b(
            Some(Op::DeleteRow),
            "weep/markdown/delete-row",
            "expui/general/delete",
            "\u{d7}",
        ));
    }
    out
}

impl EditorView {
    /// Whether the table keys and edits act here: a Markdown file one may
    /// edit, vim mode off or in insert mode.
    fn md_tables_here(&self, cx: &App) -> bool {
        self.language(cx) == Some(Language::Markdown)
            && !self.read_only
            && (!self.vim_active(cx) || matches!(self.vim_mode(), weep_vim::Mode::Insert))
    }

    /// The one caret, when there is one and nothing is selected.
    fn md_lone_caret(&mut self, cx: &App) -> Option<usize> {
        let sels = self.selection_ranges(cx);
        match sels.as_slice() {
            [s] if s.is_empty() => Some(s.start),
            _ => None,
        }
    }

    /// Makes an edit of `weep_markdown`'s: a move alone when it changes no
    /// text.
    fn md_apply(&mut self, e: weep_markdown::Edit, cx: &mut Context<Self>) {
        if e.range.is_empty() && e.text.is_empty() {
            let sel = e.selection;
            self.go(cx, |c, b| {
                c.set_selections(
                    b,
                    vec![Selection {
                        anchor: sel.start,
                        head: sel.end,
                    }],
                    0,
                )
            });
            self.after_move(cx);
            cx.notify();
            return;
        }
        self.replace_and_select(vec![(e.range, e.text)], vec![e.selection], cx);
    }

    /// Tab (`forward`) or Shift+Tab in a table's cell: to the next or the
    /// previous cell. Whether it was one.
    pub(super) fn md_table_tab(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        if !self.md_tables_here(cx) || !on(cx, "weep.markdown.tableCellNavigation", true) {
            return false;
        }
        let Some(caret) = self.md_lone_caret(cx) else {
            return false;
        };
        let text = self.document.read(cx).buffer.text();
        let edit = if forward {
            table::next_cell(&text, caret)
        } else {
            table::previous_cell(&text, caret)
        };
        match edit {
            Some(e) => {
                self.md_apply(e, cx);
                true
            }
            None => false,
        }
    }

    /// Enter in a table's cell: `<br/>`; Shift+Enter: a new row. Whether it
    /// was one.
    pub(super) fn md_table_newline(&mut self, shift: bool, cx: &mut Context<Self>) -> bool {
        if !self.md_tables_here(cx) {
            return false;
        }
        let key = if shift {
            "weep.markdown.tableNewRow"
        } else {
            "weep.markdown.tableLineBreak"
        };
        if !on(cx, key, true) {
            return false;
        }
        let sels = self.selection_ranges(cx);
        let [sel] = sels.as_slice() else {
            return false;
        };
        let text = self.document.read(cx).buffer.text();
        let edit = if shift {
            sel.is_empty()
                .then(|| table::new_row(&text, sel.start))
                .flatten()
        } else {
            table::line_break(&text, sel.clone())
        };
        match edit {
            Some(e) => {
                self.md_apply(e, cx);
                true
            }
            None => false,
        }
    }

    /// The undo depth and the text's version before a typed char, for
    /// [`Self::md_table_typed`].
    pub(super) fn md_table_mark(&self, cx: &App) -> (usize, u64) {
        let b = &self.document.read(cx).buffer;
        (b.undo_depth(), b.version())
    }

    /// After a typed char (`mark` taken before it): the table formatted,
    /// in one undo step with the typing; a run of such chars one step while
    /// nothing comes between them.
    pub(super) fn md_table_typed(&mut self, mark: (usize, u64), cx: &mut Context<Self>) {
        let run = self.md_table.run.take();
        if !on(cx, "weep.markdown.tableFormatOnType", false) || !self.md_tables_here(cx) {
            return;
        }
        let Some(caret) = self.md_lone_caret(cx) else {
            return;
        };
        let text = self.document.read(cx).buffer.text();
        let Some(t) = Table::at(&text, caret) else {
            return;
        };
        if !t.bordered() || t.cell_at(caret).is_none_or(|(r, _)| r == DELIMITER) {
            return;
        }
        let edit = table::format(&text, caret..caret);
        let typed = self.document.read(cx).buffer.undo_depth();
        // The step the char went into: its own, or the typing it joined.
        let own = if typed > mark.0 {
            mark.0
        } else {
            typed.saturating_sub(1)
        };
        let start = match run {
            Some((start, version)) if version == mark.1 && start <= own => start,
            _ if edit.is_none() => return,
            _ => own,
        };
        if let Some(e) = edit {
            self.md_apply(e, cx);
        }
        let version = self.document.update(cx, |doc, _| {
            doc.buffer.merge_undo_steps(start);
            doc.buffer.version()
        });
        self.md_table.run = Some((start, version));
    }

    /// Escape: the toolbar shut, if it was open.
    pub(super) fn md_table_close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.md_table.toolbar.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// `op` on column or row `index` (the caret's when `None`) of the table
    /// on the line holding char `at` (the caret's when `None`). Whether
    /// there was one to do it on.
    pub fn md_table_op(
        &mut self,
        op: Op,
        index: Option<usize>,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.md_tables_here(cx) {
            return false;
        }
        let sel = self.selection_ranges(cx).last().cloned().unwrap_or(0..0);
        let text = self.document.read(cx).buffer.text();
        let at = at.unwrap_or(sel.end);
        let Some(e) = table::apply(&text, at, index, op, sel) else {
            return false;
        };
        self.md_table.toolbar = None;
        self.md_apply(e, cx);
        true
    }

    /// Selects column `index`'s cells (`column`) or row `index`'s, of the
    /// table on the line of `at` (the caret's when `None`), each the
    /// caret's own when `None`.
    pub fn md_table_select(
        &mut self,
        column: bool,
        index: Option<usize>,
        at: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.language(cx) != Some(Language::Markdown) {
            return false;
        }
        let caret = self.selection_ranges(cx).last().map_or(0, |s| s.end);
        let at = at.unwrap_or(caret);
        let text = self.document.read(cx).buffer.text();
        let Some(t) = Table::at(&text, at) else {
            return false;
        };
        let index = match index {
            Some(i) => i,
            None => match t.cell_at(caret) {
                Some((r, c)) => {
                    if column {
                        c
                    } else {
                        r
                    }
                }
                None => return false,
            },
        };
        let ranges = if column {
            table::column_cells(&text, at, index)
        } else {
            table::row_cells(&text, at, index).into_iter().collect()
        };
        if ranges.is_empty() {
            return false;
        }
        let last = ranges.len() - 1;
        let sels = ranges
            .into_iter()
            .map(|r| Selection {
                anchor: r.start,
                head: r.end,
            })
            .collect();
        self.md_table.toolbar = None;
        self.go(cx, |c, b| c.set_selections(b, sels, last));
        self.after_move(cx);
        cx.notify();
        true
    }

    /// `weep/markdown/insert-table`: a table of a header and two rows,
    /// three columns wide, at the caret (RustRover asks for the size on a
    /// grid; WEEP's action has none).
    pub fn md_table_insert(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.md_tables_here(cx) {
            return false;
        }
        let caret = self.selection_ranges(cx).last().map_or(0, |s| s.end);
        let text = self.document.read(cx).buffer.text();
        let e = table::insert_table(&text, caret, 3, 3);
        self.md_apply(e, cx);
        true
    }

    /// Whether the caret is in a table's cell (the editor menu's Table row).
    pub fn md_table_at_caret(&mut self, cx: &App) -> bool {
        if self.language(cx) != Some(Language::Markdown) {
            return false;
        }
        let caret = self.selection_ranges(cx).last().map_or(0, |s| s.end);
        let text = self.document.read(cx).buffer.text();
        Table::at(&text, caret).is_some_and(|t| t.cell_at(caret).is_some())
    }

    /// The text's tables, kept while the text does not change.
    fn md_tables(&mut self, cx: &App) -> Arc<Vec<Table>> {
        let buffer = &self.document.read(cx).buffer;
        let version = buffer.version();
        if let Some((v, tables)) = &self.md_table.tables {
            if *v == version {
                return tables.clone();
            }
        }
        let tables = Arc::new(Table::all(&buffer.text()));
        self.md_table.tables = Some((version, tables.clone()));
        tables
    }

    /// The handles and the open toolbar, laid over the text.
    pub(super) fn render_md_table(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.language(cx) != Some(Language::Markdown)
            || self.read_only
            || self.bare
            || self.embed.is_some()
            || !on(cx, "weep.markdown.tableHandles", true)
        {
            return Vec::new();
        }
        // The toolbar shuts once the text or the selections changed.
        let version = self.document.read(cx).buffer.version();
        let sels = self.selection_ranges(cx);
        if self
            .md_table
            .toolbar
            .as_ref()
            .is_some_and(|t| t.version != version || t.selections != sels)
        {
            self.md_table.toolbar = None;
        }
        let tables = self.md_tables(cx);
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = (Skin::current(cx) == Skin::Tui).then(|| GridCell::current(cx));
        let lh = self.line_height();
        let height = self.last_bounds.size.height;
        let zoom = m.zoom;
        let (bar, gap, hit) = match tui {
            Some(cell) => (px(cell.h / 4.), px(0.), px(cell.h / 2.)),
            None => (
                px(HANDLE * zoom),
                px(HANDLE_GAP * zoom),
                px(HANDLE_HIT * zoom),
            ),
        };
        // How far a bar runs past its end, so that two that meet lie over
        // each other's round caps: a circle where they meet (none on the
        // tui grid).
        let reach = if tui.is_some() { px(0.) } else { bar / 2. };
        // A bar's free end: a circle over its round cap, as light as where
        // two bars meet (none on the tui grid).
        let dot_bg = theme.scrollbar_thumb;
        let dot = move |x: Pixels, y: Pixels| {
            div()
                .absolute()
                .left(x)
                .top(y)
                .size(bar)
                .rounded(bar / 2.)
                .bg(dot_bg)
                .into_any_element()
        };
        let mut out = Vec::new();
        // The bars, kept inside the text (`clip` below); the toolbar floats.
        let mut bars: Vec<AnyElement> = Vec::new();
        for (ti, t) in tables.iter().enumerate() {
            if !t.bordered() {
                continue;
            }
            let header = &t.rows[0];
            let first = self.char_bounds(header.range.start, true, window, cx);
            let last_row = t.rows.last().map_or(header, |r| r);
            let last = self.char_bounds(last_row.range.start, true, window, cx);
            if last.origin.y + lh < px(0.) || (height > px(0.) && first.origin.y - lh > height) {
                continue;
            }
            let open = self
                .md_table
                .toolbar
                .clone()
                .filter(|o| o.header == header.line);
            // The columns' bars, over each column's cells on the line above.
            let col_y = first.origin.y - gap - bar;
            let mut col_ends: Option<(Pixels, Pixels)> = None;
            for (c, cell) in header.cells.iter().enumerate() {
                // From after the pipe before it to the pipe after it, the
                // room drawn in the cell included.
                let x0 = if cell.range.start > header.range.start {
                    let pipe = self.char_bounds(cell.range.start - 1, false, window, cx);
                    // The Fleet skin's bars meet on the pipe.
                    pipe.origin.x + pipe.size.width * if tui.is_some() { 1. } else { 0.5 }
                } else {
                    self.char_bounds(cell.range.start, false, window, cx)
                        .origin
                        .x
                };
                let end = self.char_bounds(cell.range.end, false, window, cx);
                let x1 = end.origin.x + end.size.width * if tui.is_some() { 0. } else { 0.5 };
                let (x0, x1) = meet(f32::from(x0), f32::from(x1), f32::from(reach));
                let (x0, x1) = (px(x0), px(x1));
                col_ends = Some((col_ends.map_or(x0, |(start, _)| start), x1));
                let lit = open.as_ref().is_some_and(|o| o.column && o.index == c);
                bars.push(self.md_handle(
                    cx,
                    ElementId::NamedInteger(format!("md-col-{ti}").into(), c as u64),
                    Bounds::new(point(x0, col_y), size((x1 - x0).max(px(1.)), bar)),
                    true,
                    hit,
                    lit,
                    (header.line, true, c),
                    &theme,
                ));
            }
            if let (Some((start, end)), None) = (col_ends, tui) {
                bars.push(dot(start, col_y));
                bars.push(dot(end - bar, col_y));
            }
            // The rows' bars, left of each row; the delimiter's is drawn
            // and opens nothing (as RustRover's).
            for (r, row) in t.rows.iter().enumerate() {
                let b = self.char_bounds(row.range.start, true, window, cx);
                let x = b.origin.x - gap - bar;
                if r == DELIMITER {
                    bars.push(
                        div()
                            .absolute()
                            .left(x)
                            .top(b.origin.y - reach)
                            .w(bar)
                            .h(lh + reach * 2.)
                            .when(tui.is_none(), |d| d.rounded(bar / 2.))
                            .bg(theme.scrollbar_thumb)
                            .into_any_element(),
                    );
                    continue;
                }
                let lit = open.as_ref().is_some_and(|o| !o.column && o.index == r);
                bars.push(self.md_handle(
                    cx,
                    ElementId::NamedInteger(format!("md-row-{ti}").into(), r as u64),
                    Bounds::new(point(x, b.origin.y - reach), size(bar, lh + reach * 2.)),
                    false,
                    hit,
                    lit,
                    (header.line, false, r),
                    &theme,
                ));
            }
            if tui.is_none() {
                let x = first.origin.x - gap - bar;
                bars.push(dot(x, first.origin.y - reach));
                bars.push(dot(x, last.origin.y + lh - reach));
            }
            if let Some(o) = open {
                let (x, y) = if o.column {
                    let cell = &header.cells[o.index];
                    let x = self
                        .char_bounds(cell.range.start, true, window, cx)
                        .origin
                        .x;
                    // The tui grid: on the whole row above the header.
                    (x, if tui.is_some() { first.origin.y } else { col_y })
                } else {
                    let b = self.char_bounds(t.rows[o.index].range.start, true, window, cx);
                    (b.origin.x, b.origin.y)
                };
                let buttons = if o.column {
                    column_buttons(t, o.index)
                } else {
                    row_buttons(t, o.index)
                };
                out.push(self.md_toolbar(
                    buttons,
                    (x, y),
                    (o.column, o.index, header.range.start),
                    tui,
                    &theme,
                    &m,
                    cx,
                ));
            }
        }
        if !bars.is_empty() {
            // Clipped to the text: right of the line numbers, under the sticky
            // lines and the find bar's band, inside the view, so a bar of a
            // table scrolled part out never lies over the tab row, the
            // line numbers or the neighbouring pane.
            // The rows' bars lie just left of the text, in the gutter's
            // last pixels: the clip starts a bar and its hit room before it.
            let left =
                (px(self.tm.gutter_width) + self.text_offset() - gap - bar - hit).max(px(0.));
            let top = self.top_inset + lh * self.sticky_rows.len() as f32;
            let view = self.last_bounds.size;
            let clip = div()
                .absolute()
                .left(left)
                .top(top)
                .w((view.width - left).max(px(0.)))
                .h((view.height - top).max(px(0.)))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(-left)
                        .top(-top)
                        .w(view.width)
                        .h(view.height)
                        .children(bars),
                );
            out.insert(0, clip.into_any_element());
        }
        out
    }

    /// A bar: lit under the pointer and while its toolbar is open; a click
    /// opens the toolbar on it.
    #[allow(clippy::too_many_arguments)]
    fn md_handle(
        &self,
        cx: &mut Context<Self>,
        id: ElementId,
        bar: Bounds<Pixels>,
        across: bool,
        hit: Pixels,
        lit: bool,
        target: (usize, bool, usize),
        theme: &Theme,
    ) -> AnyElement {
        // No rounded fills on the tui grid.
        let tui = Skin::current(cx) == Skin::Tui;
        // The hit area round the bar, the bar centred in it.
        let (pad_x, pad_y) = if across {
            (px(0.), (hit - bar.size.height).max(px(0.)) / 2.)
        } else {
            ((hit - bar.size.width).max(px(0.)) / 2., px(0.))
        };
        let (normal, hovered) = if lit {
            (theme.border_focused, theme.border_focused)
        } else {
            (theme.scrollbar_thumb, theme.scrollbar_thumb_hovered)
        };
        let group: SharedString = format!("{id:?}").into();
        div()
            .id(id)
            .group(group.clone())
            .absolute()
            .left(bar.origin.x - pad_x)
            .top(bar.origin.y - pad_y)
            .w(bar.size.width + pad_x * 2.)
            .h(bar.size.height + pad_y * 2.)
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.md_open_toolbar(target, cx);
            }))
            .child(
                div()
                    .w(bar.size.width)
                    .h(bar.size.height)
                    .when(!tui, |d| {
                        d.rounded(bar.size.width.min(bar.size.height) / 2.)
                    })
                    .bg(normal)
                    .group_hover(group, move |s| s.bg(hovered)),
            )
            .into_any_element()
    }

    /// Opens the toolbar on a column or a row.
    fn md_open_toolbar(&mut self, target: (usize, bool, usize), cx: &mut Context<Self>) {
        let (header, column, index) = target;
        let version = self.document.read(cx).buffer.version();
        let selections = self.selection_ranges(cx);
        let toolbar = Toolbar {
            header,
            column,
            index,
            version,
            selections,
        };
        self.md_table.toolbar = if self.md_table.toolbar.as_ref() == Some(&toolbar) {
            None
        } else {
            Some(toolbar)
        };
        cx.notify();
    }

    /// The floating toolbar, its bottom `TOOLBAR_GAP` above `at`'s y, its
    /// left at `at`'s x.
    #[allow(clippy::too_many_arguments)]
    fn md_toolbar(
        &self,
        buttons: Vec<Option<Button>>,
        at: (Pixels, Pixels),
        target: (bool, usize, usize),
        tui: Option<GridCell>,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (column, index, table_at) = target;
        let hover = theme.problems_weak_tag_bg;
        let mut row = div().flex().items_center();
        let (height, pad, gap) = match tui {
            Some(cell) => (px(cell.h), px(0.), px(0.)),
            None => (
                px(m.file_status_size + 2. * m.corner_count_gap) + px(2.),
                px(m.corner_count_gap),
                px(m.corner_gap / 2.),
            ),
        };
        row = row.gap(gap).px(pad);
        for (i, button) in buttons.into_iter().enumerate() {
            let Some(button) = button else {
                row = row.child(match tui {
                    Some(cell) => div().w(px(cell.w)).into_any_element(),
                    None => div()
                        .w(px(1.))
                        .h(px(m.file_status_size * 0.75))
                        .mx(px(m.corner_gap / 2.))
                        .bg(theme.popup_border)
                        .into_any_element(),
                });
                continue;
            };
            let title = crate::keymap::action_title(button.id);
            type Tip = Box<dyn Fn(&mut Window, &mut App) -> gpui::AnyView>;
            let tip: Tip = match crate::keymap::hint_for(cx, button.id) {
                Some(chord) => Box::new(Tooltip::with_shortcut(title, chord)),
                None => Box::new(Tooltip::text(title)),
            };
            let op = button.op;
            let id = ElementId::NamedInteger("md-table-button".into(), i as u64);
            let el = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(move |w, cx| tip(w, cx))
                .on_click(cx.listener(move |this, _, _, cx| match op {
                    Some(op) => {
                        this.md_table_op(op, Some(index), Some(table_at), cx);
                    }
                    None => {
                        this.md_table_select(column, Some(index), Some(table_at), cx);
                    }
                }));
            row = row.child(match tui {
                Some(cell) => {
                    let cols = button.mark.chars().count();
                    el.w(cell.cols(cols + 1))
                        .h(px(cell.h))
                        .text_color(theme.text_primary)
                        .child(button.mark)
                        .into_any_element()
                }
                None => el
                    .size(px(m.file_status_size))
                    .rounded(px(m.file_status_radius))
                    .child(crate::assets::icon(
                        button.icon,
                        m.icon_size,
                        theme.text_secondary,
                    ))
                    .into_any_element(),
            });
        }
        let top = match tui {
            // A whole row of cells over the line above.
            Some(cell) => (at.1 - px(cell.h)).max(px(0.)),
            None => (at.1 - px(TOOLBAR_GAP * m.zoom) - height).max(px(0.)),
        };
        let base = div()
            .id("md-table-toolbar")
            .absolute()
            .left(at.0)
            .top(top)
            .h(height)
            .flex()
            .items_center()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(theme.popup_bg);
        match tui {
            Some(_) => base.child(row).into_any_element(),
            None => base
                .rounded(px(m.file_status_radius * 1.5))
                .border_1()
                .border_color(theme.popup_border)
                .shadow(super::problems::shadow(theme, m))
                .child(row)
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod meet_tests {
    use super::meet;

    #[test]
    fn bars_that_share_an_end_lie_over_each_other_by_their_caps() {
        let (a, b) = (meet(10., 50., 2.5), meet(50., 90., 2.5));
        assert_eq!(a, (7.5, 52.5));
        // The overlap is one cap's circle on the shared end.
        assert_eq!((b.0, a.1), (47.5, 52.5));
        assert_eq!(meet(10., 5., 0.), (10., 10.), "never inside out");
    }
}
