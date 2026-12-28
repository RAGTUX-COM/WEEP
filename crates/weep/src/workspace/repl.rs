//! A language's consoles in the workspace: the Python pack's
//! (`docs/python.md`, "The console") and the C# and F# pack's F#
//! Interactive (`docs/csharp.md`, rung 6), each a [`ReplLanguage`] with its
//! tool ([`CONSOLES`]); nothing below names a language but the actions'
//! handlers at the end.
//!
//! Python: Fleet's `python/console/new-tool` (a new console in the bottom
//! panel) and `python/console/jump-to-tool` (the last one used, else a new
//! one), and WEEP's own `weep/python/console/send` (the editor's selection,
//! else the statement at the caret, to the last console used, else a new
//! one), `weep/python/console/interrupt` and `weep/python/console/restart`.
//! F#: WEEP's own `weep/fsharp/interactive/new-tool`, `jump-to-tool`,
//! `send` (the selection, else the caret's line with what hangs under it,
//! led by a line directive naming the file), `interrupt` and `restart`.
//! All of them wait for a file of their language in the workspace (rule
//! 4: `pack::LANGUAGE_ACTIONS`, `LANGUAGE_TOOLS`); a console's process
//! starts when its tab is made, on one of these, never before.
//!
//! A Python console runs the workspace's chosen interpreter as every Python
//! process of the pack does (the bare `python` through
//! `weep_toolchain::resolve`), in the workspace's root, with Fleet's
//! `python.extraPaths` on `PYTHONPATH` before the inherited value, as a
//! `python` row's run gets them (`workspace/runs.rs`). F# Interactive runs
//! `dotnet fsi` under the .NET SDK chosen for the root with WEEP's .NET
//! environment, as every .NET process of the pack. Before each start a
//! toolchain gone from the disk is looked for again
//! (`toolchains_before_start`), as before a run, a test or a debug session.

use super::*;
use crate::menu::MenuEntry;
use crate::repl_tool::{ReplEvent, ReplLanguage, ReplView, FSHARP, PYTHON};

/// Each console's language and its tool.
pub(super) const CONSOLES: [(&ReplLanguage, Tool); 2] = [
    (&PYTHON, Tool::PythonConsole),
    (&FSHARP, Tool::FsharpConsole),
];

/// The language of a console's tool.
pub(super) fn console_language(tool: Tool) -> Option<&'static ReplLanguage> {
    CONSOLES
        .iter()
        .find(|(_, t)| *t == tool)
        .map(|(language, _)| *language)
}

