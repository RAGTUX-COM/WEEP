//! Maximize Editor and a panel's tool tabs by keys (`docs/weep-ids.md`).
//! Fleet 1.48 has no ids for a panel's tab row. The keyboard probe found
//! no chord that walks it. `weep/next-tool-tab`, `weep/prev-tool-tab` and
//! `weep/close-tool-tab` act on the panel holding the focus, and
//! `show-context-menu` in a panel tool that has no menu of its own opens
//! the active tab's menu under the tab.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelCommand {
    Maximize,
    Restore,
}

#[derive(Clone, Copy, Default)]
pub(super) struct HiddenPanels([bool; 3]);

impl HiddenPanels {
    pub(super) fn any(self) -> bool {
        self.0.contains(&true)
    }

    fn command(self, open: [bool; 3]) -> Option<PanelCommand> {
        if self.any() {
            Some(PanelCommand::Restore)
        } else {
            open.contains(&true).then_some(PanelCommand::Maximize)
        }
    }

    pub(super) fn restored(self, open: [bool; 3]) -> [bool; 3] {
        [0, 1, 2].map(|i| self.0[i] || open[i])
    }

    pub(super) fn without_reopened(self, open: [bool; 3]) -> Self {
        Self([0, 1, 2].map(|i| self.0[i] && !open[i]))
    }

    fn toggle(self, open: [bool; 3]) -> ([bool; 3], Self) {
        match self.command(open) {
            Some(PanelCommand::Maximize) => ([false; 3], Self(open)),
            Some(PanelCommand::Restore) => (self.restored(open), Self::default()),
            None => (open, self),
        }
    }
}

/// The tab `forward` or back from `active` among `len`, around the ends.
pub(super) fn next_tab(active: usize, len: usize, forward: bool) -> Option<usize> {
    crate::list::wrap(Some(active), len, forward)
}

impl Workspace {
    pub(super) fn open_panels(&self) -> [bool; 3] {
        self.panels.each_ref().map(|panel| panel.open)
    }

    pub(super) fn panel_command(&self) -> Option<PanelCommand> {
        self.hidden_panels.command(self.open_panels())
    }

    pub(super) fn set_hidden_panels(
        &mut self,
        hidden: HiddenPanels,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let old = std::mem::replace(&mut self.hidden_panels, hidden);
        if cfg!(target_os = "macos") && old.any() != hidden.any() && window.is_window_active() {
            self.set_native_menus(cx);
        }
    }

    pub(super) fn maximize_editor(
        &mut self,
        _: &MaximizeEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (open, hidden) = self.hidden_panels.toggle(self.open_panels());
        let mut leaving_panel = false;
        for (panel, show) in self.panels.iter_mut().zip(open) {
            leaving_panel |= panel.open && !show && panel.contains_focused(window, cx);
            panel.open = show;
        }
        self.set_hidden_panels(hidden, window, cx);
        if leaving_panel {
            self.focus_editor_now(window, cx);
        }
        cx.notify();
    }

    /// The open panel whose current half holds the focus, after moving its
    /// `current` to the half that does.
    pub(super) fn focused_panel(&mut self, window: &Window, cx: &App) -> Option<Side> {
        for side in Side::ALL {
            let panel = self.panel(side);
            if !panel.open {
                continue;
            }
            if let Some(h) = panel
                .halves
                .iter()
                .position(|half| half.focus_handle.contains_focused(window, cx))
            {
                self.panel_mut(side).current = h;
                return Some(side);
            }
        }
        None
    }

    fn step_tool_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(side) = self.focused_panel(window, cx) else {
            return;
        };
        let panel = self.panel(side);
        let h = panel.current;
        if let Some(ix) = next_tab(panel.active, panel.tools.len(), forward) {
            self.select_tool_tab(side, h, ix, window, cx);
        }
    }

    pub(super) fn next_tool_tab(
        &mut self,
        _: &NextToolTab,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_tool_tab(true, w, cx);
    }

    pub(super) fn prev_tool_tab(
        &mut self,
        _: &PrevToolTab,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_tool_tab(false, w, cx);
    }

    pub(super) fn close_active_tool_tab(
        &mut self,
        _: &CloseToolTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(side) = self.focused_panel(window, cx) else {
            return;
        };
        let active = self.panel(side).active;
        self.close_tool_tab(side, active, window, cx);
    }

    /// `show-context-menu` in a panel whose tool took no menu: the active
    /// tab's, hung under the tab. False when no panel holds the focus.
    pub(super) fn panel_tab_menu_by_key(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(side) = self.focused_panel(window, cx) else {
            return false;
        };
        let panel = self.panel(side);
        let active = panel.active;
        if panel.tools.is_empty() {
            return false;
        }
        let at = panel
            .slots
            .borrow()
            .iter()
            .find(|(ix, _)| *ix == Some(active))
            .map(|(_, b)| b.bottom_left())
            .unwrap_or_else(|| panel.bounds.get().origin);
        self.panel_tab_menu(side, active, at, cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximize_restores_each_layout_and_keeps_it_for_restart() {
        for bits in 0..8 {
            let original = [1, 2, 4].map(|bit| bits & bit != 0);
            let (open, hidden) = HiddenPanels::default().toggle(original);
            assert_eq!(open, [false; 3]);
            assert_eq!(hidden.restored(open), original);
            assert_eq!(
                hidden.command(open),
                (bits != 0).then_some(PanelCommand::Restore)
            );
            let (open, hidden) = hidden.toggle(open);
            assert_eq!(open, original);
            assert_eq!(
                hidden.command(open),
                (bits != 0).then_some(PanelCommand::Maximize)
            );
        }
    }

    #[test]
    fn restore_keeps_a_new_panel_and_respects_a_manual_close() {
        let (_, hidden) = HiddenPanels::default().toggle([true, true, false]);
        let hidden = hidden.without_reopened([true, false, true]);
        let open = [false, false, true];
        assert_eq!(hidden.restored(open), [false, true, true]);
        assert_eq!(hidden.toggle(open).0, [false, true, true]);
    }

    #[test]
    fn reopening_the_last_panel_ends_maximize() {
        let open = [false, true, false];
        let (_, hidden) = HiddenPanels::default().toggle(open);
        let hidden = hidden.without_reopened(open);
        assert_eq!(hidden.command(open), Some(PanelCommand::Maximize));
        assert_eq!(hidden.command([false; 3]), None);
    }

    #[test]
    fn tool_tabs_go_around() {
        assert_eq!(next_tab(0, 3, true), Some(1));
        assert_eq!(next_tab(2, 3, true), Some(0));
        assert_eq!(next_tab(0, 3, false), Some(2));
        assert_eq!(next_tab(0, 0, true), None);
    }
}
