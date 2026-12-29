//! A pack's tool in a panel (`docs/plugins.md`, step 5): the tree or list a
//! pack hands back as data (`weep_pack::shown::ToolModel`), drawn with the
//! Symbols tool's rows (a chevron box, an icon box, the text) and the
//! Search tool's file row's secondary text after it, Fleet's empty tool
//! while there are no rows. The pack never paints: what it can say is a
//! row's text, its secondary text, one of WEEP's row icons, where it opens
//! and which of its actions it runs (`pack_shown.rs`, tested).
//!
//! The view asks for its model ([`PackToolEvent::Want`]) the first time it
//! is drawn; the workspace asks again when the pack says the tool changed
//! and when another document becomes active (`workspace/packs.rs`). What is
//! folded and selected is kept by the rows' keys across models.
//!
//! Keys: Fleet's list keys (`list.rs`): Up and Down move, Right opens or
//! goes in, Left closes or goes out, Enter runs the row's action, else
//! opens its place, else folds it; a double click does the same. Typing
//! finds rows as in the file tree (its search field at the top right, the
//! matched chars marked, Up and Down to the previous or next match,
//! Backspace, Escape ends it; with vim mode's lists, `/` starts it). The
//! tui skin draws the Symbols tool's tui rows: `▾`/`▸`, the kind's glyph,
//! the text and the secondary text in `text_secondary`.
//!
//! A model's toolbar buttons (`ToolModel::buttons`) sit at the right of a
//! title row over the rows: the Tests tool's (the Breakpoints tool's title
//! row with the Debug tool's toolbar buttons), each a pack's action run
//! with the selected row's key chosen; in the tui skin a row of bracketed
//! words and glyphs at the right end.

// Without the host no pack has a tool: the view is kept and unused.
#![cfg_attr(not(feature = "plugins"), allow(dead_code))]

use crate::actions::TreeEscape;
use crate::assets::icon;
use crate::empty_state::{EmptyButton, EmptyState};
use crate::git_tool::tui_list;
use crate::pack_shown::{self, Activation, Shown, Tint};
use crate::rust_tools::ToolShell;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, EventEmitter, FocusHandle, Focusable,
    Hsla, KeyBinding, Render, ScrollHandle, SharedString, Window,
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use weep_pack::shown::{ToolIcon, ToolModel, ToolRow};

/// The tree's indent per level in the tui skin, in cells (the Symbols tool's).
const TUI_INDENT: usize = 2;

/// The key context the tool's keys are bound in.
const CONTEXT: &str = "PackTool";

/// Escape ends a search before the workspace's `focus-editor` hears it,
/// as in the file tree.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", TreeEscape, Some(CONTEXT))]);
}

#[derive(Clone, Debug)]
pub enum PackToolEvent {
    /// Ask the pack for the model (the tool is shown and has none).
    Want,
    /// Enter, a double click or the empty state's button.
    Activate(Activation),
}

pub struct PackTool {
    shell: ToolShell,
    title: String,
    icon: ToolIcon,
    model: Option<ToolModel>,
    /// Why the last ask failed.
    error: Option<String>,
    asked: bool,
    collapsed: HashSet<String>,
    /// The selected row, by its key.
    selected: Option<String>,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
    reveal: bool,
    /// What was typed to find rows (empty: no search).
    query: String,
    /// Vim mode's lists: `/` typed, so what follows finds.
    vim_slash: bool,
}

impl EventEmitter<PackToolEvent> for PackTool {}

impl Focusable for PackTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

fn tint(t: Tint, theme: &Theme) -> Hsla {
    match t {
        Tint::Red => theme.icon_red,
        Tint::Yellow => theme.icon_yellow,
        Tint::Blue => theme.icon_blue,
        Tint::Green => theme.icon_green,
        Tint::Secondary => theme.icon_secondary,
        Tint::Primary => theme.icon_primary,
    }
}

