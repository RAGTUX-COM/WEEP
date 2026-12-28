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
        let active = half.tools.get(half.active).copied();
        row_follow(view, &half.tab_scroll, &half.tab_revealed, active, row)
    }

    /// Laid after an editor row's tabs: [`row_follow`] for the row's width
    /// alone. A tab that becomes the active one is brought in where that
    /// happens (`scroll_to_item`).
    pub(super) fn pane_row_follow(view: EntityId, pane: &Pane, row: RowFollow) -> impl IntoElement {
        row_follow(view, &pane.scroll, &pane.revealed, None, row)
    }
}

/// What a row had when it last brought its selected tab into view.
#[derive(Clone, Copy, Default)]
pub(super) struct Revealed {
    /// A panel's active tool; an editor row has none here.
    tab: Option<ToolTab>,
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
    active: Option<ToolTab>,
    follow: RowFollow,
) -> impl IntoElement {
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
                let resized = active.is_some_and(|tab| tab.tool == Tool::Search)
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
            if (to - at).abs() > 0.01 {
                handle.set_offset(point(px(-to), px(0.)));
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
