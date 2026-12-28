//! Vim mode in the workspace (`vimEmulationEnabled`; `crate::vim` holds
//! the plain parts, `editor/vim.rs` the view's):
//!
//! - **The keys**: an interceptor runs before the keymap (gpui tries the
//!   bindings before any element hears a key). With the mode on and an
//!   editor tab focused, `crate::vim::route` decides: the engine first
//!   (what it leaves goes on to the keymap), the keymap (Fleet's chords
//!   outside `weep.vim.ctrlKeys`, a popup's named keys), or the text input
//!   (insert mode's typing, so the IME and auto-pairs work). A chord the
//!   keymap has half typed keeps the next key. With the mode off the
//!   interceptor returns at once.
//! - **The effects**: what the engine asks of the workspace, on its
//!   actions: `:w` saves as `save` does (a copy for `:w {file}`), `:q` and
//!   Ctrl+W c close the tab by the unsaved-changes rules of `closing.rs`
//!   (`:q!` closes the view without asking, the document kept by any other
//!   view), `:wq` writes then closes, `:qa` quits by Fleet's rules (asking
//!   even with `!`), `:e` opens or reloads, `:sp`/`:vs` and Ctrl+W s/v split
//!   down or right, Ctrl+W h/j/k/l the split beside or else the panel on
//!   that side, Ctrl+W w/W the next or previous split, `:only` and Ctrl+W o
//!   join the other splits' tabs into this one, `gt`/`gT` the tabs, `gd` the
//!   declaration (Smart Mode's), `:action` and the keys made of an action
//!   (`K`, `gr`, a mapping's `<Action>`) the action as its shortcut runs
//!   it, `gf` the file from the document's folder or the root at its line,
//!   `:ls` the editor tabs as Vim's buffers (numbered once a session) and
//!   `:b` one of them, `:tabnew` a file or `new-file`'s new one.
//! - **Panels**: with `weep.vim.lists` on, Ctrl+W in a panel (not in a
//!   field or the terminal) waits for h/j/k/l/w and goes back to the editor
//!   or to the panel on that side.
//! - **The status bar**: the mode pill after the last item, the recording
//!   tag left of it, the pending keys left of the caret's place, the
//!   command line (and `:s///c`'s question) in place of the bar's content,
//!   a message or error in place of the crumbs, and a long message (`:reg`,
//!   `:marks`) in a box over the bar until the next key.

use super::*;
use crate::tiling::Rect;
use crate::vim::{self as app, effects, Route};
use gpui::{AnyElement, FontWeight, Global, KeystrokeEvent};
use weep_vim::{Effect, Focus};

/// The keys that move the focus after a panel's Ctrl+W.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelMove {
    Editor,
    Panel(Side),
}

/// Where Ctrl+W then `key` goes from a panel on `side` (`None`: nowhere,
/// the key dropped).
fn panel_move(side: Side, key: char) -> Option<PanelMove> {
    match (side, key) {
        (_, 'w' | 'W' | 'p') => Some(PanelMove::Editor),
        (Side::Left, 'l') | (Side::Right, 'h') | (Side::Bottom, 'k') => Some(PanelMove::Editor),
        (Side::Bottom, 'h') => Some(PanelMove::Panel(Side::Left)),
        (Side::Bottom, 'l') => Some(PanelMove::Panel(Side::Right)),
        (Side::Left | Side::Right, 'j') => Some(PanelMove::Panel(Side::Bottom)),
        _ => None,
    }
}

/// The panel Ctrl+W h/j/k/l reaches from an editor with no split on that
/// side.
fn panel_beside(focus: Focus) -> Option<Side> {
    match focus {
        Focus::Left => Some(Side::Left),
        Focus::Right => Some(Side::Right),
        Focus::Down => Some(Side::Bottom),
        _ => None,
    }
}

