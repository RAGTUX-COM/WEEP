//! The form that asks a statement's parameters for their values before it
//! runs (the databases pack, step 18; `weep_db::params`): a row per value in
//! the prompt's frame under the toolbar, each named by its marker with what
//! stands before it in the statement. Enter runs, Tab and Shift+Tab (and Up
//! and Down) move, Escape closes. It is not modal: the editor under it stays
//! in use, and the form stays until it is answered or closed. What the fields hold is
//! the workspace's to remember (`workspace/query_params.rs`), closed or not.

use crate::actions::{PopupCancel, PopupConfirm, PopupDown, PopupUp};
use crate::input::{InputEvent, TextInput};
use crate::list_popup::{tui_cols, tui_top};
use crate::popup::{PROMPT_FIELD_HEIGHT, PROMPT_MAX_ROWS, PROMPT_TOP, PROMPT_WIDTH};
use crate::scrollbar::popup_scrollbar;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    deferred, div, point, prelude::*, px, AnyElement, App, BoxShadow, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, MouseButton, ScrollHandle, SharedString, Window,
};
use weep_db::params::Slot;

const TITLE: &str = "Statement Parameters";
/// Under the fields: how a value is read (`weep_db::params::parse`).
const HINT: &str = "Empty is NULL; in single quotes a number or a word is a text";
/// A char's width in the mono font, of its size (JetBrains Mono's).
const MONO_ADVANCE: f32 = 0.6;
const PLACEHOLDER: &str = "NULL";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamsEvent {
    /// Enter: the run goes on with the fields' texts ([`ParamsPopup::texts`]).
    Run,
    Cancel,
}

pub struct ParamsPopup {
    rows: Vec<(Slot, Entity<TextInput>)>,
    /// The field that had the focus last.
    current: usize,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
}

impl EventEmitter<ParamsEvent> for ParamsPopup {}

impl Focusable for ParamsPopup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.rows[self.current].1.read(cx).focus_handle(cx)
    }
}

/// `context` in `room` chars, cut at its start: its end says which value
/// it is.
pub fn cut_start(context: &str, room: usize) -> String {
    let over = context.chars().count().saturating_sub(room);
    match (over, room) {
        (0, _) => context.to_string(),
        (_, 0) => String::new(),
        _ => {
            let end: String = context.chars().skip(over + 1).collect();
            format!("…{}", end.trim_start_matches('…'))
        }
    }
}

/// The field after `at` (before it with `back`), round the ends.
pub fn next_field(at: usize, count: usize, back: bool) -> usize {
    match (back, count) {
        (_, 0) => 0,
        (false, _) => (at + 1) % count,
        (true, _) => (at + count - 1) % count,
    }
}

impl ParamsPopup {
    /// `slots`, one or more, each with the text its field starts with.
    pub fn new(slots: Vec<(Slot, String)>, cx: &mut Context<Self>) -> Self {
        let rows = slots
            .into_iter()
            .map(|(slot, text)| {
                let input = cx.new(|cx| {
                    let mut input = TextInput::new(PLACEHOLDER, cx);
                    input.tui_prompt = false;
                    input
                });
                if !text.is_empty() {
                    input.update(cx, |i, cx| i.set_text(&text, cx));
                }
                cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Submit { .. } => cx.emit(ParamsEvent::Run),
                    InputEvent::Cancel => cx.emit(ParamsEvent::Cancel),
                    InputEvent::Tab { shift } => this.go(*shift, cx),
                    InputEvent::Changed => {}
                })
                .detach();
                (slot, input)
            })
            .collect();
        ParamsPopup {
            rows,
            current: 0,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
        }
    }

    /// Each field's text, in the slots' order.
    pub fn texts(&self, cx: &App) -> Vec<String> {
        let text = |row: &(Slot, Entity<TextInput>)| row.1.read(cx).text().to_string();
        self.rows.iter().map(text).collect()
    }

    pub fn slots(&self) -> Vec<Slot> {
        self.rows.iter().map(|row| row.0.clone()).collect()
    }

    /// To the next field, its text selected; focused by the render, which
    /// has the window.
    fn go(&mut self, back: bool, cx: &mut Context<Self>) {
        self.current = next_field(self.current, self.rows.len(), back);
        self.scroll.scroll_to_item(self.current);
        let input = self.rows[self.current].1.clone();
        input.update(cx, |i, cx| i.select_all(cx));
        let handle = input.read(cx).focus_handle(cx);
        if let Some(window) = cx.active_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| handle.focus(window, cx));
            });
        }
        cx.notify();
    }

    fn keys(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.key_context("Popup")
            .on_action(cx.listener(|this, _: &PopupUp, _, cx| this.go(true, cx)))
            .on_action(cx.listener(|this, _: &PopupDown, _, cx| this.go(false, cx)))
            .on_action(cx.listener(|_, _: &PopupConfirm, _, cx| cx.emit(ParamsEvent::Run)))
            .on_action(cx.listener(|_, _: &PopupCancel, _, cx| cx.emit(ParamsEvent::Cancel)))
    }
}

