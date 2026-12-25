//! Fleet's small selectors under the toolbar: the "Keymap" selector
//! (`select-keymap`) and the "Theme" selector (`select-theme`), each opened
//! from the toolbar gear's menu (`docs/fleet-probe.md`, "Settings menu and
//! Keymap"). The Goto frame titled with what it selects, a search field
//! ("Select keymap") that filters the rows, then its entries: choices,
//! rules, group titles never selected ("Custom themes") and rows that lead
//! further ("Edit Keymap..."), which the query filters like the choices. The
//! selection follows the pointer, Up and Down go around the ends, and a move
//! onto a choice is told (the Theme selector previews it). Nothing left says
//! so in Fleet's words ("No keymaps found").
//!
//! The frame, field and rows are the toolchain selector's pieces
//! (`toolchain_popup.rs`), which the probe's 680-wide frame at 64 with 26 px
//! rows matches; the rules are the context menu's separator.

use crate::actions::{PopupConfirm, PopupDown, PopupUp};
use crate::input::{InputEvent, TextInput};
use crate::list_popup::{tui_cols, tui_input_row, tui_row, tui_top, TuiRow};
use crate::scrollbar::{popup_list, popup_max_height};
use crate::search_tool::frame;
use crate::skin::{self, Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    deferred, div, point, prelude::*, px, AnyElement, App, BoxShadow, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, FontWeight, Render, ScrollHandle, SharedString, Window,
};

/// A choice: what choosing it hands back, and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: String,
    pub name: String,
}

/// A line of the selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Choice(Choice),
    /// A row that leads elsewhere ("Edit Keymap..."), filtered by its label
    /// like a choice.
    Action(String),
    /// A group's title, never selected ("Custom themes").
    Header(String),
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SelectorEvent {
    Choose(String),
    /// The selection moved onto a choice (the Theme selector previews it).
    Selected(String),
    /// The action row ("Edit Keymap...").
    Action,
    Cancel,
}

pub struct SelectorPopup {
    title: SharedString,
    entries: Vec<Entry>,
    empty: SharedString,
    input: Entity<TextInput>,
    /// The entries shown, by index.
    rows: Vec<usize>,
    /// The selected one among `rows` (always a choice or an action).
    selected: usize,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
}

impl EventEmitter<SelectorEvent> for SelectorPopup {}

