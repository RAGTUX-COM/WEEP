//! The query history's list (the databases pack's revisit, step 11;
//! `weep/database/history`): the statements a connection ran, newest first,
//! in the Goto frame under the toolbar with a search field, as the Keymap
//! and Theme selectors are (`selector_popup.rs`). Each row is the
//! statement's first line with, at its right, when it ran, how long it took
//! and what it gave (`weep_db::history::row_words`), a failure in the error
//! colour; under the rows the selected statement's first lines. The field
//! filters by words, case aside (`weep_db::history::matches`). Enter puts
//! the statement into the SQL file at the caret; Ctrl+Enter (Cmd+Return)
//! runs it again on the connection; Escape or a click outside closes.
//!
//! A list in a popup rather than a tab of the Query Output tool: it is
//! asked for from the SQL file, answered with a key, and gone, as Goto's
//! lists are; it keeps no state and takes no room from the results, and
//! WEEP has no modal dialog tree for DataGrip's history window to be.

use crate::actions::{PopupConfirm, PopupDown, PopupPageDown, PopupPageUp, PopupUp};
use crate::input::{InputEvent, TextInput};
use crate::list_popup::{tui_cols, tui_input_row, tui_row, tui_top, TuiRow};
use crate::scrollbar::{popup_list, popup_max_height};
use crate::search_tool::frame;
use crate::skin::{self, Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    actions, deferred, div, point, prelude::*, px, AnyElement, App, BoxShadow, Context, ElementId,
    Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Global, Render, ScrollHandle,
    SharedString, Window,
};

actions!(
    query_history,
    [
        /// Runs the selected statement again (Ctrl+Enter, Cmd+Return).
        HistoryRunAgain
    ]
);

/// The key context of the list: `Popup`'s keys and its own, on one node, so
/// `QueryHistory > Input` is the field.
const CONTEXT: &str = "Popup QueryHistory";

/// How many lines of the selected statement show under the rows (an
/// estimate, WEEP's own: `docs/fleet-probe.md`, "The database tools").
pub const PREVIEW_LINES: usize = 6;

struct KeysBound;
impl Global for KeysBound {}

/// Ctrl+Enter in the list, the field's own Ctrl+Enter (a submit) given way.
fn bind_keys_once(cx: &mut App) {
    if cx.has_global::<KeysBound>() {
        return;
    }
    cx.set_global(KeysBound);
    let field = "QueryHistory > Input";
    let keys = [
        crate::keymap::key_binding(
            "secondary-enter",
            Box::new(HistoryRunAgain),
            Some("QueryHistory"),
            cx,
        ),
        crate::keymap::key_binding(
            "secondary-enter",
            Box::new(HistoryRunAgain),
            Some(field),
            cx,
        ),
    ];
    cx.bind_keys(keys.into_iter().flatten());
}

/// A run, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    /// The statement whole: what Enter puts in and what runs again.
    pub sql: String,
    /// When, how long, what it gave.
    pub right: String,
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryEvent {
    /// Put the statement into the SQL file at the caret.
    Insert(String),
    /// Run the statement again.
    Run(String),
    Cancel,
}

/// The rows `query` leaves, by index.
pub fn filter(rows: &[HistoryRow], query: &str) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| weep_db::history::matches(&row.sql, query))
        .map(|(ix, _)| ix)
        .collect()
}

/// A statement's lines for the preview: at most `max`, white space at their
/// ends cut, `…` for the rest.
pub fn preview(sql: &str, max: usize) -> Vec<String> {
    let lines: Vec<&str> = sql.lines().map(str::trim_end).collect();
    let mut out: Vec<String> = lines.iter().take(max).map(|l| l.to_string()).collect();
    if lines.len() > max {
        out.push("…".to_string());
    }
    out
}

pub struct HistoryPopup {
    title: SharedString,
    entries: Vec<HistoryRow>,
    input: Entity<TextInput>,
    rows: Vec<usize>,
    selected: usize,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<HistoryEvent> for HistoryPopup {}

impl Focusable for HistoryPopup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl HistoryPopup {
    pub fn new(
        title: impl Into<SharedString>,
        entries: Vec<HistoryRow>,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_keys_once(cx);
        let input = cx.new(|cx| {
            let mut input = TextInput::new("Search statements", cx);
            input.tui_prompt = false;
            input
        });
        cx.subscribe(&input, Self::on_input).detach();
        let rows = filter(&entries, "");
        HistoryPopup {
            title: title.into(),
            entries,
            input,
            rows,
            selected: 0,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }

    fn on_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => {
                let query = self.input.read(cx).text().to_string();
                self.rows = filter(&self.entries, &query);
                self.selected = 0;
                self.scroll.scroll_to_item(0);
                cx.notify();
            }
            InputEvent::Submit { .. } => self.choose(false, cx),
            InputEvent::Cancel => cx.emit(HistoryEvent::Cancel),
            _ => {}
        }
    }

    fn selected_sql(&self) -> Option<&str> {
        let ix = *self.rows.get(self.selected)?;
        Some(self.entries[ix].sql.as_str())
    }

