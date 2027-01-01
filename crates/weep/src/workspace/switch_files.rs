//! Ctrl+Tab's "Switch Files" in the workspace (`switcher.rs` holds its
//! rules): the order the tabs were shown in, the list over the active
//! split, the tab opened. Every tab of the splits is listed: files by their
//! document, and Settings, Keymap, diffs and tools dropped among the
//! editor's tabs by themselves (`Tab::switch_key`).

use super::*;
use crate::list_popup::{ListPopup, ListPopupEvent, ListRow};

/// Ctrl+Tab's "Switch Files" while it shows.
pub(super) struct SwitchFiles {
    pub(super) popup: Entity<ListPopup>,
    /// Its rows' keys (`Tab::switch_key`).
    targets: Vec<EntityId>,
}

impl Workspace {
    pub(super) fn toggle_tabs(&mut self, p: usize, window: &mut Window, cx: &mut Context<Self>) {
        use crate::menu::MenuEntry;
        let pane = &self.panes[p];
        let button = pane.tab_button.clone();
        if let Some(menu) = self
            .menu
            .as_ref()
            .filter(|menu| menu.read(cx).opened_from(&button))
        {
            menu.update(cx, |menu, cx| menu.dismiss(window, cx));
            return;
        }
        let entries = self
            .tab_rows(pane.tabs.iter(), cx)
            .into_iter()
            .enumerate()
            .map(|(ix, tab)| {
                let id = pane.tabs[ix].id();
                let path = pane.tabs[ix].path(cx);
                let label = match tab.detail {
                    Some(folder) => format!("{} · {folder}", tab.text).into(),
                    None => tab.text,
                };
                let workspace = cx.weak_entity();
                let mut entry = MenuEntry::custom(label, move |window, cx| {
                    let _ = workspace.update(cx, |this, cx| {
                        if let Some((p, ix)) = this.tab_place(id) {
                            this.activate_tab(p, ix, window, cx);
                        }
                    });
                });
                if let MenuEntry::Item(row) = &mut entry {
                    let extra = row.extra_mut();
                    extra.icon_room = true;
                    if pane.active == Some(ix) {
                        extra.dot = Some(cx.global::<Theme>().border_focused);
                    }
                    if let Some(file) = path {
                        let relative = file.strip_prefix(&self.root).unwrap_or(&file);
                        extra.alias = Some(display_path(relative).into());
                        extra.tooltip = extra.alias.clone();
                    }
                    if tab.dirty {
                        row.shortcut = Some("Unsaved".into());
                    }
                }
                entry
            })
            .collect();
        let menu = cx.new(|cx| {
            ContextMenu::tab_picker(entries, button, None, window, cx)
                .with_selection(pane.active)
                .with_max_width(crate::theme::metrics::WORKSPACE_MENU_MAX_WIDTH)
        });
        self.show_menu(menu, cx);
    }

