//! Vim mode in the view (`crate::vim` holds the rest): the view's
//! [`VimView`], a key fed to the engine over the document's buffer and
//! this view's cursor, typed text handed on from the text input (so insert
//! mode keeps the IME, dead keys and auto-pairs), the caret's shape and
//! place, the search highlight's boxes, the scrolls and re-indent the
//! engine asks for, and its messages for the status bar; Ctrl+N and Ctrl+P's
//! completion, the `z` commands' folds, a yank's flash, `gx`'s browser, the
//! wait for a longer mapping, `scrolloff` and the gutter's `number` and
//! `relativenumber`. The context a key is fed with carries the comment marks
//! of the language at the caret, `:r`'s file reader and the shell for
//! filters (`crate::vim::effects`). What only the workspace can do goes out
//! as [`EditorEvent::Vim`].
//!
//! Helix mode (`weep.helix.enabled`, `crate::helix`) goes the same way: the
//! state holds a [`HelixView`] in the [`VimView`]'s place, a key is fed to
//! `weep-helix`'s engine ([`EditorView::helix_feed`]) and its effects, which
//! are weep-vim's own type, are done by the same code; the mode, the caret
//! and the status come from whichever view the state holds.
//!
//! Nothing here runs with both modes off: [`EditorView::vim_active`] is
//! false and the view keeps no state.

use super::{fill_cells, shape_glyph, EditorEvent, EditorView, Folded, Prepaint};
use crate::list::Move;
use crate::theme::metrics::EDITOR_OVERSCROLL_LINES;
use crate::vim::{self as app, effects, Status};
use gpui::{
    point, px, App, Bounds, ClipboardItem, ContentMask, Context, Entity, Pixels, TextAlign, Window,
};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;
use weep_helix::HelixView;
use weep_settings::{CaretShape, LineNumbers};
use weep_syntax::{Fold, Language};
use weep_text::{Buffer, Cursor};
use weep_vim::{Effect, FoldCmd, Key, Mode, Outcome, ScrollTo, Viewport, VimView};

/// The view's vim state while vim mode is on.
#[derive(Default)]
pub struct VimState {
    view: VimView,
    /// Helix mode's view, in `view`'s place while that mode is the one on.
    helix: Option<HelixView>,
    /// The key fed before this one (insert's and the command line's
    /// Ctrl+R read the clipboard with the next).
    last: Option<Key>,
    /// The last message or error (red) for the status bar's line, until
    /// the next key.
    message: Option<(String, bool)>,
    /// A message of several lines (`:reg`, `:marks`), shown over the
    /// status bar until the next key.
    output: Option<Vec<String>>,
    /// Counts the keys fed: a wait for a longer mapping (`Effect::Timeout`)
    /// runs out only if none came since, and only the last wait asked for.
    keys: u64,
    timeout_serial: u64,
    /// The workspace's root (`vim_set_root`).
    root: Option<PathBuf>,
    /// `highlightedyank`: the char ranges just yanked, boxed for
    /// `YANK_FLASH_MS` or until the next key; the last flash's serial.
    flash: Vec<Range<usize>>,
    flash_serial: u64,
}

/// How long a yank's flash shows (`highlightedyank`; estimate).
const YANK_FLASH_MS: u64 = 200;

impl EditorView {
    /// Whether vim mode acts in this view: on, and a view of its own (not
    /// Goto's preview, a hosted result, a bare preview), no rename running.
    pub fn vim_active(&self, cx: &App) -> bool {
        (app::enabled(cx) || crate::helix::enabled(cx))
            && !self.read_only
            && !self.bare
            && self.embed.is_none()
            && self.rename.is_none()
    }

    /// The room the view scrolls past the text's end: Fleet's few lines, and
    /// with vim mode on Vim's, the last row up to the view's top
    /// (`crate::vim::effects::overscroll`) over rows marked `~`.
    pub(super) fn overscroll(&self, cx: &App) -> Pixels {
        let lh = self.line_height();
        if !self.vim_tildes(cx) {
            return lh * EDITOR_OVERSCROLL_LINES;
        }
        px(effects::overscroll(
            f32::from(self.last_bounds.size.height),
            f32::from(self.top_inset),
            f32::from(lh),
        ))
    }

    /// Vim's rows past the text's end, each marked `~`: vim mode's alone
    /// (Helix mode keeps Fleet's few lines).
    pub fn vim_tildes(&self, cx: &App) -> bool {
        self.vim_active(cx) && !crate::helix::enabled(cx)
    }

    /// Vim mode hides the row after the text's final line break
    /// (`weep_vim::motion::last_row`), unless insert mode's caret is on it:
    /// a line Enter just broke at the end of a text that had no final line
    /// break, which Escape keeps (`weep_vim` adds a second line break).
    /// Helix mode shows that row, and `j` goes to it.
    pub fn vim_hides_last_row(&self, cx: &App) -> bool {
        if !self.vim_active(cx) || crate::helix::enabled(cx) {
            return false;
        }
        if !matches!(self.vim_mode(), Mode::Insert | Mode::Replace) {
            return true;
        }
        let buffer = &self.document.read(cx).buffer;
        let len = buffer.len_chars();
        let on_it = len > 0
            && buffer.char_at(len - 1) == Some('\n')
            && self.cursor.selections().iter().any(|s| s.head >= len);
        !on_it
    }

    pub fn vim_mode(&self) -> Mode {
        self.vim.as_ref().map_or(Mode::Normal, |s| match &s.helix {
            Some(helix) => helix.vim_mode(),
            None => s.view.mode(),
        })
    }

    /// A popup up that Escape closes before vim sees it (`crate::vim::route`).
    pub fn vim_popup_open(&self) -> bool {
        self.smart.any_popup()
            || self.macro_expansion.is_some()
            || self.interline.is_some()
            || self.snippet.is_some()
    }