impl PackTool {
    pub fn new(title: String, icon: ToolIcon, cx: &mut Context<Self>) -> Self {
        PackTool {
            shell: ToolShell::new(cx),
            title,
            icon,
            model: None,
            error: None,
            asked: false,
            collapsed: HashSet::new(),
            selected: None,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal: false,
            query: String::new(),
            vim_slash: false,
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    /// Whether the model was asked for: the workspace asks again only
    /// for a tool that has been shown.
    pub fn asked(&self) -> bool {
        self.asked
    }

    /// The pack's answer: a model, or why there is none.
    pub fn set_model(&mut self, model: Result<ToolModel, String>, cx: &mut Context<Self>) {
        self.asked = true;
        match model {
            Ok(model) => {
                self.model = Some(model);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        let rows = self.shown();
        if !self.selected_index(&rows).is_some() {
            self.selected = rows
                .first()
                .and_then(|s| self.row(s))
                .map(|r| r.key.clone());
        }
        cx.notify();
    }

    fn rows(&self) -> &[ToolRow] {
        self.model.as_ref().map_or(&[], |m| m.rows.as_slice())
    }

    fn shown(&self) -> Vec<Shown> {
        pack_shown::shown(self.rows(), &self.collapsed)
    }

    fn row(&self, s: &Shown) -> Option<&ToolRow> {
        pack_shown::row_at(self.rows(), &s.path)
    }

    fn selected_index(&self, rows: &[Shown]) -> Option<usize> {
        let key = self.selected.as_ref()?;
        rows.iter()
            .position(|s| self.row(s).is_some_and(|r| r.key == *key))
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        let rows = self.shown();
        if let Some(row) = rows.get(ix).and_then(|s| self.row(s)) {
            self.selected = Some(row.key.clone());
            self.reveal = true;
            cx.notify();
        }
    }

    fn toggle(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
        cx.notify();
    }

    fn activate_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        let rows = self.shown();
        let Some(row) = rows.get(ix).and_then(|s| self.row(s)) else {
            return;
        };
        match pack_shown::activation(row) {
            Activation::Toggle => {
                let key = row.key.clone();
                self.toggle(key, cx);
            }
            Activation::Nothing => {}
            other => cx.emit(PackToolEvent::Activate(other)),
        }
    }

    /// The shown rows the query finds, with their matched chars.
    fn matches(&self, rows: &[Shown]) -> Vec<(usize, Vec<usize>)> {
        pack_shown::find(self.rows(), rows, &self.query)
    }

    /// The query changed: the selection stays on a match, else goes to
    /// the first (none: it stays where it is).
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let rows = self.shown();
        let found: Vec<usize> = self.matches(&rows).into_iter().map(|(i, _)| i).collect();
        let at = self.selected_index(&rows);
        if !at.is_some_and(|at| found.contains(&at)) {
            if let Some(&first) = found.first() {
                self.select(first, cx);
            }
        }
        cx.notify();
    }

    /// Typing in the tree: a printable char extends the search, Backspace
    /// takes one back. Runs only for keys no binding took.
    fn key_down(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let m = ks.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        // Vim mode's lists: j and k move (`list::vim_key`) until `/`.
        if self.query.is_empty() && !self.vim_slash && crate::vim::lists(cx) {
            return;
        }
        if ks.key == "backspace" {
            if self.query.pop().is_some() {
                cx.stop_propagation();
                self.search_changed(cx);
            }
            return;
        }
        let Some(typed) = ks.key_char.as_ref() else {
            return;
        };
        if typed.is_empty() || typed.chars().any(char::is_control) {
            return;
        }
        // A space starts no search; inside one it is text.
        if typed == " " && self.query.is_empty() {
            return;
        }
        cx.stop_propagation();
        self.query.push_str(typed);
        self.search_changed(cx);
    }

    /// Escape: a search's query goes first; with none the key goes on to
    /// the workspace's `focus-editor`.
    fn escape(&mut self, _: &TreeEscape, _: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.vim_slash) && self.query.is_empty() {
            return;
        }
        if self.query.is_empty() {
            cx.propagate();
            return;
        }
        self.query.clear();
        cx.notify();
    }

    /// A toolbar button: the pack's action, the selected row's key chosen.
    fn press(&mut self, action: String, cx: &mut Context<Self>) {
        let key = self.selected.clone().unwrap_or_default();
        cx.emit(PackToolEvent::Activate(Activation::Run(action, key)));
    }

    fn buttons(&self) -> &[weep_pack::shown::ToolButton] {
        self.model.as_ref().map_or(&[], |m| m.buttons.as_slice())
    }

    /// The title row with the toolbar's buttons at its right (the Tests
    /// tool's), none without buttons.
    fn render_toolbar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.buttons().is_empty() {
            return None;
        }
        let theme = cx.global::<Theme>().clone();
        let entity = cx.entity();
        if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            let (cols, _) = self.shell.tui_grid();
            let mut row = div()
                .h(px(cell.h))
                .w(cell.cols(cols))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .overflow_hidden();
            for (ix, b) in self.buttons().iter().enumerate() {
                let text = pack_shown::button_tui(b.icon);
                let action = b.action.clone();
                let press = entity.clone();
                row = row.child(div().w(px(cell.w)).flex_shrink_0()).child(
                    div()
                        .id(ElementId::NamedInteger(
                            "pack-tool-button".into(),
                            ix as u64,
                        ))
                        .flex_shrink_0()
                        .w(cell.cols(Cell::text_cols(text)))
                        .text_color(if b.enabled {
                            theme.button_secondary_text
                        } else {
                            theme.text_disabled
                        })
                        .when(b.enabled, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(theme.button_secondary_bg_hovered))
                                .on_click(move |_, _, cx| {
                                    let action = action.clone();
                                    press.update(cx, |this, cx| this.press(action, cx));
                                })
                        })
                        .child(text),
                );
            }
            return Some(
                row.child(div().w(px(cell.w)).flex_shrink_0())
                    .into_any_element(),
            );
        }
        let m = *cx.global::<Metrics>();
        let buttons: Vec<AnyElement> = self
            .buttons()
            .iter()
            .enumerate()
            .map(|(ix, b)| {
                let (path, t) = pack_shown::button_icon(b.icon);
                let action = b.action.clone();
                let press = entity.clone();
                div()
                    .id(ElementId::NamedInteger(
                        "pack-tool-button".into(),
                        ix as u64,
                    ))
                    .size(px(m.debug_toolbar_button))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .when(!b.tooltip.is_empty(), |d| {
                        d.tooltip(Tooltip::text(pack_shown::kept(&b.tooltip)))
                    })
                    .when(b.enabled, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .on_click(move |_, _, cx| {
                                let action = action.clone();
                                press.update(cx, |this, cx| this.press(action, cx));
                            })
                    })
                    .child(icon(
                        path,
                        m.icon_size,
                        if b.enabled {
                            tint(t, &theme)
                        } else {
                            theme.text_disabled
                        },
                    ))
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .flex_shrink_0()
                .mt(px(m.breakpoints_top))
                .mx(px(m.panel_pad_x))
                .h(px(m.breakpoints_header))
                .px(px(m.debug_row_pad))
                .flex()
                .items_center()
                .justify_end()
                .child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .gap(px(m.debug_toolbar_gap))
                        .children(buttons),
                )
                .into_any_element(),
        )
    }

    fn click(&mut self, ix: usize, count: usize, cx: &mut Context<Self>) {
        self.select(ix, cx);
        if count >= 2 {
            self.activate_at(ix, cx);
        }
    }

    /// The pack's empty state, its words kept for the run
    /// ([`pack_shown::kept`]).
    fn empty_state(&self, cx: &mut Context<Self>) -> EmptyState {
        let (title, text, button) = match (&self.model, &self.error) {
            (_, Some(error)) => (self.title.clone(), error.clone(), None),
            (Some(m), None) => (
                m.empty.title.clone(),
                m.empty.text.clone(),
                m.empty.button.clone(),
            ),
            (None, None) => (self.title.clone(), String::new(), None),
        };
        let this = cx.weak_entity();
        EmptyState {
            icon: pack_shown::tool_icon(self.icon),
            glyph: pack_shown::tool_glyph(self.icon),
            title: pack_shown::kept(&title),
            description: pack_shown::kept(&text),
            button: button.map(|(label, action)| EmptyButton {
                id: "pack-tool-empty",
                label: pack_shown::kept(&label),
                chord: None,
                on_click: Rc::new(move |_, cx| {
                    let _ = this.update(cx, |_, cx| {
                        cx.emit(PackToolEvent::Activate(Activation::Run(
                            action.clone(),
                            String::new(),
                        )))
                    });
                }),
            }),
        }
    }
}

