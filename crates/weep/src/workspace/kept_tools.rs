//! The panels' tools across a restart, as Fleet keeps them (its `ToolAnchor`
//! rows: the panel's half and the tool's kind): each half's tabs in order,
//! the one shown and the halves' share, in the panel's entry of
//! `layout.json` (`layout.rs`, `PanelTools`). A terminal's tab comes back
//! with a new shell in the workspace's folder, as Fleet's does. Left out: a
//! run, a console and its output and a docked file, whose content went with
//! WEEP, and a pack's tool (`Tool::saved_name`).

use super::*;
use crate::layout::{kept_tools, PanelTools};

impl Workspace {
    /// The three panels as `layout.json` keeps them.
    pub(super) fn kept_panels(&self) -> [(PanelLayout, PanelTools); 3] {
        let open = self.hidden_panels.restored(self.open_panels());
        [0, 1, 2].map(|ix| {
            let panel = &self.panels[ix];
            let halves: Vec<_> = panel
                .halves
                .iter()
                .map(|h| {
                    let names = h.tools.iter().map(|t| self.kept_name(*t)).collect();
                    (names, h.active)
                })
                .collect();
            let (tools, shown) = kept_tools(&halves, panel.ratio);
            let layout = PanelLayout {
                open: open[ix] && shown,
                size: panel.size,
            };
            (layout, tools)
        })
    }

    /// Extra searches and one-shot debug terminals only live in this window.
    fn kept_name(&self, tab: ToolTab) -> Option<&'static str> {
        if tab.extra_search()
            || (tab.tool == Tool::Terminal && self.debuggee_terminals.contains(&tab.instance))
        {
            return None;
        }
        tab.tool.saved_name()
    }

    /// Puts the kept tools into the panels of a workspace just made. A
    /// panel without an entry keeps the tools it was made with.
    pub(super) fn restore_tools(
        &mut self,
        kept: [Option<PanelTools>; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // There is one view of a tool: named twice, it is shown once.
        let mut seen: Vec<Tool> = Vec::new();
        for (ix, kept) in kept.into_iter().enumerate() {
            let Some(kept) = kept else { continue };
            let mut halves = Vec::new();
            for half in kept.halves {
                let mut tabs = Vec::new();
                for tool in half.tools.iter().filter_map(|t| Tool::of_saved(t)) {
                    if tool == Tool::Terminal {
                        let Some(profile) = Self::default_terminal_profile(cx) else {
                            continue;
                        };
                        let instance = self.open_shell(profile, self.root.clone(), window, cx);
                        tabs.push(ToolTab { tool, instance });
                    } else if !seen.contains(&tool) {
                        seen.push(tool);
                        tabs.push(ToolTab::single(tool));
                    }
                }
                let active = half.active.min(tabs.len().saturating_sub(1));
                let mut half = Half::new(tabs, cx);
                half.active = active;
                halves.push(half);
            }
            let panel = &mut self.panels[ix];
            panel.halves = halves;
            panel.current = 0;
            panel.ratio = kept.ratio;
        }
    }

    /// `launchTerminalOnOpen` with a terminal brought back: that one is
    /// shown, and no second shell started. False when there is none.
    pub(super) fn show_restored_terminal(&mut self) -> bool {
        self.panels.iter_mut().any(|panel| {
            let Some(ix) = panel.seek(|t| t.tool == Tool::Terminal) else {
                return false;
            };
            panel.active = ix;
            panel.open = true;
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Tool;

    #[test]
    fn each_kept_tool_has_a_name_of_its_own() {
        let mut names = Vec::new();
        for tool in Tool::ALL {
            let Some(name) = tool.saved_name() else {
                continue;
            };
            assert_eq!(Tool::of_saved(name), Some(tool));
            assert!(!names.contains(&name), "{name}");
            names.push(name);
        }
        assert_eq!(names.len(), Tool::ALL.len() - 4);
        assert_eq!(Tool::of_saved("nothing"), None);
        assert_eq!(Tool::Docked.saved_name(), None);
    }
}