    /// What the status bar shows of the mode.
    pub fn vim_status(&self, cx: &App) -> Option<Status> {
        if !self.vim_active(cx) {
            return None;
        }
        if crate::helix::enabled(cx) {
            let fresh;
            let view = match self.vim.as_ref().and_then(|s| s.helix.as_ref()) {
                Some(view) => view,
                None => {
                    fresh = HelixView::new();
                    &fresh
                }
            };
            let recording = cx
                .try_global::<crate::helix::HelixGlobal>()
                .and_then(|g| g.helix.recording());
            return Some(Status {
                mode: view.mode_name(),
                pending: view.pending_keys(),
                command_line: view.command_line().as_ref().map(app::command_line_text),
                recording,
            });
        }
        let fresh;
        let view = match &self.vim {
            Some(s) => &s.view,
            None => {
                fresh = VimView::new();
                &fresh
            }
        };
        let recording = cx
            .try_global::<app::VimGlobal>()
            .and_then(|g| g.vim.recording());
        Some(Status {
            mode: view.mode_name(),
            pending: view.pending_keys(),
            command_line: view.command_line().as_ref().map(app::command_line_text),
            recording,
        })
    }

    /// Helix mode's popup of the keys that may follow the pending ones
    /// (`weep.helix.keyHints`, the engine's `auto-info`): its title and rows.
    pub fn vim_key_hints(&self, cx: &App) -> Option<weep_helix::Info> {
        if !self.vim_active(cx) || !crate::helix::key_hints(cx) {
            return None;
        }
        let view = self.vim.as_ref()?.helix.as_ref()?;
        cx.try_global::<crate::helix::HelixGlobal>()?
            .helix
            .info(view)
    }

    /// The completions of Helix mode's prompt (what Tab puts in, what it
    /// is) and the one Tab is on.
    pub fn helix_completions(&self, cx: &App) -> Option<weep_helix::Listing> {
        if !self.vim_active(cx) {
            return None;
        }
        self.vim.as_ref()?.helix.as_ref()?.completions()
    }

    /// Helix mode's `gw` labels while it waits for one: the row and column
    /// each char of them is drawn at, over the text.
    fn jump_labels(&self, cx: &App) -> Vec<(usize, usize, char)> {
        let Some(view) = self.vim.as_ref().and_then(|s| s.helix.as_ref()) else {
            return Vec::new();
        };
        let buffer = &self.document.read(cx).buffer;
        let labels = view.jump_labels(buffer);
        if labels.is_empty() || !self.vim_active(cx) {
            return Vec::new();
        }
        let len = buffer.len_chars();
        let mut out = Vec::new();
        for (at, label) in labels {
            for (i, c) in label.chars().enumerate() {
                if at + i < len {
                    let p = buffer.offset_to_point(at + i);
                    out.push((p.row, p.column, c));
                }
            }
        }
        out
    }

    /// The key the engine would be asked about (`crate::helix::route`).
    pub fn helix_takes(&self, key: Key, cx: &App) -> bool {
        let fresh;
        let view = match self.vim.as_ref().and_then(|s| s.helix.as_ref()) {
            Some(view) => view,
            None => {
                fresh = HelixView::new();
                &fresh
            }
        };
        match cx.try_global::<crate::helix::HelixGlobal>() {
            Some(g) => g.helix.takes(view, key),
            None => weep_helix::Helix::new().takes(view, key),
        }
    }

    /// Whether `key` goes on with the keys Helix mode has pending
    /// (`Helix::binds_pending`).
    pub fn helix_binds_pending(&self, key: Key, cx: &App) -> bool {
        let Some(view) = self.vim.as_ref().and_then(|s| s.helix.as_ref()) else {
            return false;
        };
        cx.try_global::<crate::helix::HelixGlobal>()
            .is_some_and(|g| g.helix.binds_pending(view, key))
    }

    /// Whether Helix mode's engine may read the clipboard with `key`.
    pub fn helix_wants_clipboard(&self, key: Key, cx: &App) -> bool {
        let Some(view) = self.vim.as_ref().and_then(|s| s.helix.as_ref()) else {
            return false;
        };
        cx.try_global::<crate::helix::HelixGlobal>()
            .is_some_and(|g| g.helix.wants_clipboard(view, key))
    }

    /// The last message (or error, `true`) and the lines of a long one.
    pub fn vim_message(&self) -> (Option<(String, bool)>, Option<Vec<String>>) {
        match &self.vim {
            Some(s) => (s.message.clone(), s.output.clone()),
            None => (None, None),
        }
    }

    /// The key fed last (Ctrl+R reads a register with the next).
    pub fn vim_last_key(&self) -> Option<Key> {
        self.vim.as_ref().and_then(|s| s.last)
    }

    /// A message (or error) of the workspace's for the status bar's line,
    /// as the engine's own are shown.
    pub fn vim_say(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        if let Some(state) = &mut self.vim {
            state.message = Some((text, error));
            cx.notify();
        }
    }

    /// A message of the workspace's as the engine's own are shown: one
    /// line on the status bar's line, several in the box over it (`:ls`).
    pub fn vim_show(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(state) = &mut self.vim {
            let (line, lines) = app::split_message(&text);
            state.message = Some((line, false));
            state.output = lines;
            cx.notify();
        }
    }

    /// The rows the view shows, for `H`, `M`, `L` and the scrolls.
    fn vim_viewport(&mut self, cx: &App) -> Viewport {
        self.sync_map(cx);
        let first = self.map.row_at(self.scroll_y.max(px(0.)) + self.top_inset);
        let top = self.map.at(first).0;
        Viewport {
            top,
            rows: self.rows_per_page().max(1),
        }
    }