impl Render for ParamsPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A click into another field moves the current one.
        let focused = |row: &(Slot, Entity<TextInput>)| row.1.read(cx).is_focused(window);
        if let Some(at) = self.rows.iter().position(focused) {
            self.current = at;
        }
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let width = px(PROMPT_WIDTH * m.zoom);
        let viewport = window.viewport_size();
        let field_h = PROMPT_FIELD_HEIGHT * m.zoom;
        let border = crate::theme::device_line(window, m.input_focus_border);
        let mut rows: Vec<AnyElement> = Vec::new();
        // Half the form for the names, in the mono font's chars.
        let half = PROMPT_WIDTH * m.zoom / 2. - 2. * m.popup_row_pad_x - m.popup_pad;
        let chars = (half / (m.ui_font_size * MONO_ADVANCE)) as usize;
        for (ix, (slot, input)) in self.rows.iter().enumerate() {
            let ring = input.read(cx).is_focused(window);
            let room = chars.saturating_sub(slot.name.chars().count() + 1);
            let click = input.read(cx).focus_handle(cx);
            rows.push(
                div()
                    .id(ElementId::NamedInteger("params-row".into(), ix as u64))
                    // Room for the focus ring, which is outside the field.
                    .p(px(m.focus_outline))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(m.popup_pad))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        click.focus(window, cx);
                    })
                    .child(
                        div()
                            .w_1_2()
                            .flex_shrink_0()
                            .pl(px(m.popup_row_pad_x))
                            .flex()
                            .justify_end()
                            .gap(px(m.tree_icon_gap))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .font_family(theme.mono_font.clone())
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(theme.text_secondary)
                                    .child(SharedString::from(cut_start(&slot.context, room))),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(theme.text_primary)
                                    .child(SharedString::from(slot.name.clone())),
                            ),
                    )
                    .child(
                        div()
                            .h(px(field_h))
                            .flex_1()
                            .min_w_0()
                            .px(px(m.find_bar_pad_left))
                            .flex()
                            .items_center()
                            .rounded(px(m.input_radius))
                            .bg(theme.input_bg)
                            .map(|d| match ring {
                                true => d
                                    .relative()
                                    .border(border)
                                    .border_color(theme.input_focus_border)
                                    .child(crate::dialog::focus_ring(
                                        border,
                                        m.focus_outline,
                                        m.input_radius,
                                        theme.input_focus_outline,
                                    )),
                                false => d.border(px(1.)).border_color(theme.input_border),
                            })
                            .child(div().flex_1().min_w_0().h_full().child(input.clone())),
                    )
                    .into_any_element(),
            );
        }
        let shown = self.rows.len().min(PROMPT_MAX_ROWS) as f32;
        let list_height = px((field_h + 2. * m.focus_outline) * shown);
        let line = |text: &'static str| {
            div()
                .flex_shrink_0()
                .px(px(m.popup_row_pad_x))
                .text_color(theme.text_secondary)
                .child(text)
        };
        let root = div().id("params-form");
        deferred(
            self.keys(root, cx)
                .occlude()
                .absolute()
                .left((viewport.width - width) / 2.)
                .top(px(PROMPT_TOP * m.zoom))
                .w(width)
                .max_h((viewport.height - px(PROMPT_TOP * m.zoom + m.island_margin)).max(px(0.)))
                .flex()
                .flex_col()
                .p(px(m.popup_pad))
                .gap(px(m.popup_pad))
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .font(theme.ui_font.clone())
                .text_size(gpui::rems(1.))
                .text_color(theme.popup_text)
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(line(TITLE))
                .child(
                    div()
                        .relative()
                        .h(list_height)
                        .min_h_0()
                        .child(
                            div()
                                .id("params-list")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .flex()
                                .flex_col()
                                .children(rows),
                        )
                        .child(popup_scrollbar(
                            "params-scrollbar",
                            &self.scroll,
                            &theme,
                            &m,
                        )),
                )
                .child(line(HINT)),
        )
        .into_any_element()
    }
}