    fn choose(&mut self, run: bool, cx: &mut Context<Self>) {
        let Some(sql) = self.selected_sql().map(str::to_string) else {
            return;
        };
        cx.emit(if run {
            HistoryEvent::Run(sql)
        } else {
            HistoryEvent::Insert(sql)
        });
    }

    fn step(&mut self, delta: isize, wrap: bool, cx: &mut Context<Self>) {
        let len = self.rows.len() as isize;
        if len == 0 {
            return;
        }
        let at = self.selected as isize + delta;
        self.selected = if wrap {
            at.rem_euclid(len)
        } else {
            at.clamp(0, len - 1)
        } as usize;
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, true, cx);
    }

    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, true, cx);
    }

    fn page_up(&mut self, _: &PopupPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-10, false, cx);
    }

    fn page_down(&mut self, _: &PopupPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(10, false, cx);
    }

    fn confirm(&mut self, _: &PopupConfirm, _: &mut Window, cx: &mut Context<Self>) {
        self.choose(false, cx);
    }

    fn run_again(&mut self, _: &HistoryRunAgain, _: &mut Window, cx: &mut Context<Self>) {
        self.choose(true, cx);
    }

    fn click(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.choose(false, cx);
    }

    fn hover(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != ix {
            self.selected = ix;
            cx.notify();
        }
    }

    /// The words in the rows' place where there are none.
    fn empty_words(&self, cx: &App) -> &'static str {
        if self.entries.is_empty() {
            "No statements run on this connection yet"
        } else if self.input.read(cx).text().trim().is_empty() {
            ""
        } else {
            "No statements found"
        }
    }

    fn first_line(&self, ix: usize) -> SharedString {
        weep_db::log::first_line(&self.entries[self.rows[ix]].sql, 200).into()
    }

    fn render_row(&self, ix: usize, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let row = &self.entries[self.rows[ix]];
        let selected = ix == self.selected;
        let click = cx.entity();
        let hover = cx.entity();
        div()
            .h(px(m.goto_row_pitch))
            .flex_shrink_0()
            .child(
                div()
                    .id(ElementId::NamedInteger("history-row".into(), ix as u64))
                    .h(px(m.goto_row_height))
                    .px(px(m.popup_row_pad_x))
                    .flex()
                    .items_center()
                    .gap(px(m.popup_row_pad_x))
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(if selected {
                        theme.list_text_focused
                    } else {
                        theme.list_text
                    })
                    .when(selected, |d| d.bg(theme.list_bg_focused))
                    .on_mouse_move(move |_, _, cx| hover.update(cx, |this, cx| this.hover(ix, cx)))
                    .on_click(move |_, _, cx| click.update(cx, |this, cx| this.click(ix, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(self.first_line(ix)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(if row.failed {
                                theme.text_dangerous
                            } else {
                                theme.text_secondary
                            })
                            .child(SharedString::from(row.right.clone())),
                    ),
            )
            .into_any_element()
    }

    fn render_preview(&self, theme: &Theme, m: &Metrics) -> Option<AnyElement> {
        let sql = self.selected_sql()?;
        let lines = preview(sql, PREVIEW_LINES);
        Some(
            div()
                .flex_shrink_0()
                .mx(px(m.goto_pad - 1.))
                .mb(px(m.run_popup_bottom_pad))
                .px(px(m.popup_row_pad_x))
                .pt(px(m.menu_separator_pad))
                .border_t_1()
                .border_color(theme.popup_separator)
                .font_family(theme.mono_font.clone())
                .text_color(theme.text_secondary)
                .flex()
                .flex_col()
                .children(lines.into_iter().map(|line| {
                    div()
                        .h(px(m.goto_row_pitch))
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(SharedString::from(line))
                }))
                .into_any_element(),
        )
    }
}

impl Render for HistoryPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let viewport = window.viewport_size();
        let margin = px(m.island_margin);
        let width = px(m.goto_width).min(viewport.width - margin * 2.);
        let left = (viewport.width - width) / 2.;
        let field_focused = self.input.read(cx).is_focused(window);
        let rows: Vec<_> = (0..self.rows.len())
            .map(|ix| self.render_row(ix, &theme, &m, cx))
            .collect();
        let empty = self.empty_words(cx);
        let preview = self.render_preview(&theme, &m);
        let close = cx.entity();
        deferred(
            div()
                .id("history-popup")
                .key_context(CONTEXT)
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(Self::up))
                .on_action(cx.listener(Self::down))
                .on_action(cx.listener(Self::page_up))
                .on_action(cx.listener(Self::page_down))
                .on_action(cx.listener(Self::confirm))
                .on_action(cx.listener(Self::run_again))
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |_, cx| cx.emit(HistoryEvent::Cancel));
                })
                .occlude()
                .absolute()
                .left(left)
                .top(px(m.goto_top))
                .w(width)
                .max_h(popup_max_height(viewport, &m))
                .flex()
                .flex_col()
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_goto_bg)
                .font_family(theme.ui_font.clone())
                .text_size(px(m.ui_font_size))
                .text_color(theme.popup_text)
                .overflow_hidden()
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(
                    div()
                        .h(px(m.run_popup_title_height))
                        .pb(px(m.run_popup_title_lift))
                        .px(px(m.goto_pad + m.popup_row_pad_x - 1.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.title.clone()),
                )
                .child(
                    div().px(px(m.goto_pad - 1.)).flex_shrink_0().flex().child(
                        frame(field_focused, window, &theme, &m)
                            .pl(px(m.goto_pad))
                            .child(div().flex_1().min_w_0().h_full().child(self.input.clone())),
                    ),
                )
                .child(
                    popup_list(
                        div()
                            .id("history-rows")
                            .px(px(m.goto_pad - 1.))
                            .pb(px(m.run_popup_bottom_pad))
                            .flex()
                            .flex_col()
                            .children(rows)
                            .when(self.rows.is_empty() && !empty.is_empty(), |d| {
                                d.child(
                                    div()
                                        .h(px(m.goto_row_pitch))
                                        .px(px(m.popup_row_pad_x))
                                        .flex()
                                        .items_center()
                                        .text_color(theme.text_secondary)
                                        .child(empty),
                                )
                            }),
                        "history-scrollbar",
                        &self.scroll,
                        &theme,
                        &m,
                    )
                    .mt(px(m.selector_list_gap)),
                )
                .children(preview),
        )
        .into_any_element()
    }
}