    /// Feeds `key` to the engine (the clipboard's text read before, for
    /// a key that may put it): the view's own effects done here, the
    /// workspace's handed on as [`EditorEvent::Vim`].
    pub fn vim_feed(
        &mut self,
        key: Key,
        clipboard: Option<String>,
        cx: &mut Context<Self>,
    ) -> Outcome {
        if crate::helix::enabled(cx) {
            return self.helix_feed(key, clipboard, cx);
        }
        self.vim_run(
            clipboard,
            Some(key),
            |vim, view, buffer, cursor, ctx| vim.feed(view, buffer, cursor, ctx, key),
            cx,
        )
    }

    /// The view's state taken for a key: the last key's message, output and
    /// flash gone.
    fn vim_begin(&mut self, fed: bool) -> VimState {
        let mut state = self.vim.take().unwrap_or_default();
        state.message = None;
        state.output = None;
        state.flash.clear();
        if fed {
            // A wait for a longer mapping ends with any key.
            state.keys += 1;
        }
        state
    }

    /// [`EditorView::vim_feed`] with Helix mode on: `key` to `weep-helix`'s
    /// engine, with the tree's nodes and symbols when the key may ask them.
    fn helix_feed(
        &mut self,
        key: Key,
        clipboard: Option<String>,
        cx: &mut Context<Self>,
    ) -> Outcome {
        let mut state = self.vim_begin(true);
        let mut hview = state.helix.take().unwrap_or_default();
        let path = self.path(cx);
        let file = path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let viewport = self.vim_viewport(cx);
        let pairs = self.language(cx).is_some_and(Language::auto_pairs);
        let cwd = state
            .root
            .clone()
            .or_else(|| {
                path.as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
            })
            .unwrap_or_else(|| PathBuf::from("."));
        let wants = cx
            .try_global::<crate::helix::HelixGlobal>()
            .map_or(weep_helix::Wants::default(), |g| {
                g.helix.wants_syntax(&hview, key)
            });
        let tree = wants.any().then(|| {
            self.document
                .update(cx, |doc, _| crate::helix::Tree::of(doc, wants))
        });
        let read = move || clipboard.clone();
        // One limit for all of the key's commands.
        let began = std::cell::Cell::new(None);
        let shell = |line: &str, input: &str| {
            effects::run_shell_within(line, input, &cwd, &began, effects::SHELL_TIMEOUT)
        };
        // The changed rows against HEAD (`]g`, `mig`).
        let changes: Vec<Range<usize>> = self
            .document
            .read(cx)
            .hunks
            .iter()
            .map(|h| h.row..h.row + h.rows)
            .collect();
        // `j` and `k` by the rows drawn, where lines wrap: the map of the
        // text as it is before the key, of no use once a macro changed it.
        self.sync_map(cx);
        let laid_out = self.document.read(cx).buffer.version();
        let wrapped = self.map.wraps().then(|| std::mem::take(&mut self.map));
        let rows = wrapped.as_ref().map(|map| {
            move |buffer: &Buffer, at: usize, delta: isize, goal: Option<usize>| {
                (buffer.version() == laid_out).then(|| {
                    let (to, goal) = map.move_rows(buffer, at, goal, delta);
                    // On the first or last row the caret stays, as Helix's
                    // (the editor's own arrows go to the text's end).
                    let row = |at| {
                        let p = buffer.offset_to_point(at);
                        map.display_row(p.row, p.column)
                    };
                    (if row(to) == row(at) { at } else { to }, goal)
                })
            }
        });
        let completions = crate::helix::Completions {
            root: cwd.clone(),
            home: crate::open_path::home(),
        };
        let ctx = weep_helix::Context {
            file: file.as_deref(),
            viewport,
            clipboard: Some(&read),
            auto_pairs: pairs,
            indenter: self.options.indenter,
            shell: Some(&shell),
            syntax: tree.as_ref().map(|t| t as &dyn weep_helix::Syntax),
            changes: Some(&changes),
            visual: rows.as_ref().map(|f| {
                f as &dyn Fn(&Buffer, usize, isize, Option<usize>) -> Option<(usize, usize)>
            }),
            complete: Some(&completions),
        };
        let before = self.document.read(cx).buffer.version();
        let scroll_before = self.scroll_y;
        let editable = {
            let doc = self.document.read(cx);
            doc.too_big().is_none() && !doc.is_read_only()
        };
        let outcome = if editable {
            let cursor = &mut self.cursor;
            let document = self.document.clone();
            let view = &mut hview;
            crate::helix::with(cx, |helix, cx| {
                document.update(cx, |doc, cx| {
                    cursor.sync(&doc.buffer);
                    let mut out = Outcome::default();
                    doc.edit(cx, |buffer| {
                        out = helix.feed(view, buffer, cursor, &ctx, key)
                    });
                    out
                })
            })
        } else {
            // A read-only file moves but never changes, as with vim mode.
            let mut buffer: Buffer = self.document.read(cx).buffer.clone();
            let saved = (hview.clone(), self.cursor.clone());
            self.cursor.sync(&buffer);
            let view = &mut hview;
            let cursor = &mut self.cursor;
            let out = crate::helix::with(cx, |helix, _| {
                helix.feed(view, &mut buffer, cursor, &ctx, key)
            });
            if buffer.version() != before {
                (hview, self.cursor) = saved;
                self.refuse_edit(cx);
            }
            out
        };
        state.helix = Some(hview);
        if let Some(map) = wrapped {
            self.map = map;
        }
        self.vim_done(state, outcome, Some(key), before, scroll_before, cx)
    }