    fn tab_rows<'a>(&self, tabs: impl Iterator<Item = &'a Tab>, cx: &App) -> Vec<ListRow> {
        let mut counts = std::collections::HashMap::new();
        let tabs: Vec<_> = tabs
            .map(|tab| {
                let title = SharedString::from(tab.title(cx));
                *counts.entry(title.clone()).or_insert(0) += 1;
                (tab, title)
            })
            .collect();
        tabs.into_iter()
            .map(|(tab, text)| {
                let detail = if counts[&text] > 1 {
                    tab.path(cx).and_then(|path| {
                        let parent = path.parent()?;
                        let folder = parent.strip_prefix(&self.root).unwrap_or(parent);
                        Some(if folder.as_os_str().is_empty() {
                            ".".into()
                        } else {
                            display_path(folder).into()
                        })
                    })
                } else {
                    None
                };
                ListRow {
                    icon: tab.icon(cx),
                    text,
                    detail,
                    right: None,
                    dirty: tab.is_dirty(cx),
                }
            })
            .collect()
    }

    /// The tab shown is the first in the order of use (none while the
    /// list itself shows, as the order is what it lists).
    pub(super) fn follow_switch_order(&mut self, cx: &App) {
        if self.switcher.is_some() {
            return;
        }
        // An editor tab docked in a panel counts while it has the focus.
        let docked = self
            .docked_active
            .and_then(|id| self.docked_tab(id))
            .filter(|t| t.editor().is_some());
        let tab = docked.or_else(|| self.panes.get(self.active_pane).and_then(Pane::active_tab));
        if let Some(key) = tab.map(|t| t.switch_key(cx)) {
            crate::switcher::touch(&mut self.switch_used, key);
        }
    }

    pub(super) fn switch_to_next_file(
        &mut self,
        _: &SwitchToNextFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_file(true, window, cx);
    }

    pub(super) fn switch_to_previous_file(
        &mut self,
        _: &SwitchToPreviousFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_file(false, window, cx);
    }

    /// Opens the list on the next file (or the last, going back), or moves
    /// its selection on while it shows.
    fn switch_file(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(SwitchFiles { popup, .. }) = &self.switcher {
            popup.update(cx, |p, cx| p.step_selection(forward, cx));
            return;
        }
        let tabs: Vec<_> = self.panes.iter().flat_map(|pane| &pane.tabs).collect();
        if tabs.is_empty() {
            return;
        }
        let keys: Vec<_> = tabs.iter().map(|tab| tab.switch_key(cx)).collect();
        let order = crate::switcher::order(&keys, &self.switch_used);
        let rows = self.tab_rows(order.iter().map(|&ix| tabs[ix]), cx);
        let targets: Vec<EntityId> = order.iter().map(|&ix| keys[ix]).collect();
        let hold = crate::switcher::held(&window.modifiers());
        let selected = crate::switcher::first_selection(rows.len(), forward);
        let popup = cx.new(|cx| ListPopup::new("Switch Files", rows, cx).switcher(hold, selected));
        cx.subscribe_in(
            &popup,
            window,
            |this, popup, event: &ListPopupEvent, window, cx| {
                if this.switcher.as_ref().map(|s| &s.popup) != Some(popup) {
                    return;
                }
                let target = match event {
                    ListPopupEvent::Open(ix) => this
                        .switcher
                        .as_ref()
                        .and_then(|s| s.targets.get(*ix).copied()),
                    ListPopupEvent::Cancel => None,
                    ListPopupEvent::Close(ix) => {
                        this.switcher_close(*ix, window, cx);
                        return;
                    }
                };
                this.switcher = None;
                match target.and_then(|key| this.tab_of_key(key, cx)) {
                    Some((p, ix)) => this.activate_tab(p, ix, window, cx),
                    None => this.focus_editor_now(window, cx),
                }
                cx.notify();
            },
        )
        .detach();
        let handle = popup.read(cx).focus_handle(cx);
        self.switcher = Some(SwitchFiles { popup, targets });
        handle.focus(window, cx);
        cx.notify();
    }

    /// Row `ix`'s × (or Delete): every tab of its file (or the tab itself)
    /// closes and the row
    /// goes, the list staying with the focus. A file with unsaved changes
    /// is asked about as any closed tab is, the list making way for the
    /// question.
    fn switcher_close(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((popup, key)) = self
            .switcher
            .as_ref()
            .and_then(|s| Some((s.popup.clone(), *s.targets.get(ix)?)))
        else {
            return;
        };
        let tabs: Vec<&Tab> = self
            .panes
            .iter()
            .flat_map(|pane| pane.tabs.iter())
            .filter(|t| t.switch_key(cx) == key)
            .collect();
        let dirty = tabs.iter().any(|t| t.is_dirty(cx));
        let ids: Vec<EntityId> = tabs.iter().map(|t| t.id()).collect();
        if dirty {
            self.switcher = None;
            self.close_tabs(ids, window, cx);
            cx.notify();
            return;
        }
        self.close_tabs(ids, window, cx);
        if self.tab_of_key(key, cx).is_none() {
            self.switch_used.retain(|d| *d != key);
            if let Some(s) = &mut self.switcher {
                s.targets.remove(ix);
            }
            popup.update(cx, |p, cx| p.remove_row(ix, cx));
        }
        if popup.read(cx).is_empty() {
            self.switcher = None;
            self.focus_editor_now(window, cx);
        } else {
            // Closing a tab hands the focus to the next one's editor; the
            // list keeps it, to hear Ctrl let go.
            let handle = popup.read(cx).focus_handle(cx);
            handle.focus(window, cx);
            self.focus_later(handle, cx);
        }
        cx.notify();
    }

    /// The tab of `key` (`Tab::switch_key`): the active split's if it has
    /// one, else the first split's that does.
    fn tab_of_key(&self, key: EntityId, cx: &App) -> Option<(usize, usize)> {
        let in_pane = |p: usize| {
            self.panes[p]
                .tabs
                .iter()
                .position(|t| t.switch_key(cx) == key)
        };
        if let Some(ix) = in_pane(self.active_pane) {
            return Some((self.active_pane, ix));
        }
        (0..self.panes.len()).find_map(|p| in_pane(p).map(|ix| (p, ix)))
    }
}
