//! The Python pack's console in the workspace (`docs/python.md`, "The
//! console"): Fleet's `python/console/new-tool` (a new console in the
//! bottom panel) and `python/console/jump-to-tool` (the last one used,
//! else a new one), and WEEP's own `weep/python/console/send` (the editor's
//! selection, else the statement at the caret, to the last console used,
//! else a new one), `weep/python/console/interrupt` and
//! `weep/python/console/restart`. All of them wait for a Python file in the
//! workspace (rule 4: `pack::LANGUAGE_ACTIONS`, `LANGUAGE_TOOLS`); a
//! console's process starts when its tab is made, on one of these, never
//! before.
//!
//! A console runs the workspace's chosen interpreter as every Python
//! process of the pack does (the bare `python` through
//! `weep_toolchain::resolve`), in the workspace's root, with Fleet's
//! `python.extraPaths` on `PYTHONPATH` before the inherited value, as a
//! `python` row's run gets them (`workspace/runs.rs`). Before each start a
//! toolchain gone from the disk is looked for again
//! (`toolchains_before_start`), as before a run, a test or a debug
//! session.

use super::*;
use crate::menu::MenuEntry;
use crate::repl_tool::{ReplEvent, ReplView, PYTHON};

impl Workspace {
    pub(super) fn repl_view(&self, id: usize) -> Option<&Entity<ReplView>> {
        self.repls
            .iter()
            .find(|(rid, _)| *rid == id)
            .map(|(_, v)| v)
    }

    /// A console's tab is gone: its process with it.
    pub(super) fn drop_repl(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(view) = self.repl_view(id).cloned() {
            view.update(cx, |v, _| v.stop());
        }
        self.repls.retain(|(rid, _)| *rid != id);
        if self.last_repl == Some(id) {
            self.last_repl = self.repls.last().map(|(id, _)| *id);
        }
    }

    fn python_here(&self) -> bool {
        self.present.has_language("python")
    }

    /// The variables a console gets: `python.extraPaths` on `PYTHONPATH`.
    fn repl_env(&self, cx: &App) -> Vec<(String, String)> {
        let extra =
            super::runs::extra_python_paths(&self.root, &Self::settings(cx).python_extra_paths());
        if extra.is_empty() {
            return Vec::new();
        }
        let had = std::env::var_os(weep_run::python::PYTHONPATH);
        vec![(
            weep_run::python::PYTHONPATH.to_string(),
            weep_run::python::python_path(&extra, had.as_deref()),
        )]
    }

    /// A new console in the bottom panel; its process starts now.
    fn new_repl(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) -> usize {
        // A toolchain gone from the disk is found again first, as before a
        // run (`toolchains.rs`); a later start in the tab (Restart, Enter
        // after an exit) asks for the same through `ReplEvent`.
        self.toolchains_before_start(cx);
        let root = self.root.clone();
        let env = self.repl_env(cx);
        let view = cx.new(|cx| ReplView::new(&PYTHON, root, env, window, cx));
        cx.subscribe(&view, |this, view, event, cx| match event {
            ReplEvent::ToolchainGone => {
                this.toolchains_before_start(cx);
                view.update(cx, |v, cx| v.start_now(cx));
            }
        })
        .detach();
        let id = self.next_repl;
        self.next_repl += 1;
        self.repls.push((id, view.clone()));
        self.last_repl = Some(id);
        let panel = self.panel_mut(Side::Bottom);
        panel.tools.push(ToolTab {
            tool: Tool::PythonConsole,
            instance: id,
        });
        panel.active = panel.tools.len() - 1;
        panel.open = true;
        self.chooser = None;
        if focus {
            let handle = view.read(cx).focus_handle(cx);
            handle.focus(window, cx);
        }
        self.save_layout();
        cx.notify();
        id
    }

    /// Shows console `id`'s tab where it is (a panel, or among the editor's
    /// tabs), with the focus when asked.
    fn show_repl(&mut self, id: usize, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.last_repl = Some(id);
        self.chooser = None;
        let tab = move |t: &ToolTab| t.tool == Tool::PythonConsole && t.instance == id;
        if let Some((p, ix)) = self.hosted_tool(tab) {
            if focus {
                self.activate_tab(p, ix, window, cx);
            }
            return;
        }
        for side in Side::ALL {
            if !self.panel(side).all_tools().any(tab) {
                continue;
            }
            self.panel_mut(side).seek(tab);
            let panel = self.panel_mut(side);
            let Some(ix) = panel.tools.iter().position(tab) else {
                continue;
            };
            panel.active = ix;
            panel.open = true;
            if focus {
                self.focus_tool_tab(side, ix, window, cx);
            }
            self.save_layout();
            cx.notify();
            return;
        }
    }