impl ParamsPopup {
    /// The prompt's box (`docs/tui-skin.md`, Prompts) with a `›` field a
    /// row, its name before it, and the hint above the keys.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let cols = tui_cols(PROMPT_WIDTH * m.zoom, cell, window);
        let total = self.rows.len();
        let visible = total.min(PROMPT_MAX_ROWS);
        self.tui_scroll.follow(self.current, total, visible);
        let top = self.tui_scroll.top;
        let inner = cols - 2;
        let name_cols = inner / 2;
        let mut fields: Vec<AnyElement> = Vec::new();
        for (slot, input) in self.rows.iter().skip(top).take(visible) {
            let focused = input.read(cx).is_focused(window);
            let click = input.read(cx).focus_handle(cx);
            let name = Cell::text_cols(&slot.name);
            let room = name_cols.saturating_sub(name + 3);
            let context = cut_start(&slot.context, room);
            let pad = name_cols.saturating_sub(name + 2 + context.chars().count());
            fields.push(
                div()
                    .h(px(cell.h))
                    .w(cell.cols(inner))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        click.focus(window, cx);
                    })
                    .child(div().w(cell.cols(pad)).flex_shrink_0())
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(format!("{context} "))),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(theme.text_primary)
                            .child(SharedString::from(format!("{} ", slot.name))),
                    )
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(match focused {
                                true => theme.input_focus_border,
                                false => theme.text_tertiary,
                            })
                            .child("›"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .bg(theme.input_bg)
                            .child(input.clone()),
                    )
                    .into_any_element(),
            );
        }
        let rows = visible + 3;
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .on_scroll(cx.listener(move |this, e, _, cx| {
                if this.tui_scroll.wheel(e, cell, total, visible) {
                    cx.notify();
                }
            }))
            .children(fields)
            .child(
                div()
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .pl(cell.cols(1))
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(skin::fit_text(HINT, inner - 1))),
            )
            .into_any_element();
        let bg = theme.popup_bg;
        let keys = [("⏎", "run"), ("⇥", "next"), ("esc", "cancel")];
        let root = div().id("params-form");
        deferred(
            self.keys(root, cx)
                .absolute()
                .left(skin::centred_x(window.viewport_size().width, cols, cell))
                .top(cell.rows(tui_top(cell, &m)))
                .child(
                    skin::boxed(
                        cell,
                        cols,
                        rows,
                        vec![skin::title(TITLE, theme.text_primary)],
                        Vec::new(),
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
                        skin::hints(&keys, &theme),
                        bg,
                    ))
                    .child(crate::list_popup::tui_scrollbar(
                        cell,
                        cols - 1,
                        1,
                        visible + 1,
                        top,
                        visible,
                        total,
                        &theme,
                        m,
                    )),
                ),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_before_a_value_is_cut_at_its_start() {
        assert_eq!(cut_start("where id =", 10), "where id =");
        assert_eq!(cut_start("where id =", 5), "…id =");
        assert_eq!(cut_start("…where id =", 6), "… id =");
        assert_eq!(cut_start("where id =", 0), "");
    }

    #[test]
    fn tab_goes_round_the_fields() {
        assert_eq!(next_field(0, 3, false), 1);
        assert_eq!(next_field(2, 3, false), 0);
        assert_eq!(next_field(0, 3, true), 2);
        assert_eq!(next_field(0, 1, true), 0);
        assert_eq!(next_field(0, 0, false), 0);
    }
}