impl Focusable for SelectorPopup {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

fn selectable(e: &Entry) -> bool {
    matches!(e, Entry::Choice(_) | Entry::Action(_))
}

/// The entries `query` leaves: everything for no query; else the choices
/// and actions whose name holds it (case aside), headers and rules gone.
fn filter(entries: &[Entry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| match e {
            _ if q.is_empty() => true,
            Entry::Choice(c) => c.name.to_lowercase().contains(&q),
            Entry::Action(label) => label.to_lowercase().contains(&q),
            Entry::Header(_) | Entry::Separator => false,
        })
        .map(|(ix, _)| ix)
        .collect()
}

/// The first selectable row.
fn first_selected(rows: &[usize], entries: &[Entry]) -> usize {
    rows.iter()
        .position(|&ix| selectable(&entries[ix]))
        .unwrap_or(0)
}

/// The Keymap selector's order: the current choice moved to the top (the
/// probe), the rest as they were.
pub fn current_first(mut entries: Vec<Entry>, current: &str) -> Vec<Entry> {
    if let Some(ix) = entries
        .iter()
        .position(|e| matches!(e, Entry::Choice(c) if c.key == current))
    {
        let e = entries.remove(ix);
        entries.insert(0, e);
    }
    entries
}

impl SelectorPopup {
    /// `selected`: the key of the choice selected first (else the first row).
    pub fn new(
        title: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        entries: Vec<Entry>,
        selected: Option<String>,
        empty: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = placeholder.into();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.tui_prompt = false;
            input
        });
        cx.subscribe(&input, Self::on_input).detach();
        let mut popup = SelectorPopup {
            title: title.into(),
            entries,
            empty: empty.into(),
            input,
            rows: Vec::new(),
            selected: 0,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        };
        popup.rows = filter(&popup.entries, "");
        popup.selected = selected
            .and_then(|key| {
                popup
                    .rows
                    .iter()
                    .position(|&ix| matches!(&popup.entries[ix], Entry::Choice(c) if c.key == key))
            })
            .unwrap_or_else(|| first_selected(&popup.rows, &popup.entries));
        popup.scroll.scroll_to_item(popup.selected);
        popup
    }

    fn on_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => self.refilter(cx),
            InputEvent::Submit { .. } => self.confirm_selected(cx),
            InputEvent::Cancel => cx.emit(SelectorEvent::Cancel),
            _ => {}
        }
    }

    pub(crate) fn set_entries(
        &mut self,
        entries: Vec<Entry>,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.entries = entries;
        self.empty = empty.into();
        self.refilter(cx);
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_string();
        self.rows = filter(&self.entries, &query);
        self.selected = first_selected(&self.rows, &self.entries);
        self.scroll.scroll_to_item(self.selected);
        self.selection_moved(cx);
        cx.notify();
    }

    fn selection_moved(&mut self, cx: &mut Context<Self>) {
        if let Some(Entry::Choice(c)) = self.rows.get(self.selected).map(|&ix| &self.entries[ix]) {
            cx.emit(SelectorEvent::Selected(c.key.clone()));
        }
    }

    /// Up and Down through the selectable rows, around the ends.
    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let len = self.rows.len() as isize;
        if len == 0 || !self.rows.iter().any(|&ix| selectable(&self.entries[ix])) {
            return;
        }
        let mut at = self.selected as isize;
        loop {
            at = (at + delta).rem_euclid(len);
            if selectable(&self.entries[self.rows[at as usize]]) {
                break;
            }
        }
        self.selected = at as usize;
        self.scroll.scroll_to_item(self.selected);
        self.selection_moved(cx);
        cx.notify();
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn confirm(&mut self, _: &PopupConfirm, _: &mut Window, cx: &mut Context<Self>) {
        self.confirm_selected(cx);
    }

    fn confirm_selected(&mut self, cx: &mut Context<Self>) {
        let event = match self.rows.get(self.selected).map(|&ix| &self.entries[ix]) {
            Some(Entry::Choice(c)) => SelectorEvent::Choose(c.key.clone()),
            Some(Entry::Action(_)) => SelectorEvent::Action,
            _ => return,
        };
        cx.emit(event);
    }

    fn click(&mut self, ix: usize, cx: &mut Context<Self>) {
        if selectable(&self.entries[self.rows[ix]]) {
            self.selected = ix;
            self.confirm_selected(cx);
        }
    }

    /// The selection follows the pointer (the probe).
    fn hover(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != ix && selectable(&self.entries[self.rows[ix]]) {
            self.selected = ix;
            self.selection_moved(cx);
            cx.notify();
        }
    }

    fn label(&self, ix: usize) -> SharedString {
        match &self.entries[self.rows[ix]] {
            Entry::Choice(c) => c.name.clone().into(),
            Entry::Action(label) | Entry::Header(label) => label.clone().into(),
            Entry::Separator => SharedString::default(),
        }
    }

    fn render_row(&self, ix: usize, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let entry = &self.entries[self.rows[ix]];
        match entry {
            // The context menu's separator, 8 px either side (the probe).
            Entry::Separator => {
                return div()
                    .my(px(m.menu_separator_pad))
                    .mx(px(m.popup_row_pad_x / 2.))
                    .h(px(1.))
                    .flex_shrink_0()
                    .bg(theme.popup_separator)
                    .into_any_element()
            }
            Entry::Header(_) => {
                return div()
                    .h(px(m.goto_row_pitch))
                    .px(px(m.popup_row_pad_x))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .text_color(theme.text_secondary)
                    .child(self.label(ix))
                    .into_any_element()
            }
            _ => {}
        }
        let selected = ix == self.selected;
        let text_color = if selected {
            theme.list_text_focused
        } else {
            theme.list_text
        };
        let click = cx.entity();
        let hover = cx.entity();
        div()
            .h(px(m.goto_row_pitch))
            .flex_shrink_0()
            .child(
                div()
                    .id(ElementId::NamedInteger("selector-row".into(), ix as u64))
                    .h(px(m.goto_row_height))
                    .px(px(m.popup_row_pad_x))
                    .flex()
                    .items_center()
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(text_color)
                    .when(selected, |d| d.bg(theme.list_bg_focused))
                    .on_mouse_move(move |_, _, cx| hover.update(cx, |this, cx| this.hover(ix, cx)))
                    .on_click(move |_, _, cx| click.update(cx, |this, cx| this.click(ix, cx)))
                    .child(self.label(ix)),
            )
            .into_any_element()
    }
}