    /// The console the editor's code and the actions go to: the focused
    /// one, else the last used.
    fn current_repl(&self, window: &Window, cx: &App) -> Option<usize> {
        self.repls
            .iter()
            .find(|(_, v)| v.read(cx).focus_handle(cx).contains_focused(window, cx))
            .map(|(id, _)| *id)
            .or(self.last_repl.filter(|id| self.repl_view(*id).is_some()))
    }

    pub(super) fn python_console_new_tool(
        &mut self,
        _: &PythonConsoleNewTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.python_here() {
            return;
        }
        self.new_repl(true, window, cx);
    }

    pub(super) fn python_console_jump_to_tool(
        &mut self,
        _: &PythonConsoleJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.python_here() {
            return;
        }
        match self.current_repl(window, cx) {
            Some(id) => self.show_repl(id, true, window, cx),
            None => {
                self.new_repl(true, window, cx);
            }
        }
    }

    /// The editor's selection (its common indent taken off), else the
    /// statement at the caret, to the console; the editor keeps the focus.
    pub(super) fn python_console_send(
        &mut self,
        _: &PythonConsoleSend,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(code) = self.code_to_send(cx) else {
            cx.propagate();
            return;
        };
        let id = match self.current_repl(window, cx) {
            Some(id) => {
                self.show_repl(id, false, window, cx);
                id
            }
            None => self.new_repl(false, window, cx),
        };
        if let Some(view) = self.repl_view(id).cloned() {
            view.update(cx, |v, cx| v.send(code, cx));
        }
    }

    /// What `send` sends from the active editor, when it is a Python file
    /// in a workspace with Python.
    fn code_to_send(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !self.python_here() {
            return None;
        }
        let editor = self.active_editor()?.clone();
        if !is_python_editor(&editor, cx) {
            return None;
        }
        editor.update(cx, |e, cx| {
            let selected = e.selected_text(cx);
            if !selected.trim().is_empty() {
                return Some(weep_repl::python::dedent(&selected));
            }
            let row = e.cursor_position(cx).row;
            let text = e.document.read(cx).buffer.text();
            let lines = weep_repl::python::statement_at(&text, row)?;
            let all: Vec<&str> = text.split('\n').collect();
            Some(weep_repl::python::dedent(&all[lines].join("\n")))
        })
    }

    pub(super) fn python_console_interrupt(
        &mut self,
        _: &PythonConsoleInterrupt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .current_repl(window, cx)
            .and_then(|id| self.repl_view(id).cloned())
        {
            view.update(cx, |v, cx| v.interrupt(cx));
        }
    }

    pub(super) fn python_console_restart(
        &mut self,
        _: &PythonConsoleRestart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .current_repl(window, cx)
            .and_then(|id| self.repl_view(id).cloned())
        {
            view.update(cx, |v, cx| v.restart(cx));
        }
    }

    /// The editor menu's row, for a Python file in a workspace with Python
    /// (before Fleet's rows, as the SQL console's row stands).
    pub(super) fn python_console_menu(
        &self,
        editor: &Entity<EditorView>,
        cx: &App,
    ) -> Vec<MenuEntry> {
        if !self.python_here() || !is_python_editor(editor, cx) {
            return Vec::new();
        }
        let mut rows: Vec<MenuEntry> =
            MenuEntry::labelled("Send to Python REPL", "weep/python/console/send", cx)
                .into_iter()
                .collect();
        if !rows.is_empty() {
            rows.push(MenuEntry::Separator);
        }
        rows
    }
}

/// Whether the editor shows a Python file (by the language table's row of
/// its path).
fn is_python_editor(editor: &Entity<EditorView>, cx: &App) -> bool {
    editor
        .read(cx)
        .path(cx)
        .and_then(|p| weep_lang::of_file(&p))
        .is_some_and(|row| row.id == "python")
}