fn console_tool(language: &'static ReplLanguage) -> Tool {
    CONSOLES
        .iter()
        .find(|(l, _)| std::ptr::eq(*l, language))
        .map(|(_, t)| *t)
        .unwrap_or(Tool::PythonConsole)
}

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

    fn language_here(&self, language: &ReplLanguage) -> bool {
        self.present.has_language(language.id)
    }

    /// The variables a console gets: Python's `python.extraPaths` on
    /// `PYTHONPATH`; F# Interactive WEEP's .NET environment at the root
    /// (the chosen install as `DOTNET_ROOT`, a short `TMPDIR`, telemetry
    /// off).
    ///
    /// Read at every start of the process (a new tab, Restart, Enter after
    /// an exit), so a change of `python.extraPaths` reaches a Restart.
    fn repl_env(root: &Path, language: &ReplLanguage, cx: &App) -> Vec<(String, String)> {
        if std::ptr::eq(language, &FSHARP) {
            return weep_run::dotnet::environment(root);
        }
        let extra = super::runs::extra_python_paths(root, &Self::settings(cx).python_extra_paths());
        if extra.is_empty() {
            return Vec::new();
        }
        let had = std::env::var_os(weep_run::python::PYTHONPATH);
        vec![(
            weep_run::python::PYTHONPATH.to_string(),
            weep_run::python::python_path(&extra, had.as_deref()),
        )]
    }

    /// A new console of `language` in the bottom panel; its process starts
    /// now.
    fn new_repl(
        &mut self,
        language: &'static ReplLanguage,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        // A toolchain gone from the disk is found again first, as before a
        // run (`toolchains.rs`); a later start in the tab (Restart, Enter
        // after an exit) asks for the same through `ReplEvent`.
        self.toolchains_before_start(cx);
        let root = self.root.clone();
        let env: crate::repl_tool::ReplEnv = {
            let root = root.clone();
            Rc::new(move |cx: &App| Self::repl_env(&root, language, cx))
        };
        let history: crate::repl_tool::ReplHistoryFile = {
            let root = root.clone();
            Rc::new(move |cx: &App| {
                let user = Self::settings(cx).weep_console_keep_history();
                let here = settings::for_root(cx, &root).weep_console_keep_history();
                history_file(
                    user && here,
                    weep_settings::weep_config_dir().as_deref(),
                    language.id,
                    &root,
                )
            })
        };
        let view = cx.new(|cx| ReplView::new(language, root, env, history, window, cx));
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
            tool: console_tool(language),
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
        let tab = move |t: &ToolTab| console_language(t.tool).is_some() && t.instance == id;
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

    /// The console of `language` the editor's code and the actions go to:
    /// the focused one, else the last used, else the newest.
    fn current_repl(
        &self,
        language: &'static ReplLanguage,
        window: &Window,
        cx: &App,
    ) -> Option<usize> {
        let of = |v: &Entity<ReplView>| std::ptr::eq(v.read(cx).language(), language);
        self.repls
            .iter()
            .find(|(_, v)| of(v) && v.read(cx).focus_handle(cx).contains_focused(window, cx))
            .map(|(id, _)| *id)
            .or(self
                .last_repl
                .filter(|id| self.repl_view(*id).is_some_and(of)))
            .or(self
                .repls
                .iter()
                .rev()
                .find(|(_, v)| of(v))
                .map(|(id, _)| *id))
    }

    fn repl_new_tool(
        &mut self,
        language: &'static ReplLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.language_here(language) {
            self.new_repl(language, true, window, cx);
        }
    }

    /// The last console of `language` shown, else a new one.
    pub(super) fn repl_jump_to_tool(
        &mut self,
        language: &'static ReplLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.language_here(language) {
            return;
        }
        match self.current_repl(language, window, cx) {
            Some(id) => self.show_repl(id, true, window, cx),
            None => {
                self.new_repl(language, true, window, cx);
            }
        }
    }

    /// The editor's selection (its common indent taken off), else the
    /// language's statement at the caret, to its console; the editor keeps
    /// the focus.
    fn repl_send(
        &mut self,
        language: &'static ReplLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((code, from, next)) = self.code_to_send(language, cx) else {
            cx.propagate();
            return;
        };
        // A statement sent with nothing selected: the caret goes to the
        // next one, so the action again sends that (2026-12-24).
        if let (Some(row), Some(editor)) = (next, self.active_editor().cloned()) {
            editor.update(cx, |e, cx| e.move_caret_to_line_start(row, cx));
        }
        let id = match self.current_repl(language, window, cx) {
            Some(id) => {
                self.show_repl(id, false, window, cx);
                id
            }
            None => self.new_repl(language, false, window, cx),
        };
        if let Some(view) = self.repl_view(id).cloned() {
            view.update(cx, |v, cx| {
                v.send(code, from.as_ref().map(|(p, l)| (p.as_path(), *l)), cx)
            });
        }
    }

    /// What `send` sends from the active editor, when it is a file of
    /// `language` in a workspace with it, with the file and the line it
    /// starts on.
    fn code_to_send(
        &mut self,
        language: &'static ReplLanguage,
        cx: &mut Context<Self>,
    ) -> Option<Sent> {
        if !self.language_here(language) {
            return None;
        }
        let editor = self.active_editor()?.clone();
        if !is_editor_of(&editor, language, cx) {
            return None;
        }
        let path = editor.read(cx).path(cx);
        editor.update(cx, |e, cx| {
            let selected = e.selected_text(cx);
            if !selected.trim().is_empty() {
                let start = e.selection_range(cx).start;
                let line = e.document.read(cx).buffer.offset_to_point(start).row;
                return Some((weep_repl::dedent(&selected), path.map(|p| (p, line)), None));
            }
            let row = e.cursor_position(cx).row;
            let text = e.document.read(cx).buffer.text();
            let lines = (language.statement_at)(&text, row)?;
            let start = lines.start;
            let next = weep_repl::next_statement(&text, lines.end, language.statement_starts);
            let all: Vec<&str> = text.split('\n').collect();
            Some((
                weep_repl::dedent(&all[lines].join("\n")),
                path.map(|p| (p, start)),
                next,
            ))
        })
    }

    fn repl_interrupt(
        &mut self,
        language: &'static ReplLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .current_repl(language, window, cx)
            .and_then(|id| self.repl_view(id).cloned())
        {
            view.update(cx, |v, cx| v.interrupt(cx));
        }
    }

    fn repl_restart(
        &mut self,
        language: &'static ReplLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self
            .current_repl(language, window, cx)
            .and_then(|id| self.repl_view(id).cloned())
        {
            view.update(cx, |v, cx| v.restart(cx));
        }
    }

    /// The editor menu's row of the console of the file's language, in a
    /// workspace with that language (before Fleet's rows, as the SQL
    /// console's row stands).
    pub(super) fn repl_menu(&self, editor: &Entity<EditorView>, cx: &App) -> Vec<MenuEntry> {
        let Some(language) = CONSOLES
            .iter()
            .map(|(l, _)| *l)
            .find(|l| self.language_here(l) && is_editor_of(editor, l, cx))
        else {
            return Vec::new();
        };
        let mut rows: Vec<MenuEntry> =
            MenuEntry::labelled(language.send_label, language.send_id, cx)
                .into_iter()
                .collect();
        if !rows.is_empty() {
            rows.push(MenuEntry::Separator);
        }
        rows
    }

    // ---- the actions -------------------------------------------------------------

    pub(super) fn python_console_new_tool(
        &mut self,
        _: &PythonConsoleNewTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_new_tool(&PYTHON, window, cx);
    }

    pub(super) fn python_console_jump_to_tool(
        &mut self,
        _: &PythonConsoleJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_jump_to_tool(&PYTHON, window, cx);
    }

    pub(super) fn python_console_send(
        &mut self,
        _: &PythonConsoleSend,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_send(&PYTHON, window, cx);
    }

    pub(super) fn python_console_interrupt(
        &mut self,
        _: &PythonConsoleInterrupt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_interrupt(&PYTHON, window, cx);
    }

    pub(super) fn python_console_restart(
        &mut self,
        _: &PythonConsoleRestart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_restart(&PYTHON, window, cx);
    }

    pub(super) fn fsharp_interactive_new_tool(
        &mut self,
        _: &FsharpInteractiveNewTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_new_tool(&FSHARP, window, cx);
    }

    pub(super) fn fsharp_interactive_jump_to_tool(
        &mut self,
        _: &FsharpInteractiveJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_jump_to_tool(&FSHARP, window, cx);
    }

    pub(super) fn fsharp_interactive_send(
        &mut self,
        _: &FsharpInteractiveSend,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_send(&FSHARP, window, cx);
    }

    pub(super) fn fsharp_interactive_interrupt(
        &mut self,
        _: &FsharpInteractiveInterrupt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_interrupt(&FSHARP, window, cx);
    }

    pub(super) fn fsharp_interactive_restart(
        &mut self,
        _: &FsharpInteractiveRestart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.repl_restart(&FSHARP, window, cx);
    }
}