impl Workspace {
    /// Installs the interceptor (once per window, at its start).
    pub(super) fn watch_vim_keys(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let handle = self.window;
        cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != handle || !(app::enabled(cx) || crate::helix::enabled(cx))
            {
                return;
            }
            let taken = weak
                .update(cx, |this, cx| this.vim_keystroke(event, window, cx))
                .unwrap_or(false);
            if taken {
                cx.stop_propagation();
            }
        })
        .detach();
    }

    /// The editor tab with the keyboard focus, if any.
    fn vim_focused_editor(&self, window: &Window, cx: &App) -> Option<Entity<EditorView>> {
        self.every_tab()
            .filter_map(Tab::editor)
            .find(|e| e.read(cx).focus_handle(cx).is_focused(window))
            .cloned()
    }

    /// One key with vim mode on: whether vim took it.
    fn vim_keystroke(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if window.has_pending_keystrokes() {
            return false;
        }
        let keystroke = &event.keystroke;
        let Some(editor) = self.vim_focused_editor(window, cx) else {
            return self.vim_panel_key(event, window, cx);
        };
        if crate::helix::enabled(cx) {
            return self.helix_keystroke(&editor, keystroke, cx);
        }
        let (active, mode, popup) = {
            let e = editor.read(cx);
            (e.vim_active(cx), e.vim_mode(), e.vim_popup_open())
        };
        let chords = app::ctrl_chords(cx);
        if app::route_when(active, keystroke, mode, popup, &chords) != Route::Engine {
            return false;
        }
        let Some(key) = app::key_of(keystroke) else {
            return false;
        };
        let last = editor.read(cx).vim_last_key();
        let clipboard = app::wants_clipboard(key, mode, last)
            .then(|| cx.read_from_clipboard())
            .flatten()
            .and_then(|item| item.text());
        let root = self.root.clone();
        let outcome = editor.update(cx, |e, cx| {
            e.vim_set_root(root);
            e.vim_feed(key, clipboard, cx)
        });
        cx.notify();
        outcome.consumed
    }

    /// Ctrl+W in a panel (with `weep.vim.lists`): the next key moves the
    /// focus. Not in a field, the terminal or an editor docked there.
    fn vim_panel_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !app::lists(cx) {
            return false;
        }
        let typing = event
            .context_stack
            .iter()
            .any(|c| c.contains("Input") || c.contains("Terminal") || c.contains("Editor"));
        let side = Side::ALL
            .into_iter()
            .find(|s| self.panel(*s).open && self.panel(*s).contains_focused(window, cx));
        let pending = std::mem::take(&mut cx.default_global::<PanelCtrlW>().0);
        let (Some(side), false) = (side, typing) else {
            return false;
        };
        let k = &event.keystroke;
        if !pending {
            let ctrl_w = k.modifiers.control
                && !k.modifiers.alt
                && !k.modifiers.shift
                && !k.modifiers.platform
                && k.key == "w";
            if ctrl_w {
                cx.default_global::<PanelCtrlW>().0 = true;
            }
            return ctrl_w;
        }
        let key = app::key_of(k).and_then(|k| k.plain());
        match key.and_then(|c| panel_move(side, c)) {
            Some(PanelMove::Editor) => self.focus_editor_now(window, cx),
            Some(PanelMove::Panel(to)) => {
                self.vim_focus_panel(to, window, cx);
            }
            None => {}
        }
        true
    }

    /// The panel on `side`, if open, takes the focus (its active tool's).
    fn vim_focus_panel(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let panel = self.panel(side);
        if !panel.open {
            return false;
        }
        if panel.tools.is_empty() {
            panel.button_focus.focus(window, cx);
        } else {
            let active = panel.active;
            self.focus_tool_tab(side, active, window, cx);
        }
        cx.notify();
        true
    }

    /// One key with Helix mode on and an editor focused
    /// (`crate::helix::route`): whether the engine took it.
    fn helix_keystroke(
        &mut self,
        editor: &Entity<EditorView>,
        keystroke: &gpui::Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = crate::helix::key_of(keystroke);
        let (active, mode, popup, takes) = {
            let e = editor.read(cx);
            (
                e.vim_active(cx),
                e.vim_mode(),
                e.vim_popup_open(),
                key.is_some_and(|k| e.helix_takes(k, cx)),
            )
        };
        if !active {
            return false;
        }
        let mut chords = crate::helix::ctrl_chords(cx);
        // A chord that goes on with the keys pending (Ctrl+W Ctrl+S) is the
        // engine's, listed or not.
        if let Some(weep_helix::KeyCode::Char(c)) = key
            .filter(|k| editor.read(cx).helix_binds_pending(*k, cx))
            .map(|k| k.code)
        {
            chords.push(c);
        }
        let route = crate::helix::route(key, mode, popup, takes, &chords);
        if route == Route::Keymap {
            // Round the engine: the keys it holds are typed first.
            editor.update(cx, |e, cx| e.helix_flush(cx));
        }
        if route != Route::Engine {
            return false;
        }
        let Some(key) = key else {
            return false;
        };
        let clipboard = editor
            .read(cx)
            .helix_wants_clipboard(key, cx)
            .then(|| cx.read_from_clipboard())
            .flatten()
            .and_then(|item| item.text());
        let root = self.root.clone();
        let outcome = editor.update(cx, |e, cx| {
            e.vim_set_root(root);
            e.vim_feed(key, clipboard, cx)
        });
        cx.notify();
        // A plain key is the engine's whatever it made of it: it never
        // types into the text.
        outcome.consumed || (key.plain().is_some() && !key.alt)
    }

    /// What an editor's engine asked of the workspace, done once the event
    /// is over (with the window at hand).
    pub(super) fn vim_effects(
        &mut self,
        editor: &Entity<EditorView>,
        effects: Vec<Effect>,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let editor = editor.clone();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    for effect in effects {
                        this.vim_perform(&editor, effect, window, cx);
                    }
                    cx.notify();
                });
            });
        });
    }

    /// A path an ex command names: from the workspace's root unless absolute.
    fn vim_path(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path);
        if p.is_absolute() {
            p
        } else {
            self.root.join(p)
        }
    }

    fn vim_tab_id(&self, editor: &Entity<EditorView>) -> Option<EntityId> {
        self.every_tab()
            .find(|t| t.editor() == Some(editor))
            .map(|t| t.id())
    }

    fn vim_perform(
        &mut self,
        editor: &Entity<EditorView>,
        effect: Effect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match effect {
            Effect::Write { path: None, .. } => self.save_editor(editor, cx),
            Effect::Write {
                path: Some(path), ..
            } => {
                let target = self.vim_path(&path);
                let text = editor.read(cx).document.read(cx).buffer.text_for_file();
                let said = match std::fs::write(&target, text) {
                    Ok(()) => (format!("\"{path}\" written"), false),
                    Err(e) => (format!("E212: Can't open file for writing: {e}"), true),
                };
                editor.update(cx, |e, cx| e.vim_say(said.0, said.1, cx));
            }
            Effect::WriteAll => self.save_all(&SaveAll, window, cx),
            Effect::Close { force } => self.vim_close(editor, force, window, cx),
            Effect::WriteClose if self.write_editor(editor, cx) => {
                self.vim_close(editor, false, window, cx);
            }
            Effect::QuitAll { write, .. } => {
                if write {
                    self.save_all(&SaveAll, window, cx);
                }
                self.request_quit(cx);
            }
            Effect::Edit {
                path: Some(path), ..
            } => {
                self.open_path(self.vim_path(&path), false, cx);
                self.focus_editor_now(window, cx);
            }
            Effect::Edit { path: None, force } => {
                let document = editor.read(cx).document.clone();
                if !force && document.read(cx).is_dirty() {
                    editor.update(cx, |e, cx| {
                        e.vim_say(
                            "E37: No write since last change (add ! to override)".into(),
                            true,
                            cx,
                        )
                    });
                } else if let Err(e) = document.update(cx, |d, cx| d.reload_from_disk(cx)) {
                    editor.update(cx, |ed, cx| ed.vim_say(format!("E484: {e}"), true, cx));
                }
            }
            Effect::Split { vertical, path } => {
                let edge = if vertical {
                    crate::tiling::Edge::Right
                } else {
                    crate::tiling::Edge::Bottom
                };
                self.vim_split(edge, window, cx);
                if let Some(path) = path {
                    self.open_path(self.vim_path(&path), false, cx);
                    self.focus_editor_now(window, cx);
                }
            }
            Effect::SplitAlone { vertical, open } => {
                let edge = if vertical {
                    crate::tiling::Edge::Right
                } else {
                    crate::tiling::Edge::Bottom
                };
                self.vim_split_alone(editor, edge, *open, window, cx);
            }
            Effect::FormatSelection => self.format_selection(editor, cx),
            Effect::Focus(focus) => self.vim_focus(focus, window, cx),
            Effect::SwapSplit(focus) => self.vim_swap_split(focus, cx),
            Effect::CloseOthers => self.vim_only(window, cx),
            Effect::NextTab(by) => {
                for _ in 0..by.unsigned_abs() {
                    if by > 0 {
                        self.next_tab(&NextTab, window, cx);
                    } else {
                        self.prev_tab(&PrevTab, window, cx);
                    }
                }
            }
            Effect::OpenAt { path, offset } => {
                let place = |e: &mut EditorView, cx: &mut Context<EditorView>| {
                    e.select_range(offset..offset, cx)
                };
                match self.open_at(Path::new(&path), false, cx, place) {
                    Some(handle) => handle.focus(window, cx),
                    None => self.focus_editor_now(window, cx),
                }
            }
            Effect::GotoDeclaration => self.go_to_declaration(&GoToDeclaration, window, cx),
            Effect::Action(id) => self.vim_action(editor, &id, window, cx),
            Effect::OpenFile { path, line, column } => {
                self.vim_open_file(editor, &path, line, column, window, cx)
            }
            Effect::ListBuffers => {
                let lines: Vec<String> = self
                    .vim_buffers(editor, cx)
                    .iter()
                    .map(|(row, _)| effects::ls_line(row))
                    .collect();
                editor.update(cx, |e, cx| e.vim_show(lines.join("\n"), cx));
            }
            Effect::Buffer(arg) => self.vim_buffer(editor, &arg, window, cx),
            Effect::NewTab(Some(path)) => {
                self.open_path(self.vim_path(&path), false, cx);
                self.focus_editor_now(window, cx);
            }
            // `new-file`'s way: a scratch file, or its prompt for a name.
            Effect::NewTab(None) => self.new_file(&NewFile, window, cx),
            // The view's own (`editor/vim.rs`) never come here.
            _ => {}
        }
    }

    /// `:action {id}`, `K`, `gr` and the others, a mapping's `<Action>`:
    /// the action as its shortcut runs it in this editor (an editor's
    /// action with the editor focused first; any other from it, up to the
    /// workspace).
    fn vim_action(
        &mut self,
        editor: &Entity<EditorView>,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(action) = crate::keymap::action_for(id) else {
            editor.update(cx, |e, cx| {
                e.vim_say(format!("Unknown action: {id}"), true, cx)
            });
            return;
        };
        if crate::keymap::is_editor_action(id) {
            editor.read(cx).focus_handle(cx).focus(window, cx);
        }
        window.dispatch_action(action, cx);
    }

    /// `gf`: the file found from the document's folder, then the root (or
    /// `~`), opened in a tab at its line and column when given.
    fn vim_open_file(
        &mut self,
        editor: &Entity<EditorView>,
        name: &str,
        line: Option<usize>,
        column: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.vim_find_file(editor, name, cx) else {
            return;
        };
        self.open_path(path.clone(), false, cx);
        self.vim_place(&path, line, column, cx);
        self.focus_editor_now(window, cx);
    }

    /// The file `name` means in `editor`'s text (`gf`); none is said.
    fn vim_find_file(
        &mut self,
        editor: &Entity<EditorView>,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let dir = editor
            .read(cx)
            .path(cx)
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let home = crate::open_path::home();
        let found = effects::resolve(
            name,
            dir.as_deref(),
            Some(&self.root),
            home.as_deref(),
            |p| p.is_file(),
        );
        if found.is_none() {
            editor.update(cx, |e, cx| e.vim_say(effects::not_found(name), true, cx));
        }
        found
    }

    /// The caret of `path`'s editor, just opened, put on the line and column
    /// its name came with.
    fn vim_place(
        &mut self,
        path: &Path,
        line: Option<usize>,
        column: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let opened = self
            .active_editor()
            .filter(|e| e.read(cx).path(cx).as_deref() == Some(path))
            .cloned();
        if let (Some(line), Some(opened)) = (line, opened) {
            opened.update(cx, |e, cx| {
                let at = effects::line_column(&e.document.read(cx).buffer, line, column);
                e.select_range(at..at, cx);
            });
        }
    }

    /// The editor tabs' documents as `:ls` and `:b` number them (each
    /// document once, at its first tab), in number order, with the tab's
    /// editor.
    fn vim_buffers(
        &mut self,
        editor: &Entity<EditorView>,
        cx: &mut Context<Self>,
    ) -> Vec<(effects::BufferRow, Entity<EditorView>)> {
        let current = editor.read(cx).document.entity_id();
        // The order of use holds other tabs too (Settings, Keymap…): the
        // alternate is the last shown file's document.
        let docs: Vec<EntityId> = self
            .every_tab()
            .filter_map(Tab::editor)
            .map(|e| e.read(cx).document.entity_id())
            .collect();
        let alternate = self
            .switch_used
            .iter()
            .copied()
            .find(|d| *d != current && docs.contains(d));
        let shown: Vec<EntityId> = self
            .panes
            .iter()
            .filter_map(|p| p.active_tab().and_then(Tab::editor))
            .map(|e| e.read(cx).document.entity_id())
            .collect();
        let mut seen = Vec::new();
        let mut editors = Vec::new();
        for e in self.every_tab().filter_map(Tab::editor) {
            let doc = e.read(cx).document.entity_id();
            if !seen.contains(&doc) {
                seen.push(doc);
                editors.push(e.clone());
            }
        }
        let keys: Vec<BufferKey> = editors
            .iter()
            .map(|e| {
                let doc = e.read(cx).document.read(cx);
                match &doc.path {
                    Some(path) => BufferKey::Path(path.clone()),
                    None => BufferKey::Untitled(e.read(cx).document.entity_id()),
                }
            })
            .collect();
        let numbers = {
            let workspace = cx.entity_id();
            let known = cx
                .default_global::<VimBuffers>()
                .0
                .entry(workspace)
                .or_default();
            effects::number_buffers(known, &keys)
        };
        let mut rows: Vec<(effects::BufferRow, Entity<EditorView>)> = editors
            .into_iter()
            .zip(numbers)
            .map(|(e, number)| {
                let line = e.update(cx, |e, cx| e.cursor_position(cx).row + 1);
                let document = e.read(cx).document.clone();
                let doc = document.read(cx);
                let name = match &doc.path {
                    Some(path) => path
                        .strip_prefix(&self.root)
                        .unwrap_or(path)
                        .display()
                        .to_string(),
                    None => doc.title(),
                };
                let id = document.entity_id();
                let row = effects::BufferRow {
                    number,
                    name,
                    current: id == current,
                    alternate: Some(id) == alternate,
                    active: shown.contains(&id),
                    read_only: doc.is_read_only(),
                    modified: doc.is_dirty(),
                    line,
                };
                (row, e)
            })
            .collect();
        rows.sort_by_key(|(row, _)| row.number);
        rows
    }

    /// `:b {N}`, `:b {name}`: the buffer's tab is shown and focused.
    fn vim_buffer(
        &mut self,
        editor: &Entity<EditorView>,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if arg.trim().is_empty() {
            return;
        }
        let rows = self.vim_buffers(editor, cx);
        let names: Vec<(usize, &str)> = rows
            .iter()
            .map(|(row, _)| (row.number, row.name.as_str()))
            .collect();
        let number = match effects::match_buffer(arg, &names) {
            Ok(number) => number,
            Err(e) => {
                editor.update(cx, |ed, cx| ed.vim_say(e, true, cx));
                return;
            }
        };
        let Some((_, target)) = rows.into_iter().find(|(row, _)| row.number == number) else {
            return;
        };
        match target.read(cx).path(cx) {
            Some(path) => self.open_path(path, false, cx),
            None => {
                let place = self.vim_tab_id(&target).and_then(|id| self.tab_place(id));
                if let Some((p, ix)) = place {
                    self.activate_tab(p, ix, window, cx);
                }
            }
        }
        self.focus_editor_now(window, cx);
    }

    /// `:q`, Ctrl+W c: the editor's tab closes as any close does, asking
    /// about unsaved changes; `:q!` closes it without asking.
    fn vim_close(
        &mut self,
        editor: &Entity<EditorView>,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.vim_tab_id(editor) else {
            return;
        };
        match (force, self.tab_place(id)) {
            (true, Some((p, ix))) => {
                self.remove_tab(p, ix, cx);
                self.focus_editor_now(window, cx);
                self.after_activate(cx);
            }
            _ => self.close_tabs(vec![id], window, cx),
        }
    }

    /// `:sp`, `:vs`, Ctrl+W s/v: a second view of the active tab's
    /// document in a new split below or to the right (`split-right`'s way).
    fn vim_split(
        &mut self,
        edge: crate::tiling::Edge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.split_active(edge, window, cx);
    }

    /// Helix mode's Ctrl+W `n` and `f`, `:vs {file}`: a new split at `edge`
    /// that holds what `open` names alone, and takes the focus. A file open
    /// in another split is a second view of it here. The new file is a
    /// scratch file also where `new-file` asks for a name
    /// (`createScratchOnNewFile` off): the split is of something.
    fn vim_split_alone(
        &mut self,
        editor: &Entity<EditorView>,
        edge: crate::tiling::Edge,
        open: Effect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The file first: one not found leaves no split behind.
        let (path, line, column) = match open {
            Effect::OpenFile { path, line, column } => {
                (self.vim_find_file(editor, &path, cx), line, column)
            }
            Effect::Edit {
                path: Some(path), ..
            } => (Some(self.vim_path(&path)), None, None),
            _ => (self.new_scratch(cx), None, None),
        };
        let Some(path) = path else {
            return;
        };
        let from = self.panes[self.active_pane].id;
        let new = self.insert_pane(self.active_pane, edge, cx);
        self.active_pane = new;
        self.open_path_unchecked(path.clone(), false, cx);
        if self.panes[new].tabs.is_empty() {
            // It cannot be shown (said by who tried).
            let pane = self.panes.remove(new);
            self.splits.remove(pane.id);
            self.active_pane = self.pane_index(from).unwrap_or(0);
        } else {
            self.vim_place(&path, line, column, cx);
        }
        self.focus_editor_now(window, cx);
        cx.notify();
    }

    /// Ctrl+W h/j/k/l: the split beside, else the open panel on that side;
    /// Ctrl+W w/W: the next or previous split.
    fn vim_focus(&mut self, focus: Focus, window: &mut Window, cx: &mut Context<Self>) {
        use crate::tiling::Edge;
        let edge = match focus {
            Focus::Next => return self.focus_next_split(&FocusNextSplit, window, cx),
            Focus::Previous => return self.focus_previous_split(&FocusPreviousSplit, window, cx),
            Focus::Left => Edge::Left,
            Focus::Right => Edge::Right,
            Focus::Up => Edge::Top,
            Focus::Down => Edge::Bottom,
        };
        let id = self.panes[self.active_pane].id;
        if let Some(p) = self
            .splits
            .neighbour(id, edge)
            .and_then(|id| self.pane_index(id))
        {
            self.focus_pane(p, window, cx);
            return;
        }
        if let Some(side) = panel_beside(focus) {
            self.vim_focus_panel(side, window, cx);
        }
    }

    /// Helix's Ctrl+W `H J K L`: this split and the one beside it that
    /// way change places, the focus staying with this one.
    fn vim_swap_split(&mut self, focus: Focus, cx: &mut Context<Self>) {
        use crate::tiling::Edge;
        let edge = match focus {
            Focus::Left => Edge::Left,
            Focus::Right => Edge::Right,
            Focus::Up => Edge::Top,
            Focus::Down => Edge::Bottom,
            Focus::Next | Focus::Previous => return,
        };
        let id = self.panes[self.active_pane].id;
        if let Some(other) = self.splits.neighbour(id, edge) {
            self.splits.swap(id, other);
            self.save_layout();
            cx.notify();
        }
    }

    /// `:only`, Ctrl+W o: the other splits go, their tabs joining this one
    /// (a second view of a document this split shows goes with them;
    /// nothing is closed, so nothing unsaved is asked about).
    fn vim_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keep = self.panes[self.active_pane].id;
        let others: Vec<_> = self
            .panes
            .iter()
            .map(|p| p.id)
            .filter(|id| *id != keep)
            .collect();
        for id in others {
            let Some(p) = self.pane_index(id) else {
                continue;
            };
            let pane = self.panes.remove(p);
            self.splits.remove(pane.id);
            let Some(k) = self.pane_index(keep) else {
                continue;
            };
            for tab in pane.tabs {
                let shown = tab.editor().is_some_and(|e| {
                    let doc = e.read(cx).document.entity_id();
                    self.panes[k].tabs.iter().any(|t| {
                        t.editor()
                            .is_some_and(|o| o.read(cx).document.entity_id() == doc)
                    })
                });
                if !shown {
                    self.panes[k].tabs.push(tab);
                }
            }
        }
        if let Some(k) = self.pane_index(keep) {
            self.active_pane = k;
        }
        self.focus_editor_now(window, cx);
        self.after_activate(cx);
    }

    // ---- the status bar ---------------------------------------------------

    /// Where the key hints' box and the toasts lie (`VimBar::hints`).
    pub(super) fn hints_place(&self, cx: &App) -> HintsPlace {
        let toasts = self.notifications.read(cx).toast_rect().map(|b| {
            Rect::new(
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        });
        HintsPlace {
            home: self.hints_home.clone(),
            toasts,
        }
    }

    /// The active editor's vim state for the status bar.
    pub(super) fn vim_bar(&self, cx: &App) -> Option<VimBar> {
        let editor = self.active_editor()?.read(cx);
        let status = editor.vim_status(cx)?;
        let (message, output) = editor.vim_message();
        Some(VimBar {
            status,
            message,
            output,
            hints: editor.vim_key_hints(cx),
            completions: editor.helix_completions(cx),
        })
    }
}

