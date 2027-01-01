//! A panel's tab row with more tabs than fit (`docs/fleet-probe.md`, "A
//! panel's tab row too narrow for its tabs"): Fleet's row scrolls under
//! its `+`, which stays at the row's end; the wheel moves it, a tab that
//! becomes the active one (or is clicked) is brought into view, and a cut
//! end fades out. `tiling::RowScroll` decides all of it; this reads the
//! row as gpui laid it out and moves its scroll handle. Both skins' rows
//! use it (`render_panel_tabs`, `render_tui_panel`), the tui skin's in
//! whole cells.
//!
//! Every tab row, an editor split's too, brings its selected tab back into
//! view when the row's width changes (`row_follow`; "A tab row that changes
//! its width").

use super::*;
use crate::tiling::{RowScroll, Slot};
use gpui::AnyElement;

pub(super) fn close_button(theme: &Theme, m: &Metrics) -> Stateful<Div> {
    let hovered = theme.tab_close_icon_hovered;
    div()
        .id("tab-close")
        .group("tab-close")
        .size(px(m.icon_size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .tooltip(Tooltip::action("close-tab"))
        .child(
            icon(
                "expui/general/closeSmall",
                m.icon_size,
                theme.tab_close_icon,
            )
            .group_hover("tab-close", move |s| s.text_color(hovered)),
        )
}

impl Workspace {
    /// The tab row whose active tab's own focus handle is the window's
    /// focused one: a panel half's tool, a split's tab. None while the
    /// focus is elsewhere or deeper inside a tab.
    pub(super) fn focus_row(&self, window: &Window, cx: &App) -> Option<crate::tiling::RowId> {
        use crate::tiling::RowId;
        for side in Side::ALL {
            let panel = self.panel(side);
            if !panel.open {
                continue;
            }
            for half in &panel.halves {
                let tool = half.tools.get(half.active).copied();
                let focus = tool.and_then(|tool| self.tool_focus(tool, cx));
                if focus.is_some_and(|f| f.is_focused(window)) {
                    return Some(RowId::Half(side, half.id));
                }
            }
        }
        self.panes
            .iter()
            .find(|pane| {
                pane.active_tab()
                    .is_some_and(|tab| tab.focus_handle(cx).is_focused(window))
            })
            .map(|pane| RowId::Pane(pane.id))
    }

    /// Whether a panel half's row has the keyboard focus, for its selected
    /// tab's fill (`tiling::row_holds_focus`).
    pub(super) fn half_holds_focus(&self, side: Side, h: usize, window: &Window, cx: &App) -> bool {
        let half = &self.panel(side).halves[h];
        crate::tiling::row_holds_focus(
            crate::tiling::RowId::Half(side, half.id),
            self.focus_row(window, cx),
            half.focus_handle.contains_focused(window, cx),
        )
    }

    /// A half's tab row as last laid out, and how far it is scrolled.
    pub(super) fn tab_row_scroll(half: &Half) -> (RowScroll, f32) {
        row_scroll(&half.tab_scroll)
    }

    /// The active tab's place among the row's children: none during a
    /// drag, when the row shows a gap or lacks the dragged tab.
    pub(super) fn half_active_slot(&self, side: Side, h: usize) -> Option<usize> {
        let half = self.panel(side).halves.get(h)?;
        active_slot(&self.half_row(side, h), half.tools.len(), half.active)
    }

    /// A wheel event over a half's tabs: `line` is what one line of the
    /// wheel moves them (a notch is three lines on Linux and Windows; a
    /// touchpad's pixels move them as they are).
    pub(super) fn tab_row_wheel(
        &mut self,
        side: Side,
        h: usize,
        event: &gpui::ScrollEvent,
        line: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(half) = self.panel(side).halves.get(h) else {
            return;
        };
        let (row, at) = row_scroll(&half.tab_scroll);
        if row.max() <= 0. {
            return;
        }
        // The row has one axis: a vertical wheel moves it too.
        let to = match event.delta {
            gpui::ScrollDelta::Lines(lines) => {
                let turned = if lines.x != 0. { lines.x } else { lines.y };
                row.wheel(at, turned, line)
            }
            gpui::ScrollDelta::Pixels(by) => {
                let by = if by.x != px(0.) { by.x } else { by.y };
                row.wheel(at, f32::from(by), 1.)
            }
        };
        cx.stop_propagation();
        if to == at {
            return;
        }
        half.tab_scroll.set_offset(point(px(-to), px(0.)));
        // The row's scroll bar shows for a while after the wheel.
        half.tab_scrolled.set(Some(std::time::Instant::now()));
        let shown = std::time::Duration::from_millis(crate::theme::metrics::PANEL_TAB_BAR_MS);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(shown).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// The selected tab's place among an editor row's children: none during
    /// a drag that has the row's gap or one of its tabs, as in a panel's.
    pub(super) fn pane_active_slot(&self, p: usize) -> Option<usize> {
        let pane = self.panes.get(p)?;
        active_slot(&self.pane_row(p), pane.tabs.len(), pane.active?)
    }

    /// Laid after a panel row's tabs: [`row_follow`] with the half's active
    /// tool, which is brought in when it is not the one last shown.
    pub(super) fn tab_row_follow(view: EntityId, half: &Half, row: RowFollow) -> impl IntoElement {
        let active = half.tools.get(half.active).copied().map(RowTab::Tool);
        row_follow(view, &half.tab_scroll, &half.tab_revealed, active, row)
    }

    pub(super) fn pane_row_follow(view: EntityId, pane: &Pane, row: RowFollow) -> impl IntoElement {
        let active = pane.active_tab().map(|tab| RowTab::Editor(tab.id()));
        row_follow(view, &pane.scroll, &pane.revealed, active, row)
    }
}

/// What a row had when it last brought its selected tab into view.
#[derive(Clone, Copy, Default)]
pub(super) struct Revealed {
    tab: Option<RowTab>,
    /// The width its tabs showed in.
    width: f32,
    /// A search tab can grow under the pointer as the query is typed.
    tab_width: f32,
}

/// Where a row's selected tab lies, for [`row_follow`].
pub(super) struct RowFollow {
    /// Its place among the row's children, none while a drag has the row.
    pub slot: Option<usize>,
    /// How far clear of the view's ends the tab is shown.
    pub pad: f32,
    /// The row's padding before its first tab.
    pub lead: f32,
    /// The cell whose whole multiples the scroll keeps to (the tui skin's
    /// panel rows).
    pub step: Option<f32>,
}

/// Brings a row's selected tab into view when `active` is not the tab last
/// shown or the row's width changed (`tiling::RowScroll::follow`) and, with
/// a step, keeps the scroll on whole cells. The tabs are the scrolling
/// element's only children, in the row's order. A scroll it changes shows a
/// frame later, when `view` (the workspace) draws the row again.
fn row_follow(
    view: EntityId,
    handle: &ScrollHandle,
    revealed: &Rc<Cell<Revealed>>,
    active: Option<RowTab>,
    follow: RowFollow,
) -> impl IntoElement {
    let was_scrollable = handle.max_offset().x > px(0.5);
    let handle = handle.clone();
    let revealed = revealed.clone();
    canvas(
        move |_, window, _| {
            let (row, at) = row_scroll(&handle);
            let mut to = row.clamp(at);
            let first = handle.bounds_for_item(0);
            let tab = follow.slot.and_then(|slot| handle.bounds_for_item(slot));
            if let (Some(first), Some(tab)) = (first, tab) {
                let start = f32::from(tab.left() - first.left()) + follow.lead;
                let end = start + f32::from(tab.size.width);
                let was = revealed.get();
                let tab_width = f32::from(tab.size.width);
                let resized = matches!(active, Some(RowTab::Tool(tab)) if tab.tool == Tool::Search)
                    && was.tab_width != tab_width;
                to = row.follow(
                    was.width,
                    was.tab != active || resized,
                    to,
                    (start, end),
                    follow.pad,
                );
                revealed.set(Revealed {
                    tab: active,
                    width: row.view,
                    tab_width,
                });
            }
            if let Some(step) = follow.step {
                to = row.snapped(to, step);
            }
            let moved = (to - at).abs() > 0.01;
            if moved {
                handle.set_offset(point(px(-to), px(0.)));
            }
            if moved || was_scrollable != (row.max() > 0.5) {
                window.on_next_frame(move |_, cx| cx.notify(view));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// The place of the row's `active` tab of `tabs` among its slots: none when
/// the row shows a gap or lacks the dragged tab.
fn active_slot(row: &[Slot], tabs: usize, active: usize) -> Option<usize> {
    if row.len() != tabs || row.contains(&Slot::Gap) {
        return None;
    }
    row.iter()
        .position(|slot| matches!(slot, Slot::Tab { index, .. } if *index == active))
}

/// The row behind `handle` as gpui last laid it out, and its scroll.
fn row_scroll(handle: &ScrollHandle) -> (RowScroll, f32) {
    let view = f32::from(handle.bounds().size.width);
    let row = RowScroll {
        view,
        content: view + f32::from(handle.max_offset().x),
    };
    (row, -f32::from(handle.offset().x))
}

#[derive(Clone, Copy)]
pub(super) enum TabStyle {
    Normal,
    Compact,
    Tui(crate::skin::Cell),
}

impl TabStyle {
    pub(super) fn compact(self) -> bool {
        matches!(self, Self::Compact)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Navigation {
    None,
    Arrows,
    Picker,
}

struct EditorRow {
    navigation: Navigation,
    style: TabStyle,
    preview_in_menu: bool,
}

impl EditorRow {
    fn layout(room: f32, m: &Metrics, preview: bool, multiple: bool, overflow: bool) -> Self {
        let tab = 2. * (m.editor_tab_border + m.icon_size)
            + m.editor_tab_pad_left
            + m.editor_tab_pad_right
            + m.editor_tab_icon_gap
            + m.editor_tab_close_gap
            + 5. * m.ui_font_size;
        let arrows = 2. * m.editor_tab_scroll_box + m.editor_tab_gap;
        let available = if multiple { room - arrows } else { room };
        let preview_in_menu = preview && available < tab + markdown::toggles_width(m);
        let (navigation, space) = if multiple && available < tab {
            (Navigation::Picker, room - m.editor_tab_scroll_box)
        } else if multiple && overflow {
            (Navigation::Arrows, available)
        } else {
            (Navigation::None, room)
        };
        let style = if space < tab {
            TabStyle::Compact
        } else {
            TabStyle::Normal
        };
        Self {
            navigation,
            style,
            preview_in_menu,
        }
    }
}

fn scroll_one(handle: &ScrollHandle, right: bool) {
    let (row, at) = row_scroll(handle);
    let bounds = handle.bounds();
    let tabs = (0..handle.children_count()).filter_map(|ix| handle.bounds_for_item(ix));
    let offset = handle.offset().x;
    let next = if right {
        tabs.map(|b| b.right() - bounds.right())
            .find(|&x| x + offset > px(0.5))
    } else {
        tabs.rev()
            .map(|b| b.left() - bounds.left())
            .find(|&x| x + offset < px(-0.5))
    };
    let to = next.map_or(if right { row.max() } else { 0. }, f32::from);
    if to != at {
        handle.set_offset(point(px(-row.clamp(to)), px(0.)));
    }
}

impl Workspace {
    pub(super) fn editor_tabs(
        &self,
        p: usize,
        width: f32,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let pane = &self.panes[p];
        let theme = cx.global::<Theme>();
        let more = crate::editor::corner::is_ide(cx);
        let toggles = if more {
            self.layout_toggles(pane.active_tab().and_then(Tab::editor), theme, m, cx)
        } else {
            None
        };
        let room = width
            - 2. * m.panel_pad_x
            - if more {
                m.md_layout_cell + m.corner_gap
            } else {
                0.
            };
        let (scroll, at) = row_scroll(&pane.scroll);
        let layout = EditorRow::layout(
            room,
            m,
            toggles.is_some(),
            pane.tabs.len() > 1,
            scroll.max() > 0.5,
        );
        let tabs = self
            .pane_row(p)
            .into_iter()
            .enumerate()
            .map(|(slot, shown)| match shown {
                Slot::Tab { index, .. } => self
                    .render_tab(p, index, slot, theme, m, window, cx, layout.style)
                    .when(layout.navigation == Navigation::Picker, |d| d.w_full())
                    .into_any_element(),
                Slot::Gap => self.render_gap(&pane.slots, slot, px(m.editor_tab_height)),
            });
        let (left, right) = scroll.cut(at);
        let arrows = layout.navigation == Navigation::Arrows;
        let button = |id: &'static str| {
            div()
                .id(ElementId::NamedInteger(id.into(), p as u64))
                .relative()
                .size(px(m.editor_tab_scroll_box))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.md_layout_radius))
        };
        let arrow = |forward: bool| {
            let (id, path, title, enabled) = if forward {
                (
                    "tabs-right",
                    "expui/general/chevronRight",
                    "Scroll Tabs Right",
                    right,
                )
            } else {
                (
                    "tabs-left",
                    "expui/general/chevronLeft",
                    "Scroll Tabs Left",
                    left,
                )
            };
            let handle = pane.scroll.clone();
            button(id)
                .when(!forward, |d| d.mr(px(m.editor_tab_gap)))
                .when(!enabled, |d| d.opacity(0.4))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme.ghost_hovered))
                        .tooltip(Tooltip::text(title))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            scroll_one(&handle, forward);
                            cx.notify();
                        }))
                })
                .child(icon(path, m.icon_size, theme.text_tertiary))
        };
        let row = div()
            .id(ElementId::NamedInteger("tab-row".into(), p as u64))
            .size_full()
            .flex()
            .items_center()
            .px(px(m.panel_pad_x))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.tab_row_context_menu(p, event.position, window, cx)
                }),
            )
            .when(arrows, |d| d.child(arrow(false)))
            .child(
                div()
                    .id(ElementId::NamedInteger("tabs".into(), p as u64))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .track_scroll(&pane.scroll)
                    .flex()
                    .items_start()
                    .pt(px(m.panel_header_pad_top))
                    .gap(px(m.editor_tab_gap))
                    .children(tabs),
            )
            .child(Self::pane_row_follow(
                cx.entity_id(),
                pane,
                RowFollow {
                    slot: self.pane_active_slot(p),
                    pad: 0.,
                    lead: 0.,
                    step: None,
                },
            ))
            .when(arrows, |d| d.child(arrow(true)))
            .when(layout.navigation == Navigation::Picker, |d| {
                let open = self
                    .menu
                    .as_ref()
                    .is_some_and(|menu| menu.read(cx).opened_from(&pane.tab_button));
                d.child(
                    button("list-tabs")
                        .cursor_pointer()
                        .when(open, |d| d.bg(theme.ghost_hovered))
                        .hover(|s| s.bg(theme.ghost_hovered))
                        .tooltip(Tooltip::text("Show Open Tabs"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.toggle_tabs(p, window, cx);
                        }))
                        .child(pane.tab_button.child())
                        .child(icon(
                            "expui/general/chevronDown",
                            m.icon_size,
                            theme.text_tertiary,
                        )),
                )
            });
        if !more {
            return row.into_any_element();
        }
        let compact = layout.preview_in_menu;
        let tip = if compact {
            "Preview, Recent Files, Tabs and More"
        } else {
            "Recent Files, Tabs and More"
        };
        row.when(!compact, |row| row.children(toggles))
            .child(
                button("tab-row-more")
                    .ml(px(m.corner_gap))
                    .size(px(m.md_layout_cell))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.problems_weak_tag_bg))
                    .tooltip(Tooltip::text(tip))
                    .on_click(
                        cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                            this.tab_row_more_menu(p, event.position(), compact, window, cx);
                        }),
                    )
                    .child(icon(
                        "expui/general/moreVertical",
                        m.icon_size,
                        theme.text_tertiary,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_split_keeps_the_file_and_packs_its_navigation() {
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            let narrow = EditorRow::layout(110. * zoom, &m, true, true, true);
            assert!(narrow.preview_in_menu && narrow.style.compact());
            assert_eq!(narrow.navigation, Navigation::Picker);
            let single = EditorRow::layout(110. * zoom, &m, false, false, true);
            assert!(!single.preview_in_menu);
            assert_eq!(single.navigation, Navigation::None);
            let medium = EditorRow::layout(165. * zoom, &m, true, true, true);
            assert!(medium.preview_in_menu && !medium.style.compact());
            assert_eq!(medium.navigation, Navigation::Arrows);
            let wide = EditorRow::layout(250. * zoom, &m, true, true, false);
            assert!(!wide.preview_in_menu && !wide.style.compact());
            assert_eq!(wide.navigation, Navigation::None);
        }
    }

    #[test]
    fn preview_toggles_leave_room_for_tab_arrows_before_overflow_is_known() {
        let m = Metrics::at(1.);
        assert!(!EditorRow::layout(200., &m, true, false, false).preview_in_menu);
        for overflow in [true, false] {
            assert!(EditorRow::layout(200., &m, true, true, overflow).preview_in_menu);
        }
    }
}