impl crate::list::ListKeys for PackTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.shown().len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        let rows = self.shown();
        self.selected_index(&rows)
    }
    /// While a query is typed, Up and Down go to the previous or next
    /// match, as in the file tree.
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            return self.select(ix, cx);
        }
        let rows = self.shown();
        let found: Vec<usize> = self.matches(&rows).into_iter().map(|(i, _)| i).collect();
        let from = self.selected_index(&rows).unwrap_or(0);
        if ix == from {
            return;
        }
        if let Some(to) = pack_shown::step_match(&found, from, ix > from) {
            self.select(to, cx);
        }
    }
    /// Vim mode's `/`: what follows finds rows.
    fn list_search(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        self.vim_slash = true;
        cx.notify();
        true
    }
    /// Closes the row, or goes to its parent.
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.shown();
        let Some(ix) = self.selected_index(&rows) else {
            return;
        };
        let s = &rows[ix];
        if s.chevron == Some(true) {
            if let Some(key) = self.row(s).map(|r| r.key.clone()) {
                self.toggle(key, cx);
            }
        } else if s.path.len() > 1 {
            let parent = &s.path[..s.path.len() - 1];
            if let Some(p) = rows.iter().position(|r| r.path == parent) {
                self.select(p, cx);
            }
        }
    }
    /// Opens the row, or goes to its first child.
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.shown();
        let Some(ix) = self.selected_index(&rows) else {
            return;
        };
        match rows[ix].chevron {
            Some(false) => {
                if let Some(key) = self.row(&rows[ix]).map(|r| r.key.clone()) {
                    self.toggle(key, cx);
                }
            }
            Some(true) => self.select(ix + 1, cx),
            None => {}
        }
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.shown();
        if let Some(ix) = self.selected_index(&rows) {
            self.activate_at(ix, cx);
        }
    }
}