impl Render for SelectorPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_selector(window, cx);
        let viewport = window.viewport_size();
        let margin = px(m.island_margin);
        let width = px(m.goto_width).min(viewport.width - margin * 2.);
        let left = (viewport.width - width) / 2.;
        let field_focused = self.input.read(cx).is_focused(window);
        let rows: Vec<_> = (0..self.rows.len())
            .map(|ix| self.render_row(ix, &theme, &m, cx))
            .collect();
        let close = cx.entity();
        deferred(
            div()
                .id("selector-popup")
                .key_context("Popup")
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(Self::up))
                .on_action(cx.listener(Self::down))
                .on_action(cx.listener(Self::confirm))
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |_, cx| cx.emit(SelectorEvent::Cancel));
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
                .font_weight(crate::theme::UI_LABEL_WEIGHT)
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
                            .id("selector-rows")
                            .px(px(if cfg!(target_os = "windows") {
                                m.panel_pad_x
                            } else {
                                m.goto_pad
                            } - 1.))
                            .pb(px(m.run_popup_bottom_pad))
                            .flex()
                            .flex_col()
                            .children(rows)
                            // Nothing matches: Fleet's words ("No keymaps
                            // found") in the rows' place.
                            .when(self.rows.is_empty(), |d| {
                                d.child(
                                    div()
                                        .h(px(m.goto_row_pitch))
                                        .px(px(m.popup_row_pad_x))
                                        .flex()
                                        .items_center()
                                        .text_color(theme.text_secondary)
                                        .child(self.empty.clone()),
                                )
                            }),
                        "selector-scrollbar",
                        &self.scroll,
                        &theme,
                        &m,
                    )
                    .mt(px(m.selector_list_gap)),
                ),
        )
        .into_any_element()
    }
}

impl SelectorPopup {
    /// The tui skin: a box titled with what it selects, the `›` input row,
    /// a row each, the rules on rows of their own, the headers dim.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let bg = theme.popup_goto_bg;
        let cols = tui_cols(m.goto_width, cell, window);
        let inner = cols - 2;
        let field_focused = self.input.read(cx).is_focused(window);
        let mut body_rows: Vec<AnyElement> = Vec::new();
        let mut rules = vec![2];
        for ix in 0..self.rows.len() {
            match &self.entries[self.rows[ix]] {
                Entry::Separator => {
                    // The rule's own row, drawn by the box.
                    rules.push(body_rows.len() + 3);
                    body_rows.push(div().h(px(cell.h)).flex_shrink_0().into_any_element());
                    continue;
                }
                Entry::Header(h) => {
                    body_rows.push(
                        div()
                            .h(px(cell.h))
                            .flex_shrink_0()
                            .pl(cell.cols(1))
                            .text_color(theme.text_secondary)
                            .child(h.clone())
                            .into_any_element(),
                    );
                    continue;
                }
                _ => {}
            }
            let click = cx.entity();
            let hover = cx.entity();
            body_rows.push(
                tui_row(
                    ElementId::NamedInteger("selector-row".into(), ix as u64),
                    TuiRow::text(self.label(ix).to_string()),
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
            rules,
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
            skin::hints(&[("⏎", "choose"), ("esc", "close")], &theme),
            bg,
        ));
        deferred(
            div()
                .id("selector-popup")
                .key_context("Popup")
                .track_focus(&self.focus_handle)
                .on_action(cx.listener(Self::up))
                .on_action(cx.listener(Self::down))
                .on_action(cx.listener(Self::confirm))
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |_, cx| cx.emit(SelectorEvent::Cancel));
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

    fn entries() -> Vec<Entry> {
        let mut e: Vec<Entry> = ["Fleet", "IntelliJ IDEA", "VS Code"]
            .iter()
            .map(|n| {
                Entry::Choice(Choice {
                    key: n.to_lowercase(),
                    name: n.to_string(),
                })
            })
            .collect();
        e.push(Entry::Separator);
        e.push(Entry::Action("Edit Keymap...".into()));
        e
    }

    #[test]
    fn the_query_filters_choices_and_the_action_alike() {
        let e = entries();
        assert_eq!(filter(&e, ""), vec![0, 1, 2, 3, 4]);
        assert_eq!(filter(&e, "code"), vec![2]);
        assert_eq!(filter(&e, "map"), vec![4]);
        assert!(filter(&e, "nothing").is_empty());
    }

    #[test]
    fn the_current_choice_goes_first() {
        let e = current_first(entries(), "vs code");
        assert_eq!(
            e[0],
            Entry::Choice(Choice {
                key: "vs code".into(),
                name: "VS Code".into()
            })
        );
        assert_eq!(e.len(), 5);
        let rows = filter(&e, "");
        assert_eq!(first_selected(&rows, &e), 0);
        // A header is never selected first.
        let mut h = vec![Entry::Header("Custom themes".into())];
        h.extend(entries());
        assert_eq!(first_selected(&filter(&h, ""), &h), 1);
    }
}