    /// Types the keys Helix mode's insert mode holds for a longer binding
    /// (`j` of `jk`, [`HelixView::holds_keys`]): called before whatever goes
    /// round the engine, so a save, a completion or a click finds them in
    /// the text.
    pub fn helix_flush(&mut self, cx: &mut Context<Self>) {
        let holds = |s: &VimState| s.helix.as_ref().is_some_and(HelixView::holds_keys);
        if !self.vim.as_ref().is_some_and(holds) || !self.vim_active(cx) {
            return;
        }
        let Some(mut view) = self.vim.as_mut().and_then(|s| s.helix.take()) else {
            return;
        };
        let ctx = weep_helix::Context {
            auto_pairs: self.language(cx).is_some_and(Language::auto_pairs),
            indenter: self.options.indenter,
            ..Default::default()
        };
        let mut changed = false;
        if !self.refuse_edit(cx) {
            let cursor = &mut self.cursor;
            let document = self.document.clone();
            let view = &mut view;
            changed = crate::helix::with(cx, |helix, cx| {
                document.update(cx, |doc, cx| {
                    let mut changed = false;
                    doc.edit(cx, |buffer| {
                        changed = helix.flush(view, buffer, cursor, &ctx)
                    });
                    changed
                })
            });
        }
        if let Some(state) = &mut self.vim {
            state.helix = Some(view);
        }
        if changed {
            self.after_edit(cx);
        }
    }

    /// The workspace's root, where `gf` and `:r` look after the document's
    /// folder and where a shell command runs: the workspace tells it with
    /// each key.
    pub fn vim_set_root(&mut self, root: PathBuf) {
        if let Some(state) = &mut self.vim {
            state.root = Some(root);
        }
    }

    /// The engine's `op` (a key, or a pending mapping's wait run out) on
    /// the document's buffer and this view's cursor, with a [`weep_vim::Context`]
    /// built for it; then its effects, as for a key.
    fn vim_run(
        &mut self,
        clipboard: Option<String>,
        fed: Option<Key>,
        op: impl FnOnce(
            &mut weep_vim::Vim,
            &mut VimView,
            &mut Buffer,
            &mut Cursor,
            &weep_vim::Context,
        ) -> Outcome,
        cx: &mut Context<Self>,
    ) -> Outcome {
        let mut state = self.vim_begin(fed.is_some());
        let path = self.path(cx);
        let file = path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let viewport = self.vim_viewport(cx);
        let pairs = self.language(cx).is_some_and(Language::auto_pairs);
        let indenter = self.options.indenter;
        // `gc`'s marks: the language at the caret's, as `comment-line` finds them.
        let comments = self.comment_language(cx);
        let dir = path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let root = state.root.clone();
        let home = crate::open_path::home();
        let cwd = root
            .clone()
            .or_else(|| dir.clone())
            .unwrap_or_else(|| PathBuf::from("."));
        let read = move || clipboard.clone();
        let read_file =
            |name: &str| effects::read_file(name, dir.as_deref(), root.as_deref(), home.as_deref());
        let shell =
            |line: &str, input: &str| effects::run_shell(line, input, &cwd, effects::SHELL_TIMEOUT);
        let ctx = weep_vim::Context {
            file: file.as_deref(),
            viewport,
            clipboard: Some(&read),
            auto_pairs: pairs,
            indenter,
            line_comment: comments.and_then(|l| l.line_comment),
            block_comment: comments.and_then(|l| l.block_comment),
            read_file: Some(&read_file),
            shell: Some(&shell),
        };
        let before = self.document.read(cx).buffer.version();
        let scroll_before = self.scroll_y;
        let editable = {
            let doc = self.document.read(cx);
            doc.too_big().is_none() && !doc.is_read_only()
        };
        let outcome = if editable {
            let cursor = &mut self.cursor;
            let document = self.document.clone();
            let view = &mut state.view;
            app::with(cx, |vim, cx| {
                document.update(cx, |doc, cx| {
                    cursor.sync(&doc.buffer);
                    let mut out = Outcome::default();
                    doc.edit(cx, |buffer| out = op(vim, view, buffer, cursor, &ctx));
                    out
                })
            })
        } else {
            // A read-only file moves but never changes: a key that would
            // edit is undone here and the read-only card shows.
            let mut buffer: Buffer = self.document.read(cx).buffer.clone();
            let saved = (state.view.clone(), self.cursor.clone());
            self.cursor.sync(&buffer);
            let view = &mut state.view;
            let cursor = &mut self.cursor;
            let out = app::with(cx, |vim, _| op(vim, view, &mut buffer, cursor, &ctx));
            if buffer.version() != before {
                (state.view, self.cursor) = saved;
                self.refuse_edit(cx);
            }
            out
        };
        self.vim_done(state, outcome, fed, before, scroll_before, cx)
    }

