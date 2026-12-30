use super::*;
use crate::tiling::{Target, Zone};

impl Workspace {
    pub(super) fn tools_open(&self, half: &Half, cx: &App) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|menu| menu.read(cx).opened_from(&half.tool_button))
    }

    pub(super) fn toggle_tools(
        &mut self,
        side: Side,
        h: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::menu::{MenuEntry, MenuIcon};
        let half = &self.panel(side).halves[h];
        if let Some(menu) = self
            .menu
            .as_ref()
            .filter(|menu| menu.read(cx).opened_from(&half.tool_button))
        {
            menu.update(cx, |menu, cx| menu.dismiss(window, cx));
            return;
        }
        let button_focus = half.tools.is_empty().then(|| half.button_focus.clone());
        let trigger = half.tool_button.clone();
        let id = half.id;
        let titles = self.tool_titles();
        let color = cx.global::<Theme>().icon_primary;
        let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
        let entries = self
            .offered_tools()
            .into_iter()
            .map(|tool| {
                let (label, path) = tool_title(&titles, tool);
                let owner = cx.weak_entity();
                let mut entry = MenuEntry::custom(label, move |window, cx| {
                    let _ = owner.update(cx, |this, cx| {
                        let panel = this.panel_mut(side);
                        if let Some(h) = panel.half_index(id) {
                            panel.current = h;
                            this.open_tool_here(side, tool, window, cx);
                        }
                    });
                });
                if let MenuEntry::Item(row) = &mut entry {
                    if !tui {
                        row.icon = Some(MenuIcon {
                            path: path.into(),
                            color,
                            glyph: "",
                        });
                    }
                    if self.tool_to_move(tool, half).is_some() {
                        row.shortcut = Some("Move here".into());
                    }
                    if tool == Tool::History {
                        row.extra_mut().alias = Some("Git History".into());
                    }
                }
                entry
            })
            .collect();
        let menu = cx.new(|cx| ContextMenu::tab_picker(entries, trigger, button_focus, window, cx));
        self.show_menu(menu, cx);
    }

    fn tool_to_move(&self, tool: Tool, target: &Half) -> Option<RowTab> {
        if matches!(tool, Tool::Terminal | Tool::Search) || repl::console_language(tool).is_some() {
            return None;
        }
        let matches = |tab: &ToolTab| tab.matches_jump(tool);
        if target.tools.iter().any(matches) {
            return None;
        }
        if let Some((pane, ix)) = self.hosted_tool(matches) {
            return Some(RowTab::Editor(self.panes[pane].tabs[ix].id()));
        }
        self.panels
            .iter()
            .flat_map(Panel::all_tools)
            .find(|tab| matches(tab))
            .copied()
            .map(RowTab::Tool)
    }

    fn open_tool_here(
        &mut self,
        side: Side,
        tool: Tool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tool == Tool::Terminal {
            self.new_terminal_in(side, None, true, window, cx);
        } else if let Some(language) = repl::console_language(tool) {
            self.new_repl_in(side, language, window, cx);
        } else if tool == Tool::Search
            && (self.side_showing(tool).is_some()
                || self.hosted_tool(|t| t.matches_jump(tool)).is_some())
        {
            self.new_search_in(side, window, cx);
        } else if let Some(ix) = self
            .panel(side)
            .tools
            .iter()
            .position(|tab| tab.matches_jump(tool))
        {
            self.select_tool_tab(side, self.panel(side).current, ix, window, cx);
            self.save_layout();
        } else if let Some(tab) = self.tool_to_move(tool, self.panel(side)) {
            let target = Target::Half {
                side,
                half: self.panel(side).id,
                zone: Zone::Centre,
            };
            if self.drop_on(tab, target, window, cx) {
                self.save_layout();
                cx.notify();
            }
        } else {
            self.choose_tool(side, tool, window, cx);
        }
        if tool == Tool::Preview {
            self.focus_preview_source(window, cx);
        }
    }
}