impl Render for PackTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.asked {
            self.asked = true;
            cx.emit(PackToolEvent::Want);
        }
        // A search ends when the tool loses the focus.
        if !self.shell.focus_handle().is_focused(window) {
            self.query.clear();
            self.vim_slash = false;
        }
        let tui = Skin::current(cx) == Skin::Tui;
        let root = crate::list::keys(self.shell.list_root(CONTEXT, cx), cx)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::escape))
            .flex()
            .flex_col()
            .children(self.render_toolbar(cx));
        let rows = self.shown();
        if rows.is_empty() {
            let state = self.empty_state(cx);
            return root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(self.shell.empty(state, cx)),
            );
        }
        let selected = self.selected_index(&rows);
        let marks: HashMap<usize, Vec<usize>> = self.matches(&rows).into_iter().collect();
        let body = if tui {
            self.render_tui(rows, selected, &marks, window, cx)
        } else {
            self.render_fleet(rows, selected, &marks, window, cx)
        };
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let field = crate::file_tree::search_field(&self.query, tui, window, &theme, &m, cx);
        root.child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(body)
                .children(field),
        )
    }
}

impl PackTool {
    fn render_fleet(
        &mut self,
        rows: Vec<Shown>,
        selected: Option<usize>,
        found: &HashMap<usize, Vec<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        if std::mem::take(&mut self.reveal) {
            if let Some(at) = selected {
                self.scroll.scroll_to_item(at);
            }
        }
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .filter_map(|(at, s)| Some((at, s, self.row(s)?)))
            .map(|(at, s, row)| {
                let is_selected = selected == Some(at);
                let click = entity.clone();
                let chevron_click = entity.clone();
                let key = row.key.clone();
                let chevron = div()
                    .id(ElementId::NamedInteger(
                        "pack-tool-chevron".into(),
                        at as u64,
                    ))
                    .size(px(m.icon_size))
                    .flex_shrink_0()
                    .mr(px(m.tree_icon_gap))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(s.chevron, |d, open| {
                        d.child(icon(
                            if open {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            theme.icon_secondary,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let key = key.clone();
                            chevron_click.update(cx, |this, cx| this.toggle(key, cx));
                        })
                    });
                let file_name = row
                    .location
                    .as_ref()
                    .and_then(|l| l.path.file_name())
                    .map(|n| n.to_string_lossy().into_owned());
                let kind_icon =
                    pack_shown::row_icon(row.kind, file_name.as_deref()).map(|(path, t)| {
                        div()
                            .size(px(m.icon_size))
                            .flex_shrink_0()
                            .mr(px(m.tree_icon_gap))
                            .child(icon(path, m.icon_size, tint(t, &theme)))
                    });
                let text = if is_selected && focused {
                    theme.list_text_focused
                } else {
                    theme.list_text
                };
                div()
                    .id(ElementId::NamedInteger("pack-tool-row".into(), at as u64))
                    .h(px(m.tree_row_height))
                    .flex_shrink_0()
                    .py(px(m.tree_row_inset))
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(at, count, cx));
                    })
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .pl(px(m.tree_pad_left
                                + weep_syntax::outline::indent(
                                    s.depth,
                                    m.symbols_tree_indent,
                                    m.symbols_tree_indent_deeper,
                                )))
                            .pr(px(m.panel_pad_x))
                            .rounded(px(m.tree_row_radius))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                            .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                            .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .child(chevron)
                            .children(kind_icon)
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_shrink(1.)
                                    .truncate()
                                    .text_color(text)
                                    .child(crate::file_tree::marked_text(
                                        &row.text,
                                        found.get(&at).map_or(&[], Vec::as_slice),
                                        None,
                                        &theme,
                                    )),
                            )
                            // The Search tool's file row: its folder after
                            // the name, a tree gap on.
                            .children(row.secondary.clone().map(|sec| {
                                div()
                                    .ml(px(m.tree_icon_gap))
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_color(theme.list_text_secondary)
                                    .child(SharedString::from(sec))
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .id("pack-tool-list")
            .size_full()
            .px(px(m.panel_pad_x))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .children(children)
            .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m))
            .into_any_element()
    }