    /// After the engine (either mode's) took a key: the view's own effects
    /// done here, the scroll, the workspace's handed on as
    /// [`EditorEvent::Vim`]. `before` is the buffer's version and
    /// `scroll_before` the view's scroll before the key.
    fn vim_done(
        &mut self,
        mut state: VimState,
        outcome: Outcome,
        fed: Option<Key>,
        before: u64,
        scroll_before: Pixels,
        cx: &mut Context<Self>,
    ) -> Outcome {
        if fed.is_some() {
            state.last = fed;
        }
        let helix = state.helix.is_some();
        let mut rest = Vec::new();
        let mut scroll = None;
        let mut complete = None;
        for effect in &outcome.effects {
            match effect {
                Effect::Scroll(rows) => scroll = Some(Err(*rows)),
                Effect::ScrollCaret(to) => scroll = Some(Ok(*to)),
                Effect::Message(text) => {
                    let (line, lines) = app::split_message(text);
                    state.message = Some((line, false));
                    state.output = lines;
                }
                Effect::Error(text) => state.message = Some((text.clone(), true)),
                Effect::ClipboardWrite(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    cx.emit(EditorEvent::Copied(text.clone()));
                }
                // Helix mode's `:theme {name}`: the setting, as the selector
                // writes it.
                Effect::OptionSet { name, value } if helix && name == "theme" => {
                    if crate::assets::THEMES.iter().any(|(n, _)| n == value) {
                        crate::settings::set_value("theme", serde_json::json!(value), cx);
                    } else {
                        state.message = Some((format!("Could not load theme '{value}'"), true));
                    }
                }
                // `number`, `relativenumber`: every editor's gutter at once.
                Effect::OptionSet { .. } => cx.refresh_windows(),
                Effect::Complete { forward } => complete = Some(*forward),
                Effect::Yanked(ranges) => {
                    state.flash = ranges.clone();
                    state.flash_serial += 1;
                    let serial = state.flash_serial;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(YANK_FLASH_MS))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(state) = &mut this.vim {
                                if state.flash_serial == serial {
                                    state.flash.clear();
                                    cx.notify();
                                }
                            }
                        });
                    })
                    .detach();
                }
                Effect::Timeout(ms) => {
                    // Fires only if no key came meanwhile, and only for the
                    // last wait asked for.
                    let keys = state.keys;
                    state.timeout_serial += 1;
                    let serial = state.timeout_serial;
                    let ms = *ms;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(ms))
                            .await;
                        let _ = this.update(cx, |this, cx| {
                            let waiting = this
                                .vim
                                .as_ref()
                                .is_some_and(|s| s.keys == keys && s.timeout_serial == serial);
                            if waiting && this.vim_active(cx) {
                                this.vim_timeout(cx);
                            }
                        });
                    })
                    .detach();
                }
                Effect::OpenUrl(url) => match effects::url_to_open(url) {
                    Some(url) => cx.open_url(&url),
                    None => state.message = Some((effects::not_a_link(url), true)),
                },
                Effect::Beep | Effect::SearchHighlight(_) => {}
                Effect::Reindent(_) | Effect::Fold(_) => {}
                other => rest.push(other.clone()),
            }
        }
        self.vim = Some(state);
        for effect in &outcome.effects {
            match effect {
                Effect::Reindent(rows) => self.vim_reindent(rows.clone(), cx),
                Effect::Fold(cmd) => {
                    if let Err(e) = self.vim_fold(*cmd, cx) {
                        self.vim_say(e, true, cx);
                    }
                }
                _ => {}
            }
        }
        if self.document.read(cx).buffer.version() != before {
            self.after_edit(cx);
        } else {
            self.after_move(cx);
        }
        match scroll {
            Some(Err(rows)) => self.vim_scroll(scroll_before, rows, cx),
            Some(Ok(to)) => self.vim_scroll_caret(to, cx),
            None => self.vim_scrolloff(cx),
        }
        if let Some(forward) = complete {
            self.vim_complete(forward, cx);
        }
        if !rest.is_empty() {
            cx.emit(EditorEvent::Vim(rest));
        }
        cx.notify();
        outcome
    }

    /// The wait for a longer mapping ran out (`Effect::Timeout`): the
    /// mapping the keys pending are runs, as a key's would.
    fn vim_timeout(&mut self, cx: &mut Context<Self>) {
        let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
        self.vim_run(
            clipboard,
            None,
            |vim, view, buffer, cursor, ctx| vim.timeout(view, buffer, cursor, ctx),
            cx,
        );
    }

    /// Insert mode's Ctrl+N and Ctrl+P: the completion popup's selection
    /// down or up while it is open, else the popup opened as `completion`
    /// opens it.
    fn vim_complete(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.complete_step(if forward { Move::Down } else { Move::Up }, cx) {
            cx.emit(EditorEvent::Completion { explicit: true });
        }
    }

    /// The `z` commands on this view's folds (the syntax tree's blocks, as
    /// `editor/collapse-folding` folds them); a caret left inside a fold
    /// goes to its head row. Vim's error when the caret is in no fold.
    fn vim_fold(&mut self, cmd: FoldCmd, cx: &mut Context<Self>) -> Result<(), String> {
        if self.embed.is_some() {
            return Ok(());
        }
        let row = self.cursor_position(cx).row;
        // The widest block on each head row, as a fold made by a click is.
        let mut widest: BTreeMap<usize, Fold> = BTreeMap::new();
        let folds = self
            .document
            .update(cx, |doc, _| doc.exact_folds().to_vec());
        for fold in folds {
            if widest
                .get(&fold.start_row)
                .is_none_or(|w| w.end_row < fold.end_row)
            {
                widest.insert(fold.start_row, fold);
            }
        }
        let mut spans: BTreeMap<usize, usize> =
            widest.iter().map(|(s, f)| (*s, f.end_row)).collect();
        for f in &self.map.folds {
            spans.entry(f.start_row).or_insert(f.end_row);
        }
        let spans: Vec<(usize, usize)> = spans.into_iter().collect();
        let closed: Vec<usize> = self.map.folds.iter().map(|f| f.start_row).collect();
        let heads = effects::fold_heads(&spans, &closed, row, cmd)
            .ok_or_else(|| "E490: No fold found".to_string())?;
        let folded: Vec<Folded> = {
            let buffer = &self.document.read(cx).buffer;
            heads
                .iter()
                .filter_map(|head| {
                    let kept = self.map.folds.iter().find(|f| f.start_row == *head);
                    kept.cloned()
                        .or_else(|| widest.get(head).map(|f| Folded::from_fold(f, buffer)))
                })
                .collect()
        };
        if folded == self.map.folds {
            return Ok(());
        }
        self.map.folds = folded;
        self.rebuild_map(cx);
        // Vim's caret on a closed fold is on its first line, in its column;
        // other carets hidden by a fold are let go, as a fold's click does.
        let folds = self.map.folds.clone();
        let hidden_in = |row: usize| {
            folds
                .iter()
                .find(|f| row > f.start_row && row <= f.end_row)
                .map(|f| f.start_row)
        };
        let (at, any_hidden) = self.with_buffer(cx, |c, b| {
            let any = c
                .selections()
                .iter()
                .any(|s| hidden_in(b.offset_to_point(s.head).row).is_some());
            (b.offset_to_point(c.selection.head), any)
        });
        if any_hidden {
            let head = hidden_in(at.row);
            self.go(cx, |c, b| {
                let offset = match head {
                    Some(head) => {
                        let column = at.column.min(b.line_len(head).saturating_sub(1));
                        b.point_to_offset(weep_text::Point::new(head, column))
                    }
                    None => c.selection.head,
                };
                c.set_cursor(b, offset);
            });
        }
        cx.notify();
        Ok(())
    }

    /// `scrolloff` after a key moved the caret: as many rows kept in view
    /// above and below it (at most half the view's).
    fn vim_scrolloff(&mut self, cx: &App) {
        let so = if crate::helix::enabled(cx) {
            cx.try_global::<crate::helix::HelixGlobal>()
                .map_or(0, |g| g.helix.options.scrolloff)
        } else {
            cx.try_global::<app::VimGlobal>()
                .map_or(0, |g| g.vim.options.scrolloff)
        };
        if so == 0 || self.embed.is_some() {
            return;
        }
        self.sync_map(cx);
        let lh = f32::from(self.line_height());
        let height = f32::from(self.last_bounds.size.height);
        if height <= 0. || lh <= 0. {
            return;
        }
        let point = self.cursor_position(cx);
        let row = self.map.display_row(point.row, point.column);
        let sticky = self.sticky_rows.iter().filter(|r| **r < point.row).count() as f32;
        let covered = lh * sticky + f32::from(self.top_inset);
        let rows = ((height - covered) / lh).floor().max(0.) as usize;
        let so = effects::scrolloff_rows(so, rows);
        let above = f32::from(self.map.top(row.saturating_sub(so)));
        let below = f32::from(self.map.top(row + so)) + lh;
        let y = effects::scrolloff_y(f32::from(self.scroll_y), height, covered, above, below);
        let max = self.max_scroll_y(cx);
        self.scroll_y = px(y).clamp(self.min_scroll_y(), max.max(self.min_scroll_y()));
    }

    /// The gutter's numbers with vim mode on: `relativenumber` and `number`
    /// over `editor.lineNumbers` (`crate::vim::effects::gutter_numbers`).
    pub(super) fn vim_line_numbers(&self, setting: LineNumbers, cx: &App) -> (LineNumbers, bool) {
        if !self.vim_active(cx) {
            return (setting, false);
        }
        if crate::helix::enabled(cx) {
            // Helix's `line-number = "relative"` (the cursor's line keeps
            // its own number); else `editor.lineNumbers` as it is.
            let relative = cx
                .try_global::<crate::helix::HelixGlobal>()
                .is_some_and(|g| g.helix.options.relative_number);
            return effects::gutter_numbers(setting, true, relative);
        }
        match cx.try_global::<app::VimGlobal>() {
            Some(g) => {
                effects::gutter_numbers(setting, g.vim.options.number, g.vim.options.relativenumber)
            }
            None => (setting, false),
        }
    }

    /// Text from the text input with vim mode on: a typed char goes to the
    /// engine (insert and replace mode type it with the auto-pairs and the
    /// indenter, and keep it for `.` and a count; select mode replaces the
    /// selection), composed text in insert mode goes in as it is. Whether
    /// the text was taken here.
    pub(super) fn vim_typed(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if !self.vim_active(cx) || self.marked.is_some() {
            return false;
        }
        let mut chars = text.chars();
        let single = matches!((chars.next(), chars.next()), (Some(_), None));
        let mode = self.vim_mode();
        if !single && matches!(mode, Mode::Insert | Mode::Replace) {
            self.helix_flush(cx);
            return false;
        }
        let clipboard = self
            .vim
            .as_ref()
            .and_then(|s| s.last)
            .filter(|l| l.is_ctrl('r'))
            .and_then(|_| cx.read_from_clipboard())
            .and_then(|item| item.text());
        for c in text.chars() {
            self.vim_feed(Key::char(c), clipboard.clone(), cx);
        }
        // Nothing is typed yet by a key held for a longer binding.
        let holds = |s: &VimState| s.helix.as_ref().is_some_and(HelixView::holds_keys);
        let held = self.vim.as_ref().is_some_and(holds);
        if matches!(self.vim_mode(), Mode::Insert | Mode::Replace) && !held {
            self.smart_typed(text, cx);
        }
        true
    }

    /// After a click or a drag changed the selection: a selection made in
    /// normal mode is visual mode, carets made in visual mode normal mode.
    pub(super) fn vim_observe(&mut self, cx: &mut Context<Self>) {
        if !self.vim_active(cx) {
            return;
        }
        let mut state = self.vim.take().unwrap_or_default();
        let cursor = &mut self.cursor;
        let document = self.document.clone();
        if crate::helix::enabled(cx) {
            // The selections the mouse made are the view's own now.
            let view = state.helix.get_or_insert_with(HelixView::new);
            crate::helix::with(cx, |helix, cx| {
                document.update(cx, |doc, _| {
                    cursor.sync(&doc.buffer);
                    helix.observe(view, &mut doc.buffer, cursor);
                })
            });
            self.vim = Some(state);
            cx.notify();
            return;
        }
        let view = &mut state.view;
        app::with(cx, |vim, cx| {
            document.update(cx, |doc, _| {
                cursor.sync(&doc.buffer);
                vim.observe(view, &mut doc.buffer, cursor);
            })
        });
        self.vim = Some(state);
        cx.notify();
    }

    /// Each frame: the mode switched off drops the view's state, and so
    /// does the other mode taking over.
    pub(super) fn vim_frame(&mut self, cx: &App) {
        let Some(state) = &self.vim else {
            return;
        };
        if !self.vim_active(cx) || state.helix.is_some() != crate::helix::enabled(cx) {
            self.vim = None;
        }
    }

    /// The caret vim's mode draws, and whether it blinks: a block in
    /// normal, visual and operator-pending mode, still; a bar in insert and
    /// select mode, blinking as `editor.caretBlinkingEnabled` says; a line
    /// under the cell for `r` and replace mode; a bar too while the mouse
    /// drags a selection (`held_shape`). None with vim mode off.
    pub(super) fn vim_caret(&self, blink: bool, cx: &App) -> Option<(CaretShape, bool)> {
        if !self.vim_active(cx) {
            return None;
        }
        let shape = match self.vim.as_ref() {
            // Helix mode's `cursor-shape`: by its mode.
            Some(VimState {
                helix: Some(view), ..
            }) => cx
                .try_global::<crate::helix::HelixGlobal>()
                .map_or(weep_vim::CaretShape::Block, |g| g.helix.caret_shape(view)),
            Some(s) => s.view.caret_shape(),
            None => weep_vim::CaretShape::Block,
        };
        // Still while the mouse drags: the bar is where the selection ends.
        let held = self.dragging.is_some() || self.carries_text();
        let blink = blink && !held;
        Some(match held_shape(shape, held) {
            weep_vim::CaretShape::Block => (CaretShape::Block, false),
            weep_vim::CaretShape::Bar => (CaretShape::Line, blink),
            weep_vim::CaretShape::Underline => (CaretShape::Underline, blink),
        })
    }

    /// Where the block carets stand in visual and select mode (inside the
    /// selection, on the char each covers); None elsewhere, the carets
    /// being the selections' heads.
    pub(super) fn vim_caret_offsets(&self, cx: &App) -> Option<Vec<usize>> {
        if !self.vim_active(cx) {
            return None;
        }
        if crate::helix::enabled(cx) {
            // Helix's cursor is the head's cell of each selection, in
            // normal mode too; before the first key as after it.
            let fresh = HelixView::new();
            let view = self.vim.as_ref().and_then(|s| s.helix.as_ref());
            let view = view.unwrap_or(&fresh);
            let buffer = &self.document.read(cx).buffer;
            return (view.mode() != weep_helix::Mode::Insert)
                .then(|| view.carets(buffer, &self.cursor));
        }
        let state = self.vim.as_ref()?;
        matches!(state.view.mode(), Mode::Visual(_) | Mode::Select(_))
            .then(|| state.view.carets(&self.cursor))
    }

    /// Helix mode's primary cursor outside insert mode: the char its block
    /// stands on, which is the one before the head of a forward selection
    /// (the status bar's position and the scroll follow it). The live
    /// cursor decides, which the app may have moved since the last key
    /// ([`HelixView::cursor`]).
    pub(super) fn helix_cursor(&self, cx: &App) -> Option<usize> {
        if !crate::helix::enabled(cx) || !self.vim_active(cx) {
            return None;
        }
        let fresh = HelixView::new();
        let view = self.vim.as_ref().and_then(|s| s.helix.as_ref());
        let view = view.unwrap_or(&fresh);
        (view.mode() != weep_helix::Mode::Insert)
            .then(|| view.cursor(&self.document.read(cx).buffer, &self.cursor))
    }

    /// Vim's visual block (or select block) mode: its selections, one a
    /// row, are drawn as one block.
    pub(super) fn vim_block(&self, cx: &App) -> bool {
        self.vim_active(cx)
            && self.vim.as_ref().is_some_and(|state| {
                state.helix.is_none()
                    && matches!(
                        state.view.mode(),
                        Mode::Visual(weep_vim::VisualKind::Block)
                            | Mode::Select(weep_vim::VisualKind::Block)
                    )
            })
    }

    /// The search highlight's matches in the rows in view (`hlsearch`) and
    /// the one incsearch or `:s///c` is on, as the find bar's boxes.
    pub(super) fn vim_boxes(&mut self, cx: &App) -> Vec<Range<usize>> {
        if !self.vim_active(cx) {
            return Vec::new();
        }
        let Some(state) = &self.vim else {
            return Vec::new();
        };
        if let Some(helix) = &state.helix {
            // A regex prompt's matches while it is typed.
            return helix.preview();
        }
        let preview = state.view.preview();
        let first = self.map.row_at(self.scroll_y.max(px(0.)));
        let last = self
            .map
            .row_at(self.scroll_y.max(px(0.)) + self.last_bounds.size.height);
        let rows = self.map.at(first).0..self.map.at(last).0 + 1;
        let buffer = &self.document.read(cx).buffer;
        let mut boxes = cx
            .try_global::<app::VimGlobal>()
            .map(|g| g.vim.highlights(buffer, rows))
            .unwrap_or_default();
        boxes.extend(preview);
        // A yank's flash, in the search highlight's colour.
        let len = buffer.len_chars();
        boxes.extend(
            state
                .flash
                .iter()
                .map(|r| r.start.min(len)..r.end.min(len))
                .filter(|r| !r.is_empty()),
        );
        boxes
    }

    /// Ctrl+E, Ctrl+Y, Ctrl+D and the other scrolls: `rows` display rows
    /// from where the view was before the key (the caret already where Vim
    /// puts it, so the caret's margins do not pull the view back).
    fn vim_scroll(&mut self, from: Pixels, rows: isize, cx: &App) {
        let max = self.max_scroll_y(cx);
        let lh = self.line_height();
        self.scroll_y = (from + lh * rows as f32).clamp(self.min_scroll_y(), max);
    }

    /// `zt`, `zz`, `zb`: the caret's row at the view's top, middle or bottom.
    fn vim_scroll_caret(&mut self, to: ScrollTo, cx: &App) {
        self.sync_map(cx);
        let lh = self.line_height();
        let point = self.cursor_position(cx);
        let top = self.map.top(self.map.display_row(point.row, point.column));
        let height = self.last_bounds.size.height;
        let y = match to {
            ScrollTo::Top => top - self.top_inset,
            ScrollTo::Center => top - (height - lh) / 2.,
            ScrollTo::Bottom => top + lh - height,
            // Helix's `zm`: sideways, the caret's column to the middle of
            // the text area (by cells: a tab or a wide char a cell each).
            ScrollTo::Middle => {
                if !self.options.soft_wrap {
                    let x = self.space_width() * point.column as f32;
                    self.scroll_x = (x - self.text_area().1 / 2.).max(px(0.));
                }
                return;
            }
        };
        let max = self.max_scroll_y(cx);
        self.scroll_y = y.clamp(self.min_scroll_y(), max);
    }

    /// `=`: the rows re-indented by their brackets (`crate::vim::reindent`),
    /// the caret on the first row's first non-blank.
    fn vim_reindent(&mut self, rows: Range<usize>, cx: &mut Context<Self>) {
        let edits = {
            let buffer = &self.document.read(cx).buffer;
            // The rows above that decide are near: a screenful back is enough.
            let from = rows.start.saturating_sub(200);
            let end = rows.end.min(buffer.line_count());
            let lines: Vec<String> = (from..end).map(|r| buffer.line(r)).collect();
            let refs: Vec<&str> = lines
                .iter()
                .map(|l| l.trim_end_matches(['\n', '\r']))
                .collect();
            let unit = buffer.indent.unit();
            app::reindent(&refs, rows.start - from..end - from, &unit)
                .into_iter()
                .map(|(i, indent)| {
                    let row = i + from;
                    let start = buffer.line_to_char(row);
                    let old = refs[i]
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .count();
                    (start..start + old, indent)
                })
                .collect::<Vec<_>>()
        };
        if edits.is_empty() {
            return;
        }
        let first = rows.start;
        self.edit(cx, |cur, buffer| {
            cur.replace_ranges_in_place(buffer, edits);
            let line = buffer.line(first);
            let blank = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let at = buffer.line_to_char(first) + blank;
            cur.set_cursor(buffer, at);
        });
    }
}