/// Ctrl+W pressed in a panel, waiting for its direction.
#[derive(Default)]
struct PanelCtrlW(bool);

impl Global for PanelCtrlW {}

/// What `:ls` numbers: a file, or a document with no file yet.
#[derive(Clone, Debug, PartialEq, Eq)]
enum BufferKey {
    Path(PathBuf),
    Untitled(EntityId),
}

/// Every buffer numbered so far, per workspace, in number order: a
/// number is kept for the session, as Vim's.
#[derive(Default)]
struct VimBuffers(std::collections::HashMap<EntityId, Vec<BufferKey>>);

impl Global for VimBuffers {}

/// What the status bar draws of vim mode.
pub(super) struct VimBar {
    pub status: app::Status,
    pub message: Option<(String, bool)>,
    pub output: Option<Vec<String>>,
    /// Helix mode's popup of the keys that may follow the pending ones.
    pub hints: Option<weep_helix::Info>,
    /// The completions of Helix mode's prompt, and the one Tab is on.
    pub completions: Option<weep_helix::Listing>,
}

/// The rows the prompt's completions show at once (estimate).
const COMPLETION_ROWS: usize = 12;

/// Which `max` of `len` completions show with `picked` the one Tab is on:
/// a page of them at a time.
fn completion_page(len: usize, picked: Option<usize>, max: usize) -> std::ops::Range<usize> {
    let first = picked.unwrap_or(0) / max * max;
    first..(first + max).min(len)
}