impl HistoryPopup {
    /// The tui skin: a box titled with the connection, the `›` field, a row
    /// each with its time, duration and outcome at the right; the keys in
    /// the bottom edge. No preview: the row's statement is its first line.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let bg = theme.popup_goto_bg;
        let cols = tui_cols(m.goto_width, cell, window);
        let inner = cols - 2;
        let field_focused = self.input.read(cx).is_focused(window);
        let mut body_rows: Vec<AnyElement> = Vec::new();
        for ix in 0..self.rows.len() {
            let row = &self.entries[self.rows[ix]];
            let mut tui = TuiRow::text(self.first_line(ix));
            tui.right = Some(row.right.clone().into());
            let click = cx.entity();
            let hover = cx.entity();
            body_rows.push(
                tui_row(
                    ElementId::NamedInteger("history-row".into(), ix as u64),
                    tui,
                    inner,
                    ix == self.selected,
                    cell,
                    &theme,
                )
                .on_mouse_move(move |_, _, cx| hover.update(cx, |this, cx| this.hover(ix, cx)))
                .on_click(move |_, _, cx| click.update(cx, |this, cx| this.click(ix, cx)))
                .into_any_element(),
            );
        }
        let empty = self.empty_words(cx);
        if body_rows.is_empty() && !empty.is_empty() {
            body_rows.push(
                div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .pl(cell.cols(1))
                    .text_color(theme.text_secondary)
                    .child(empty)
                    .into_any_element(),
            );
        }
        let rows = 4 + body_rows.len();
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(tui_input_row(
                "›",
                field_focused,
                self.input.clone(),
                Vec::new(),
                &theme,
                cell,
            ))
            .child(div().h(px(cell.h)).flex_shrink_0())
            .children(body_rows)
            .into_any_element();
        let close = cx.entity();
        let boxed = skin::boxed(
            cell,
            cols,
            rows,
            vec![skin::title(self.title.to_string(), theme.text_primary)],
            vec![2],
            body,
            bg,
            theme.border_focused,
            &theme,
            m,
        )
        .occlude()
        .child(skin::edge_strip(
            cell,
            rows - 1,
            2,
            cols.saturating_sub(4),
            skin::hints(&[("⏎", "insert"), ("^⏎", "run"), ("esc", "close")], &theme),
            bg,
        ));
        deferred(
            div()
                .id("history-popup")
                .key_context(CONTEXT)
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(Self::up))
                .on_action(cx.listener(Self::down))
                .on_action(cx.listener(Self::page_up))
                .on_action(cx.listener(Self::page_down))
                .on_action(cx.listener(Self::confirm))
                .on_action(cx.listener(Self::run_again))
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |_, cx| cx.emit(HistoryEvent::Cancel));
                })
                .absolute()
                .left(skin::centred_x(window.viewport_size().width, cols, cell))
                .top(cell.rows(tui_top(cell, &m)))
                .child(boxed),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(sql: &str) -> HistoryRow {
        HistoryRow {
            sql: sql.to_string(),
            right: "12:00  1 ms  done".to_string(),
            failed: false,
        }
    }

    #[test]
    fn the_field_filters_by_words() {
        let rows = [
            row("select * from orders"),
            row("UPDATE orders SET paid = true"),
            row("select 1"),
        ];
        assert_eq!(filter(&rows, ""), [0, 1, 2]);
        assert_eq!(filter(&rows, "orders"), [0, 1]);
        assert_eq!(filter(&rows, "set ORDERS"), [1]);
        assert!(filter(&rows, "customers").is_empty());
    }

    #[test]
    fn the_preview_shows_the_first_lines() {
        assert_eq!(preview("select 1", 6), ["select 1"]);
        let long = "a  \nb\nc\nd";
        assert_eq!(preview(long, 2), ["a", "b", "…"]);
        assert_eq!(preview(long, 4), ["a", "b", "c", "d"]);
    }
}