/// The caret's shape while the mouse button is held on the text (`held`): a
/// block becomes a bar, the place a drag's selection ends at being between
/// two chars, and is a block again once the button is let go (as the
/// JetBrains IDEs' vim mode shows it; the owner's request, 2026-12-21).
fn held_shape(shape: weep_vim::CaretShape, held: bool) -> weep_vim::CaretShape {
    match (shape, held) {
        (weep_vim::CaretShape::Block, true) => weep_vim::CaretShape::Bar,
        (shape, _) => shape,
    }
}

/// Helix mode's `gw`: each label's chars over the first of its word, a cell
/// each: the editor's face in bold, in the editor's background colour on the
/// key hints' link colour; the same on both skins' rows.
pub(super) fn paint_jump_labels(
    editor: &Entity<EditorView>,
    prepaint: &Prepaint,
    bounds: Bounds<Pixels>,
    text_x: Pixels,
    text_mask: ContentMask<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let labels = editor.read(cx).jump_labels(cx);
    if labels.is_empty() {
        return;
    }
    let theme = cx.global::<crate::theme::Theme>().clone();
    let mut options = editor.read(cx).options.clone();
    options.font_weight = 700.;
    let tm = prepaint.tm;
    let lh = px(tm.line_height);
    window.with_content_mask(Some(text_mask), |window| {
        for laid in &prepaint.rows {
            let y = bounds.origin.y + prepaint.map.top(laid.display) - prepaint.scroll_y;
            let row_text_x = text_x + px(laid.wrap_x);
            for (_, column, c) in labels
                .iter()
                .filter(|(row, column, _)| *row == laid.row && laid.cols.contains(column))
            {
                let at = column - laid.cols.start;
                let x = |col: usize| {
                    row_text_x
                        + laid
                            .shaped
                            .x_for_index(laid.line.display_byte_for_char(col))
                };
                let (x0, x1) = (x(at), x(at + 1).max(x(at) + prepaint.space_width));
                fill_cells(window, x0, x1, y, lh, theme.link);
                let glyph = shape_glyph(
                    &c.to_string(),
                    theme.island_background,
                    &theme,
                    tm.font_size,
                    &options,
                    window,
                );
                let _ = glyph.paint(point(x0, y), lh, TextAlign::Left, None, window, cx);
            }
        }
    });
}

#[cfg(test)]
mod held_tests {
    use super::held_shape;
    use weep_vim::CaretShape::{Bar, Block, Underline};

    #[test]
    fn a_block_caret_is_a_bar_while_the_mouse_drags() {
        assert!(matches!(held_shape(Block, true), Bar));
        assert!(matches!(held_shape(Block, false), Block));
        assert!(matches!(held_shape(Underline, true), Underline));
        assert!(matches!(held_shape(Bar, false), Bar));
    }
}
