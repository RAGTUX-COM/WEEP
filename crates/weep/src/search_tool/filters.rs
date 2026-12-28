use super::{Filter, SearchTool};
use crate::actions::{PopupCancel, PopupDown, PopupUp};
use crate::assets::icon;
use crate::focus_cycle::{self, FocusNext, FocusPrev};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, point, prelude::*, px, size, AnyElement, Bounds, BoxShadow, Context, Div, Focusable,
    MouseButton, Window,
};
use std::cell::Cell;
use std::rc::Rc;

impl SearchTool {
    fn toggle_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_open = !self.menu_open;
        if self.menu_open {
            self.filter_return = window.focused(cx);
            self.step_filter(true, window, cx);
        } else {
            // Toggling Scope or File Mask may have removed the focused field.
            self.filter_return
                .take()
                .filter(|handle| self.focus_stops(cx).contains(handle))
                .unwrap_or_else(|| self.focus_handle(cx))
                .focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn filter_button(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let entity = cx.entity();
        let button = div()
            .id("search-sliders")
            .tooltip(Tooltip::text("Search Filters"))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .size(px(m.search_sliders_button))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.button_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.ghost_hovered))
            .when(self.menu_open, |d| d.bg(theme.ghost_hovered))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_filters(window, cx)))
            .child(icon(
                "weep/sliders-outline",
                m.icon_size,
                theme.icon_primary,
            ));
        let button = focus_cycle::stop(button, &self.sliders_focus, move |window, cx| {
            entity.update(cx, |this, cx| this.toggle_filters(window, cx));
        });
        div()
            .relative()
            .flex_shrink_0()
            .child(focus_cycle::ring(
                button,
                self.sliders_focus.is_focused(window),
                m.button_radius,
                theme,
                m,
            ))
            .when(self.menu_open, |d| {
                d.child(self.filter_menu(theme, m, window, cx))
            })
    }

    fn filter_menu(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let header = |text: &'static str| {
            div()
                .h(px(m.search_menu_header))
                .flex_shrink_0()
                .pl(px(m.menu_row_pad_x))
                .flex()
                .items_center()
                .text_color(theme.text_secondary)
                .child(text)
        };
        let row = |id: &'static str, label: &'static str, on: bool, which: Filter| {
            let entity = cx.entity();
            let handle = &self.filter_focus[which as usize];
            let line = div()
                .id(id)
                .relative()
                .h(px(m.menu_row_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .rounded(px(m.tree_row_radius))
                .cursor_pointer()
                .text_color(theme.popup_text)
                .when(handle.is_focused(window), |d| d.bg(theme.list_bg_focused))
                .on_mouse_move(cx.listener(move |this, _, window, cx| {
                    let handle = &this.filter_focus[which as usize];
                    if !handle.is_focused(window) {
                        handle.focus(window, cx);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_filter(which, cx)))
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
                );
            focus_cycle::stop(line, handle, move |_, cx| {
                entity.update(cx, |this, cx| this.toggle_filter(which, cx))
            })
        };
        let rows = div()
            .id("search-filters")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.filter_scroll)
            .flex()
            .flex_col()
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
            ));
        let trigger = Rc::new(Cell::new(Bounds::default()));
        let outside = trigger.clone();
        let menu = div()
            .id("search-sliders-menu")
            .key_context("Popup")
            .occlude()
            .size_full()
            .p(px(m.panel_pad_x))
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
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down_out(cx.listener(
                move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if this.menu_open && !outside.get().contains(&event.position) {
                        this.toggle_filters(window, cx);
                    }
                },
            ))
            .on_action(
                cx.listener(|this, _: &PopupUp, window, cx| this.step_filter(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &PopupDown, window, cx| this.step_filter(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FocusPrev, window, cx| this.step_filter(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FocusNext, window, cx| this.step_filter(true, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PopupCancel, window, cx| {
                this.toggle_filters(window, cx);
            }))
            .child(focus_cycle::scrolls(&self.filter_scroll))
            .child(rows)
            .child(focus_cycle::scrolls_end())
            .child(crate::scrollbar::menu_scrollbar(
                "search-filter-scroll",
                &self.filter_scroll,
                theme,
                m,
            ));
        let height = 2. * (m.panel_pad_x + 1. + m.search_menu_header) + 3. * m.menu_row_height;
        let desired = size(px(m.search_menu_width), px(height.ceil()));
        let margin = px(m.island_margin);
        let gap = px(m.search_menu_gap);
        crate::menu_placement::overlay(menu, move |slot, viewport, _| {
            trigger.set(slot);
            crate::menu_placement::context_menu(
                slot.origin,
                desired,
                viewport.size,
                size(margin, margin),
                Some((slot, px(0.))),
                -gap,
            )
        })
        .into_any_element()
    }

    fn step_filter(&self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        focus_cycle::step(&self.filter_focus, forward, window, cx);
        cx.notify();
    }
}