/// The file a console's history is kept in between runs
/// (`weep_repl::history::file`: WEEP's config folder, a folder per
/// language, a file per workspace root), or none: where WEEP's own
/// `weep.console.keepHistory` is off (in the user's settings or in the
/// workspace's: either turns it off, neither turns it on over the other)
/// or WEEP has no config folder.
fn history_file(keep: bool, config: Option<&Path>, language: &str, root: &Path) -> Option<PathBuf> {
    config
        .filter(|_| keep)
        .map(|config| weep_repl::history::file(config, language, root))
}

/// Whether the editor shows a file of `language` (by the language table's
/// row of its path).
fn is_editor_of(editor: &Entity<EditorView>, language: &ReplLanguage, cx: &App) -> bool {
    editor
        .read(cx)
        .path(cx)
        .and_then(|p| weep_lang::of_file(&p))
        .is_some_and(|row| row.id == language.id)
}

/// What a send takes from the editor: the code, the file and line it starts
/// on, and the line the caret goes to after it (none after a selection's).
type Sent = (String, Option<(PathBuf, usize)>, Option<usize>);

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-24: the history's file, and none where the setting is off.
    #[test]
    fn a_consoles_history_file_follows_the_setting() {
        let config = Path::new("/c/weep");
        let root = Path::new("/home/me/proj");
        let file = history_file(true, Some(config), "python", root).unwrap();
        assert_eq!(
            file.parent(),
            Some(Path::new("/c/weep/console-history/python"))
        );
        assert_eq!(file, weep_repl::history::file(config, "python", root));
        assert_eq!(history_file(false, Some(config), "python", root), None);
        assert_eq!(history_file(true, None, "python", root), None);
        // On by default; `false` in the settings turns it off.
        let on = weep_settings::Settings::parse("{}").unwrap();
        let off = weep_settings::Settings::parse(r#"{"weep.console.keepHistory": false}"#).unwrap();
        assert!(on.weep_console_keep_history());
        assert!(!off.weep_console_keep_history());
    }
}