impl VimBar {
    /// The command line in place of the status bar's content, as Fleet's
    /// plugin draws it: the editor's face at the left, a bar caret.
    pub fn command_line(&self, theme: &Theme, m: &Metrics) -> Option<AnyElement> {
        let (text, caret) = self.status.command_line.clone()?;
        let prompt = caret.is_none();
        let caret = caret.unwrap_or(text.chars().count());
        let before: String = text.chars().take(caret).collect();
        let after: String = text.chars().skip(caret).collect();
        Some(
            div()
                .relative()
                .h(px(m.status_bar_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(px(m.vim_command_line_x))
                .font(gpui::font(theme.mono_font.clone()))
                .text_size(px(m.vim_pill_font))
                .text_color(theme.text_primary)
                .whitespace_nowrap()
                // The completions stand over the bar: not clipped to it.
                .when(self.completions.is_none(), |d| d.overflow_hidden())
                .children(self.completion_list(theme, m, None))
                .child(before)
                .when(!prompt, |d| {
                    d.child(
                        div()
                            .w(px(m.caret_width.max(1.)))
                            .h(px(m.vim_pill_font + 2.))
                            .bg(theme.editor_caret),
                    )
                })
                .child(after)
                .into_any_element(),
        )
    }

    /// The tui skin's command line: one row of cells.
    pub fn command_line_tui(
        &self,
        cell: crate::skin::Cell,
        cols: usize,
        theme: &Theme,
        m: &Metrics,
    ) -> Option<AnyElement> {
        let (text, caret) = self.status.command_line.clone()?;
        let at = caret
            .unwrap_or(text.chars().count())
            .min(text.chars().count());
        let before: String = text.chars().take(at).collect();
        let under: String = text.chars().nth(at).map(String::from).unwrap_or(" ".into());
        let after: String = text.chars().skip(at + 1).collect();
        let cells = |n: usize| px(n as f32 * cell.w);
        let seg = |t: String| {
            div()
                .w(cells(t.chars().count()))
                .h(px(cell.h))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(t)
        };
        Some(
            div()
                .relative()
                .children(self.completion_list(theme, m, Some(cell)))
                .w(cells(cols))
                .h(px(cell.h))
                .flex()
                .font_family(theme.mono_font.clone())
                .text_size(px(cell.font_size))
                .line_height(px(cell.h))
                .text_color(theme.text_primary)
                .child(seg(before))
                .child(
                    seg(under)
                        .bg(theme.editor_caret)
                        .text_color(theme.island_background),
                )
                .child(seg(after))
                .into_any_element(),
        )
    }

    /// The recording tag and the mode pill (Fleet's skin), for the status
    /// bar's right end.
    pub fn pill(&self, theme: &Theme, m: &Metrics) -> AnyElement {
        let colors = theme.vim.for_mode(self.status.mode);
        let tag = self.status.recording.map(|register| {
            let r = theme.vim.recording;
            div()
                .w(px(m.vim_tag_width))
                .h(px(m.vim_pill_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .px(px(m.vim_tag_pad))
                .gap(px(m.vim_tag_pad))
                .rounded(px(m.vim_pill_radius))
                .border_1()
                .border_color(r.border)
                .bg(r.background)
                .text_color(r.text)
                .text_size(px(m.vim_pill_font))
                .font_weight(FontWeight::MEDIUM)
                // The record icon: a ring round a dot, the expui set having
                // none (WEEP's own drawing).
                .child(
                    div()
                        .size(px(m.vim_tag_icon))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(theme.text_dangerous)
                        .child(
                            div()
                                .size(px(m.vim_tag_icon / 2.))
                                .rounded_full()
                                .bg(theme.text_dangerous),
                        ),
                )
                .child(register.to_string())
        });
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .ml(px(m.vim_pill_gap))
            .mr(px(-m.status_pad_right))
            .gap(px(m.vim_tag_gap))
            .children(tag)
            .child(
                div()
                    .w(px(m.vim_pill_width))
                    .h(px(m.vim_pill_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.vim_pill_radius))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.background)
                    .text_color(colors.text)
                    .text_size(px(m.vim_pill_font))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .child(self.status.mode),
            )
            .into_any_element()
    }

    /// The tui skin's tag and pill: cells in the mode's colours, ` NORMAL `
    /// and ` ●A `.
    pub fn pill_tui(&self, cell: crate::skin::Cell, theme: &Theme) -> Vec<AnyElement> {
        let cells = |n: usize| px(n as f32 * cell.w);
        let seg = |t: String, c: crate::theme::PillColors| {
            div()
                .w(cells(t.chars().count()))
                .h(px(cell.h))
                .flex_shrink_0()
                .whitespace_nowrap()
                .bg(c.background)
                .text_color(c.text)
                .font_weight(FontWeight::BOLD)
                .child(t)
                .into_any_element()
        };
        let mut out = Vec::new();
        if let Some(register) = self.status.recording {
            out.push(seg(format!(" ●{register} "), theme.vim.recording));
            out.push(div().w(cells(1)).flex_shrink_0().into_any_element());
        }
        out.push(seg(
            format!(" {} ", self.status.mode),
            theme.vim.for_mode(self.status.mode),
        ));
        out
    }

    /// Helix mode's key hints over the status bar's right end while keys
    /// are pending: the menu's title, then a row per key that may follow
    /// with what it does, in the box a long message has.
    /// The box keeps clear of the notification toasts (`place`,
    /// [`hints_shift`]).
    pub fn hints(
        &self,
        theme: &Theme,
        m: &Metrics,
        tui: Option<crate::skin::Cell>,
        place: &HintsPlace,
    ) -> Option<AnyElement> {
        let Some(info) = self.hints.clone() else {
            place.home.set(None);
            return None;
        };
        let (dx, dy) = place.shift(m, tui);
        let measure = {
            let home = place.home.clone();
            gpui::canvas(
                move |bounds, window, _| {
                    // Where the box would lie unmoved.
                    let at = Rect::new(
                        f32::from(bounds.origin.x) + dx,
                        f32::from(bounds.origin.y) + dy,
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    );
                    if home.get() != Some(at) {
                        home.set(Some(at));
                        crate::skin::redraw(window);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        };
        let (size, pad) = match tui {
            Some(cell) => (cell.font_size, cell.w),
            None => (m.vim_pill_font, m.popup_pad),
        };
        let lines = hint_lines(&info);
        Some(
            div()
                .absolute()
                .right(px(m.island_margin + dx))
                .bottom(px(m.status_bar_height + dy))
                .child(measure)
                .max_h(px(size * 2. * 40.))
                .overflow_hidden()
                .p(px(pad))
                .when(tui.is_none(), |d| d.rounded(px(m.popup_radius)))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .text_color(theme.popup_text)
                .font_family(theme.mono_font.clone())
                .text_size(px(size))
                .when_some(tui, |d, cell| d.line_height(px(cell.h)))
                .child(
                    div()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::BOLD)
                        .child(info.title),
                )
                .children(lines.into_iter().map(|(key, text)| {
                    div()
                        .flex()
                        .whitespace_nowrap()
                        .child(div().text_color(theme.link).child(key))
                        .child(text)
                }))
                .into_any_element(),
        )
    }

    /// The completions of Helix mode's prompt over the command line, in
    /// the key hints' box at the left: a row each with what a command does,
    /// the one Tab is on lit, how many there are once they do not all show.
    fn completion_list(
        &self,
        theme: &Theme,
        m: &Metrics,
        tui: Option<crate::skin::Cell>,
    ) -> Option<AnyElement> {
        let (items, picked) = self.completions.as_ref()?;
        let (size, pad) = match tui {
            Some(cell) => (cell.font_size, cell.w),
            None => (m.vim_pill_font, m.popup_pad),
        };
        let page = completion_page(items.len(), *picked, COMPLETION_ROWS);
        let width = items[page.clone()]
            .iter()
            .map(|(text, _)| text.chars().count())
            .max()
            .unwrap_or(0);
        let more = (page.len() < items.len())
            .then(|| format!("{}-{} of {}", page.start + 1, page.end, items.len()));
        Some(
            div()
                .absolute()
                .left(px(m.island_margin))
                .bottom(px(tui.map_or(m.status_bar_height, |c| c.h)))
                .overflow_hidden()
                .p(px(pad))
                .when(tui.is_none(), |d| d.rounded(px(m.popup_radius)))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .text_color(theme.popup_text)
                .font_family(theme.mono_font.clone())
                .text_size(px(size))
                .when_some(tui, |d, cell| d.line_height(px(cell.h)))
                .children(page.map(|ix| {
                    let (text, doc) = &items[ix];
                    let lit = *picked == Some(ix);
                    div()
                        .flex()
                        .whitespace_nowrap()
                        .when(lit, |d| {
                            d.bg(theme.list_bg_focused)
                                .text_color(theme.list_text_focused)
                        })
                        .child(
                            div()
                                .when(!lit, |d| d.text_color(theme.link))
                                .child(format!("{text:<width$}  ")),
                        )
                        .child(doc.clone())
                }))
                .children(more.map(|t| div().text_color(theme.text_tertiary).child(t)))
                .into_any_element(),
        )
    }

    /// A message of several lines over the status bar's left end, until
    /// the next key.
    pub fn output(
        &self,
        theme: &Theme,
        m: &Metrics,
        tui: Option<crate::skin::Cell>,
    ) -> Option<AnyElement> {
        let lines = self.output.clone()?;
        let (size, pad) = match tui {
            Some(cell) => (cell.font_size, cell.w),
            None => (m.vim_pill_font, m.popup_pad),
        };
        Some(
            div()
                .absolute()
                .left(px(m.island_margin))
                .bottom(px(m.status_bar_height))
                .max_h(px(size * 2. * 30.))
                .overflow_hidden()
                .p(px(pad))
                .when(tui.is_none(), |d| d.rounded(px(m.popup_radius)))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .text_color(theme.popup_text)
                .font(gpui::font(theme.mono_font.clone()))
                .text_size(px(size))
                .children(lines.into_iter().map(|l| {
                    div()
                        .whitespace_nowrap()
                        .child(if l.is_empty() { " ".to_string() } else { l })
                }))
                .into_any_element(),
        )
    }
}

/// Where the key hints' box lies: its own place as last laid out (`home`,
/// unmoved, in the window) and the toasts' (`toasts`), from which
/// [`hints_shift`] says how far it moves this frame.
#[derive(Clone, Default)]
pub struct HintsPlace {
    pub home: Rc<Cell<Option<Rect>>>,
    pub toasts: Option<Rect>,
}

impl HintsPlace {
    /// How far left and up of its home the box is drawn. The Fleet skin
    /// keeps the toasts' own gap (`toast_gap`) and stays under the toolbar;
    /// the tui skin moves by whole cells, a cell clear, under the top row.
    fn shift(&self, m: &Metrics, tui: Option<crate::skin::Cell>) -> (f32, f32) {
        let Some(home) = self.home.get() else {
            return (0., 0.);
        };
        match tui {
            Some(cell) => hints_shift(
                home,
                self.toasts,
                (cell.w, cell.h),
                (0., cell.h),
                Some((cell.w, cell.h)),
            ),
            None => hints_shift(
                home,
                self.toasts,
                (m.toast_gap, m.toast_gap),
                (m.island_margin, m.toolbar_height),
                None,
            ),
        }
    }
}

/// How far the key hints' box moves left and up from `home` (where it lies
/// by itself, over the status bar's right end) to be clear of the
/// notification toasts at `toasts`: nothing while they do not meet; else to
/// the toasts' left with `gap.0` between, when the box then still starts at
/// or after `least.0`; else above them with `gap.1` between, when its top
/// then stays at or under `least.1`; else nothing (the window is too small
/// for both, and the toast, which leaves by itself, lies over the box as
/// before). `step` rounds a move up to whole cells (the tui skin's grid).
pub(super) fn hints_shift(
    home: Rect,
    toasts: Option<Rect>,
    gap: (f32, f32),
    least: (f32, f32),
    step: Option<(f32, f32)>,
) -> (f32, f32) {
    let Some(toasts) = toasts else {
        return (0., 0.);
    };
    let meet = home.x < toasts.right()
        && toasts.x < home.right()
        && home.y < toasts.bottom()
        && toasts.y < home.bottom();
    if !meet {
        return (0., 0.);
    }
    let whole = |v: f32, step: Option<f32>| match step {
        Some(step) if step > 0. => (v / step - 0.01).ceil().max(0.) * step,
        _ => v,
    };
    let dx = whole(home.right() - (toasts.x - gap.0), step.map(|s| s.0));
    if home.x - dx >= least.0 {
        return (dx, 0.);
    }
    let dy = whole(home.bottom() - (toasts.y - gap.1), step.map(|s| s.1));
    if home.y - dy >= least.1 {
        return (0., dy);
    }
    (0., 0.)
}

/// The key hints' rows as drawn: each key padded to the widest (the font
/// is the editor's, of one width), two spaces, then what it does.
fn hint_lines(info: &weep_helix::Info) -> Vec<(String, String)> {
    let width = info
        .rows
        .iter()
        .map(|(key, _)| key.chars().count())
        .max()
        .unwrap_or(0);
    info.rows
        .iter()
        .map(|(key, text)| (format!("{key:<width$}  "), text.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_hints_keep_clear_of_the_toasts() {
        let gap = (8., 8.);
        let least = (6., 40.);
        // The box over the status bar's right end, 300 by 400.
        let home = Rect::new(974., 376., 300., 400.);
        // No toast, or one that does not reach the box (the Fleet skin's,
        // under the toolbar): the box stays.
        assert_eq!(hints_shift(home, None, gap, least, None), (0., 0.));
        let high = Rect::new(954., 44., 320., 120.);
        assert_eq!(hints_shift(home, Some(high), gap, least, None), (0., 0.));
        // A toast over the box's corner: the box ends a gap before the
        // toast's left edge.
        let corner = Rect::new(954., 600., 320., 176.);
        assert_eq!(
            hints_shift(home, Some(corner), gap, least, None),
            (328., 0.)
        );
        // No room at the left (a narrow window): above the toast instead.
        let narrow = Rect::new(100., 376., 300., 400.);
        let toast = Rect::new(80., 600., 320., 176.);
        assert_eq!(
            hints_shift(narrow, Some(toast), gap, least, None),
            (0., 184.)
        );
        // Room for neither: as it was.
        let tall = Rect::new(100., 60., 300., 716.);
        assert_eq!(hints_shift(tall, Some(toast), gap, least, None), (0., 0.));
        // The tui skin: whole cells, a cell clear.
        let cell = (10., 20.);
        let home = Rect::new(690., 380., 300., 400.);
        let toast = Rect::new(725., 600., 265., 180.);
        assert_eq!(
            hints_shift(home, Some(toast), cell, (0., 20.), Some(cell)),
            (280., 0.)
        );
        let exact = Rect::new(720., 600., 270., 180.);
        assert_eq!(
            hints_shift(home, Some(exact), cell, (0., 20.), Some(cell)),
            (280., 0.)
        );
    }

    #[test]
    fn ctrl_w_from_a_panel() {
        assert_eq!(panel_move(Side::Left, 'l'), Some(PanelMove::Editor));
        assert_eq!(panel_move(Side::Right, 'h'), Some(PanelMove::Editor));
        assert_eq!(panel_move(Side::Bottom, 'k'), Some(PanelMove::Editor));
        assert_eq!(panel_move(Side::Bottom, 'w'), Some(PanelMove::Editor));
        assert_eq!(
            panel_move(Side::Bottom, 'h'),
            Some(PanelMove::Panel(Side::Left))
        );
        assert_eq!(
            panel_move(Side::Left, 'j'),
            Some(PanelMove::Panel(Side::Bottom))
        );
        assert_eq!(panel_move(Side::Left, 'h'), None);
        assert_eq!(panel_move(Side::Bottom, 'j'), None);
    }

    #[test]
    fn the_completions_show_a_page_at_a_time() {
        assert_eq!(completion_page(5, None, 12), 0..5);
        assert_eq!(completion_page(30, None, 12), 0..12);
        assert_eq!(completion_page(30, Some(11), 12), 0..12);
        assert_eq!(completion_page(30, Some(12), 12), 12..24);
        assert_eq!(completion_page(30, Some(29), 12), 24..30);
    }

    #[test]
    fn ctrl_w_from_an_editor_reaches_the_panels() {
        assert_eq!(panel_beside(Focus::Left), Some(Side::Left));
        assert_eq!(panel_beside(Focus::Right), Some(Side::Right));
        assert_eq!(panel_beside(Focus::Down), Some(Side::Bottom));
        assert_eq!(panel_beside(Focus::Up), None);
        assert_eq!(panel_beside(Focus::Next), None);
    }
}