    fn render_tui(
        &mut self,
        rows: Vec<Shown>,
        selected: Option<usize>,
        found: &HashMap<usize, Vec<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, visible) = self.shell.tui_grid();
        // The toolbar's row comes off the list's.
        let visible = visible.saturating_sub(usize::from(!self.buttons().is_empty()));
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let total = rows.len();
        if std::mem::take(&mut self.reveal) {
            crate::file_tree::reveal_rows(&mut self.tui_scroll, selected, total, visible);
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .filter_map(|(at, s)| Some((at, s, self.row(s)?)))
            .map(|(at, s, row)| {
                let is_selected = selected == Some(at);
                let click = entity.clone();
                let indent = 1 + s.depth * TUI_INDENT;
                let chevron = match s.chevron {
                    Some(true) => "▾ ",
                    Some(false) => "▸ ",
                    None => "  ",
                };
                let (glyph, glyph_color) = match row.kind {
                    weep_pack::shown::RowKind::File => {
                        let name = row
                            .location
                            .as_ref()
                            .and_then(|l| l.path.file_name())
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        skin::file_glyph(&name, &theme)
                    }
                    kind => pack_shown::row_glyph(kind)
                        .map_or((" ", theme.text_secondary), |(g, t)| (g, tint(t, &theme))),
                };
                let room = cols.saturating_sub(indent + 4 + 1);
                let text = skin::fit_text(&row.text, room);
                let rest = room.saturating_sub(Cell::text_cols(&text) + 2);
                let secondary = row
                    .secondary
                    .as_deref()
                    .filter(|_| rest > 1)
                    .map(|sec| format!("  {}", skin::fit_text(sec, rest)));
                div()
                    .id(ElementId::NamedInteger(
                        "pack-tool-row".into(),
                        (at - top) as u64,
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
                        click.update(cx, |this, cx| this.click(at, count, cx));
                    })
                    .child(div().w(cell.cols(indent)).flex_shrink_0())
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(theme.icon_primary)
                            .child(chevron),
                    )
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(glyph_color)
                            .child(glyph),
                    )
                    .child(
                        div()
                            .text_color(if is_selected && focused {
                                theme.list_text_focused
                            } else {
                                theme.list_text
                            })
                            .child(crate::file_tree::marked_text(
                                &text,
                                found.get(&at).map_or(&[], Vec::as_slice),
                                None,
                                &theme,
                            )),
                    )
                    .children(secondary.map(|sec| {
                        div()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(sec))
                    }))
                    .into_any_element()
            })
            .collect();
        tui_list(
            "pack-tool-list",
            &entity,
            |this: &mut PackTool| &mut this.tui_scroll,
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
        )
        .into_any_element()
    }
}
