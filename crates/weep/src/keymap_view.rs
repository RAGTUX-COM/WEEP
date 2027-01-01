//! The Keymap tab (`open-keymap`; the Keymap selector's "Edit Keymap..."),
//! in one of two styles by WEEP's `weep.keymap.style`, followed live.
//!
//! `table`, the default, is VS Code's Keyboard Shortcuts editor read for
//! its behaviour (none of its sizes or colours; the columns and the toggle
//! named as the user asked, the menu's rows in Fleet's words): the editor island's width holds the search field, with the Sort
//! by Precedence toggle and the keyboard button ("Search by Shortcut") in
//! it and the gear beside it, a header row naming the columns Command,
//! Keybinding, When and Source, and a row per [`Entry`]: each binding, each
//! removal entry (`-action`, muted, its chord struck through) and each
//! action with no binding. Command is the title with the id the keymap
//! spelt muted after it; Keybinding the chord's strokes in boxes; When the
//! entry's own `weep.when`, else the contexts the app's table hears the
//! action in, a list joined by commas, muted; Source "Default", the preset's title, "WEEP" or
//! "User". The field takes words, `@source:`, `@command:` and a quoted
//! chord (`rows.rs`, [`rows::Query`]); the toggle orders the rows by
//! precedence, the latest bound first (the one that wins among bindings
//! heard in the same context; a deeper context wins before it). The "⋮" or a right click opens
//! the row's menu (`workspace/settings_menu.rs`), whose Edit When...
//! edits the When cell in place: Enter writes it through
//! `weep_keymap::user::set_when` unless it does not parse (painted in the
//! danger colour then), empty clears it, Escape or leaving the field
//! cancels. Enter or a double click replaces the row's chord, its own
//! `weep.when` kept, or adds one (`shortcut_dialog.rs`).
//!
//! `fleet` is Fleet's tab as the probe saw it (`docs/fleet-probe.md`,
//! "Settings menu and Keymap"): a fixed column centred in the editor island
//! holding the "Search actions" field, with its keyboard button that makes
//! it record a shortcut and list the actions bound to it, the gear beside
//! it ("More Actions...": Restore All Defaults...), and a row per action
//! WEEP answers to, the bound ones first: its title on the left and its
//! chords on the right joined by "or". The selected and the hovered row
//! draw each chord in a box and show the "⋮" beside them, whose menu
//! replaces, adds, resets and removes the action's shortcuts in the user's
//! `keymap.json`; Enter or a double click replaces the first chord, or adds
//! one to an unbound action.
//!
//! While vim mode is on the table also lists what vim hears before the
//! keymap (`vim_rows.rs`): the vimrc's mappings (Source "Vim RC", their
//! keys a box each as the table writes keys, their modes in When), the
//! Ctrl chords vim takes in the editor and the lists' and fields' vim keys
//! (Source "Vim"), at the top and first by precedence; and a keymap
//! binding heard with an editor focused is marked by what vim takes of
//! it: muted with "Vim takes it" in front of its When when vim takes the
//! chord in every mode, "Vim in normal, visual mode" when in some, "Vim
//! first" when its key is one vim's normal mode uses.
//! Vim's rows are not edited here: their menu has Edit Vim RC File, Show
//! Same Shortcuts and, for a mapping that runs an action, Copy Action ID;
//! Enter or a double click on a mapping opens the vimrc. They follow vim
//! mode, `weep.vim.ctrlKeys`, `weep.vim.lists`, `weep.vim.fields` and the
//! vimrc live, rebuilt only when what they show changed ([`VimState`]).
//!
//! Helix mode's rows are the same with its own engine (`helix_rows.rs`):
//! its keymaps' bindings (Source "Helix", or "Helix config" for the
//! config's) with Helix's names as their ids, and the keymap's bindings it
//! takes marked "Helix takes it".
//!
//! Either way the keymap is bound again at once after an edit
//! (`keymap::reload`), and the tab follows what is bound. In the tui skin
//! both are drawn on character cells (`docs/tui-skin.md`, "Keymap"). The
//! rows and entries are `rows.rs`'s plain data.

mod helix_rows;
mod rows;
mod vim_rows;

use helix_rows::HelixState;
pub use rows::{title, Entry, Origin, Row};
use vim_rows::VimState;

use crate::actions::{PopupConfirm, PopupDown, PopupPageDown, PopupPageUp, PopupUp};
use crate::assets::icon;
use crate::input::{InputEvent, TextInput};
use crate::keymap::{presentable, Loaded};
use crate::scrollbar::scrollbar;
use crate::search_tool::frame;
use crate::settings::AppSettings;
use crate::skin::{Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, App, Context, Div, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, KeystrokeEvent, Pixels, Point, Render, ScrollStrategy,
    SharedString, Subscription, UniformListScrollHandle, Window,
};
use weep_keymap::Platform;

/// The least share of a Fleet-style row its title keeps beside the chords
/// (an estimate: a row with many chords pushed its title out).
const TITLE_SHARE: f32 = 0.35;

/// Between two unboxed chords: "or" with about the boxed form's gaps.
const CHORD_JOIN: &str = "  or  ";

/// The key context of the tab: its arrows, pages and Enter.
pub const CONTEXT: &str = "KeymapTool";

/// The tab's style, `weep.keymap.style`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// VS Code's table: a row per binding.
    Table,
    /// Fleet's list: a row per action.
    Fleet,
}

impl Style {
    pub fn current(cx: &App) -> Style {
        match cx
            .try_global::<AppSettings>()
            .map(|s| s.settings.weep_keymap_style())
        {
            Some("fleet") => Style::Fleet,
            _ => Style::Table,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeymapViewEvent {
    /// The "⋮" of the row of action `id` (or a right click on it), at `at`:
    /// the Fleet style's row.
    RowMenu {
        id: &'static str,
        at: crate::menu::Origin,
    },
    /// The same for a row of the table.
    EntryMenu {
        entry: Entry,
        at: crate::menu::Origin,
    },
    /// The gear's "More Actions..." menu, at `at`.
    MoreActions { at: Point<Pixels> },
    /// Enter or a double click: the shortcut dialog for `id`, written to
    /// the file as `action` (the spelling the row's entry used), replacing
    /// `replace` or adding one, under `when` (the entry's `weep.when`).
    Edit {
        id: &'static str,
        action: String,
        replace: Option<String>,
        when: Option<String>,
    },
    /// The When cell's edit committed: `entry` heard under `when` (none:
    /// where the app's table binds it).
    SetWhen { entry: Entry, when: Option<String> },
    /// Enter or a double click on a vimrc mapping's row: the vimrc opened
    /// (`weep/vim/edit-rc`).
    EditVimRc,
    /// The same on a row of Helix's config: `weep/helix/edit-config`.
    EditHelixConfig,
}

/// The When cell being edited in place.
struct WhenEdit {
    entry: Entry,
    input: Entity<TextInput>,
    _subscriptions: [Subscription; 2],
}

pub struct KeymapView {
    style: Style,
    /// The Fleet style's rows, and the shortcut dialog's conflicts.
    rows: Vec<Row>,
    /// The table's rows.
    entries: Vec<Entry>,
    /// The rows the query leaves, by index into `rows` or `entries` by the
    /// style.
    shown: Vec<usize>,
    /// The selected one among `shown`, and the one under the pointer.
    selected: usize,
    hovered: Option<usize>,
    search: Entity<TextInput>,
    /// The field records a shortcut instead of taking text (the keyboard
    /// button), and the shortcut it recorded last, in gpui's spelling.
    recording: bool,
    recorded: Option<String>,
    intercept: Option<Subscription>,
    /// The table's Sort by Precedence.
    by_precedence: bool,
    anchor: crate::list::Anchor,
    row_height: f32,
    when_edit: Option<WhenEdit>,
    scroll: UniformListScrollHandle,
    /// What of vim mode the entries show, to rebuild them only when it
    /// changed.
    vim: VimState,
    helix: HelixState,
    _loaded: Subscription,
    _settings: Subscription,
    _vim: Subscription,
    _helix: Subscription,
}

impl EventEmitter<KeymapViewEvent> for KeymapView {}

impl Focusable for KeymapView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

/// The keymap bound now.
fn current_keymap(cx: &App) -> weep_keymap::Keymap {
    cx.try_global::<Loaded>()
        .map(|l| l.keymap.clone())
        .unwrap_or_default()
}

/// The rows from the keymap bound now.
pub fn current_rows(cx: &App) -> Vec<Row> {
    rows::rows(
        crate::keymap::ACTION_IDS,
        crate::keymap::aliases_of,
        &current_keymap(cx),
        Platform::current(),
    )
}

/// What of vim mode the table shows now: nothing while it is off.
fn vim_state(cx: &App) -> VimState {
    if !crate::vim::enabled(cx) {
        return VimState::default();
    }
    VimState {
        on: true,
        chords: crate::vim::ctrl_chords(cx),
        lists: crate::vim::lists(cx),
        fields: crate::vim::fields(cx),
        mappings: cx
            .try_global::<crate::vim::VimGlobal>()
            .map(|g| g.vim.mappings())
            .unwrap_or_default(),
    }
}

/// What of Helix mode the table shows now: nothing while it is off.
fn helix_state(cx: &App) -> HelixState {
    if !crate::helix::enabled(cx) {
        return HelixState::default();
    }
    HelixState {
        on: true,
        chords: crate::helix::ctrl_chords(cx),
        lists: crate::vim::lists(cx),
        bindings: match cx.try_global::<crate::helix::HelixGlobal>() {
            Some(g) => g.helix.listed(),
            None => weep_helix::Helix::new().listed(),
        },
    }
}

/// The table's entries from the keymap bound now and `vim` or `helix`
/// (one modal mode at a time): the mode's rows first, the keymap's it
/// hears first marked.
fn entries_with(vim: &VimState, helix: &HelixState, cx: &App) -> Vec<Entry> {
    let platform = Platform::current();
    let mut keymap = rows::entries(
        crate::keymap::ACTION_IDS,
        crate::keymap::aliases_of,
        crate::keymap::contexts_of,
        &current_keymap(cx),
        platform,
    );
    if helix.on {
        helix_rows::mark_overrides(&mut keymap, helix, platform);
        let mut out = helix_rows::entries(helix, platform);
        out.extend(keymap);
        return out;
    }
    if !vim.on {
        return keymap;
    }
    // The modes vim takes each chord in, the engine asked once a rebuild.
    let taken = vim.taken();
    vim_rows::mark_overrides(&mut keymap, &taken, platform);
    let mut out = vim_rows::vim_entries(vim, &taken, title, platform);
    out.extend(keymap);
    out
}

/// The preset's title for the Source cell.
fn preset_title(cx: &App) -> String {
    cx.try_global::<Loaded>()
        .map(|l| crate::keymap::preset_title(&l.preset))
        .unwrap_or_else(|| "Preset".into())
}

/// Keys that only modify another: no shortcut on their own.
fn is_modifier(key: &str) -> bool {
    matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "function" | "fn" | "capslock"
    )
}

/// Whether two entries are the same binding, for keeping the selection
/// and the When edit across a reload.
fn same_entry(a: &Entry, b: &Entry) -> bool {
    a.id == b.id
        && a.spelt == b.spelt
        && a.chord == b.chord
        && a.when == b.when
        && a.removed == b.removed
        && a.title == b.title
        && a.vim == b.vim
}

impl KeymapView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new("Search actions", cx);
            // The view draws the tui skin's `›` itself.
            input.tui_prompt = false;
            input
        });
        cx.subscribe(&search, Self::on_input).detach();
        // The keymap bound again (an edit here, the selector, the file):
        // the rows follow, the selected row kept.
        let loaded = cx.observe_global::<Loaded>(|this, cx| this.reload(cx));
        let settings = cx.observe_global::<AppSettings>(|this, cx| {
            let style = Style::current(cx);
            if style != this.style {
                this.style = style;
                this.when_edit = None;
                this.filter_from_start(cx);
            }
            // Vim mode turned on or off, its chords, lists or fields.
            this.follow_vim(cx);
        });
        // The engine's global changes with every key vim takes: the rows
        // are built again only when the vimrc's mappings changed.
        let vim = cx.observe_global::<crate::vim::VimGlobal>(|this, cx| this.follow_vim(cx));
        let style = Style::current(cx);
        let helix = cx.observe_global::<crate::helix::HelixGlobal>(|this, cx| this.follow_vim(cx));
        let vim_now = vim_state(cx);
        let helix_now = helix_state(cx);
        let mut view = KeymapView {
            style,
            rows: current_rows(cx),
            entries: entries_with(&vim_now, &helix_now, cx),
            shown: Vec::new(),
            selected: 0,
            hovered: None,
            search,
            recording: false,
            recorded: None,
            intercept: None,
            by_precedence: false,
            anchor: Default::default(),
            row_height: 0.,
            when_edit: None,
            scroll: UniformListScrollHandle::new(),
            vim: vim_now,
            helix: helix_now,
            _loaded: loaded,
            _settings: settings,
            _vim: vim,
            _helix: helix,
        };
        view.refilter(cx);
        view
    }

    /// The entries built again when what they show of vim mode or Helix
    /// mode changed.
    fn follow_vim(&mut self, cx: &mut Context<Self>) {
        let (now, helix) = (vim_state(cx), helix_state(cx));
        if now != self.vim || helix != self.helix {
            self.vim = now;
            self.helix = helix;
            self.reload(cx);
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let id = self.selected_row().map(|r| r.id);
        let entry = self.selected_entry().cloned();
        self.rows = current_rows(cx);
        self.entries = entries_with(&self.vim, &self.helix, cx);
        self.when_edit = None;
        self.refilter(cx);
        let ix = match self.style {
            Style::Fleet => {
                id.and_then(|id| self.shown.iter().position(|&i| self.rows[i].id == id))
            }
            // The entry itself, else (an edit changed its chord or its
            // condition) the action's first row.
            Style::Table => entry.and_then(|e| {
                self.shown
                    .iter()
                    .position(|&i| same_entry(&self.entries[i], &e))
                    .or_else(|| self.shown.iter().position(|&i| self.entries[i].id == e.id))
            }),
        };
        if let Some(ix) = ix.filter(|&ix| ix != self.selected) {
            self.selected = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    pub fn selected_row(&self) -> Option<&Row> {
        match self.style {
            Style::Fleet => self.shown.get(self.selected).map(|&i| &self.rows[i]),
            Style::Table => None,
        }
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        match self.style {
            Style::Table => self.shown.get(self.selected).map(|&i| &self.entries[i]),
            Style::Fleet => None,
        }
    }

    /// The row of action `id`, as bound now.
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// Every row, for the shortcut dialog's conflicts.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The Ctrl chords vim takes in the editor while it is on, as rows for
    /// the shortcut dialog's conflicts ("Vim | Half Page Down (taken by
    /// vim in the editor)"); none while it is off.
    pub fn vim_conflict_rows(&self) -> Vec<Row> {
        if self.helix.on {
            return helix_rows::conflict_rows(&self.helix);
        }
        if !self.vim.on {
            return Vec::new();
        }
        vim_rows::conflict_rows(&self.entries, &self.vim.taken())
    }

    fn on_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed if !self.recording => {
                self.recorded = None;
                self.filter_from_start(cx);
            }
            InputEvent::Submit { .. } => self.edit_selected(cx),
            _ => {}
        }
    }

    fn filter_from_start(&mut self, cx: &mut Context<Self>) {
        self.selected = 0;
        self.refilter(cx);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let platform = Platform::current();
        match self.style {
            Style::Fleet => {
                let found: Vec<&Row> = match (&self.recorded, self.recording) {
                    (Some(keystroke), _) => rows::bound_to(&self.rows, keystroke, platform),
                    (None, true) => self.rows.iter().collect(),
                    _ => rows::filter(&self.rows, self.search.read(cx).text()),
                };
                let ids: Vec<&str> = found.iter().map(|r| r.id).collect();
                self.shown = self
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| ids.contains(&r.id))
                    .map(|(i, _)| i)
                    .collect();
            }
            Style::Table => {
                self.shown = match (&self.recorded, self.recording) {
                    (Some(keystroke), _) => {
                        rows::entries_bound_to(&self.entries, keystroke, platform)
                    }
                    (None, true) => (0..self.entries.len()).collect(),
                    _ => rows::filter_entries(&self.entries, self.search.read(cx).text(), platform),
                };
                if self.by_precedence {
                    rows::by_precedence(&self.entries, &mut self.shown);
                }
            }
        }
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        self.hovered = None;
        cx.notify();
    }

    /// The keyboard button: the field records the shortcut pressed while
    /// it has the focus ("Search shortcuts"), each one replacing the last,
    /// and the rows are those bound to it; again, back to the text.
    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recorded = None;
        self.set_recording(!self.recording, cx);
        self.search.update(cx, |s, cx| s.set_text("", cx));
        let handle = self.search.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.filter_from_start(cx);
    }

    fn set_recording(&mut self, on: bool, cx: &mut Context<Self>) {
        self.recording = on;
        self.intercept = self.recording.then(|| {
            let this = cx.weak_entity();
            let field = self.search.read(cx).focus_handle(cx);
            cx.intercept_keystrokes(
                move |event: &KeystrokeEvent, window: &mut Window, cx: &mut App| {
                    if !field.is_focused(window) || is_modifier(&event.keystroke.key) {
                        return;
                    }
                    let keystroke = event.keystroke.unparse(os());
                    cx.stop_propagation();
                    let _ = this.update(cx, |view, cx| view.record(keystroke, cx));
                },
            )
        });
        let placeholder = if self.recording {
            "Search shortcuts"
        } else {
            "Search actions"
        };
        self.search
            .update(cx, |s, cx| s.set_placeholder(placeholder, cx));
    }

    fn record(&mut self, keystroke: String, cx: &mut Context<Self>) {
        if keystroke == "escape" {
            self.set_recording(false, cx);
            cx.notify();
            return;
        }
        let chord = weep_keymap::chord_from_gpui(&keystroke, Platform::current());
        self.search
            .update(cx, |s, cx| s.set_text(&presentable(&chord), cx));
        self.recorded = Some(keystroke);
        self.filter_from_start(cx);
    }

    /// The table's Sort by Precedence, on or off.
    fn toggle_precedence(&mut self, cx: &mut Context<Self>) {
        self.by_precedence = !self.by_precedence;
        let entry = self.selected_entry().cloned();
        self.refilter(cx);
        if let Some(ix) = entry.and_then(|e| {
            self.shown
                .iter()
                .position(|&i| same_entry(&self.entries[i], &e))
        }) {
            self.selected = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }

    /// "Show Same Shortcuts": the field searches for `chord` in quotes,
    /// as text (a recording field goes back to text).
    pub fn show_same(&mut self, chord: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_quoted(&presentable(chord), window, cx);
    }

    /// "Show Same Shortcuts" on a vim row with keys of its own: the field
    /// searches for them in Vim's notation.
    pub fn show_same_keys(&mut self, keys: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_quoted(keys, window, cx);
    }

    fn search_quoted(&mut self, shown: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording {
            self.set_recording(false, cx);
        }
        self.recorded = None;
        let text = format!("\"{shown}\"");
        self.search.update(cx, |s, cx| s.set_text_at_end(&text, cx));
        let handle = self.search.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.filter_from_start(cx);
    }

    /// "Edit When...": the When cell of `entry` becomes a field
    /// holding its `weep.when` (empty for none, the table's contexts as
    /// the placeholder), focused.
    pub fn edit_when(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        // Vim's rows are not the keymap's to condition.
        if entry.is_vim() {
            return;
        }
        if let Some(ix) = self
            .shown
            .iter()
            .position(|&i| same_entry(&self.entries[i], entry))
        {
            self.selected = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        let placeholder = crate::keymap::contexts_text(&entry.contexts);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_text_at_end(entry.when.as_deref().unwrap_or_default(), cx);
            input
        });
        let handle = input.read(cx).focus_handle(cx);
        let events = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Changed => {
                    let text = input.read(cx).text().to_string();
                    let color = (!when_ok(&text)).then(|| cx.global::<Theme>().text_dangerous);
                    input.update(cx, |i, cx| i.set_color(color, cx));
                }
                InputEvent::Submit { .. } => this.commit_when(window, cx),
                InputEvent::Cancel => {
                    if this.when_edit.take().is_some() {
                        this.focus_search(window, cx);
                    }
                }
                InputEvent::Tab { .. } => {}
            },
        );
        // Leaving the field (a click elsewhere) cancels.
        let blur = cx.on_blur(&handle, window, |this, _, cx| {
            if this.when_edit.take().is_some() {
                cx.notify();
            }
        });
        self.when_edit = Some(WhenEdit {
            entry: entry.clone(),
            input,
            _subscriptions: [events, blur],
        });
        handle.focus(window, cx);
        cx.notify();
    }

    /// Enter in the When field: an expression that parses (or none) is
    /// handed on to be written; one that does not stays in the field.
    fn commit_when(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.when_edit else { return };
        let text = edit.input.read(cx).text().trim().to_string();
        if !when_ok(&text) {
            return;
        }
        let entry = edit.entry.clone();
        // Compared as the file keeps it: white space made one space.
        let when = weep_keymap::normalize_when(&text);
        // The field and its blur listener go before the focus moves.
        self.when_edit = None;
        self.focus_search(window, cx);
        if when != entry.when {
            cx.emit(KeymapViewEvent::SetWhen { entry, when });
        }
    }

    /// The focus back on the search field (its Enter and arrows the
    /// table's again).
    fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.search.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        cx.notify();
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        // The When field has the arrows: the row it edits stays selected.
        if self.when_edit.is_some() {
            return;
        }
        let len = self.shown.len() as isize;
        if len > 0 {
            self.selected = (self.selected as isize + delta).clamp(0, len - 1) as usize;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn up(&mut self, _: &PopupUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn down(&mut self, _: &PopupDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn page_rows(&self, cx: &App) -> isize {
        crate::list::uniform_page(&self.scroll, self.row_height, cx) as isize
    }

    fn keep_place(&mut self, pitch: f32) {
        let old = std::mem::replace(&mut self.row_height, pitch);
        let state = self.scroll.0.borrow();
        if state.deferred_scroll_to_item.is_some()
            || self.shown.is_empty()
            || old <= 0.
            || (old - pitch).abs() < 0.5
        {
            return;
        }
        let top = -f32::from(state.base_handle.offset().y);
        let height = f32::from(state.base_handle.bounds().size.height);
        drop(state);
        let selected = self.selected as f32 * old;
        if selected + old > top && selected < top + height {
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        } else {
            self.scroll
                .scroll_to_item((top / old) as usize, ScrollStrategy::Top);
        }
    }

    fn page_up(&mut self, _: &PopupPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-self.page_rows(cx), cx);
    }

    fn page_down(&mut self, _: &PopupPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.step(self.page_rows(cx), cx);
    }

    fn confirm(&mut self, _: &PopupConfirm, _: &mut Window, cx: &mut Context<Self>) {
        self.edit_selected(cx);
    }

    /// Enter or a double click: replace the row's chord (the Fleet style's
    /// first), or add one.
    /// The binding behind chord `chord` of a Fleet-style row of `id`: the
    /// spelling its keymap entry used and its `weep.when` (the first such
    /// binding), so an edit there changes that entry; the id and no
    /// condition when there is none.
    pub fn binding_of(&self, id: &str, chord: &str) -> (String, Option<String>) {
        self.entries
            .iter()
            .find(|e| e.id == id && !e.removed && e.chord.as_deref() == Some(chord))
            .map(|e| (e.spelt.clone(), e.when.clone()))
            .unwrap_or_else(|| (id.to_string(), None))
    }

    fn edit_selected(&mut self, cx: &mut Context<Self>) {
        let event = match self.style {
            Style::Fleet => self.selected_row().map(|row| {
                let replace = row.chords.first().cloned();
                let (action, when) = match &replace {
                    Some(chord) => self.binding_of(row.id, chord),
                    None => (row.id.to_string(), None),
                };
                KeymapViewEvent::Edit {
                    id: row.id,
                    action,
                    replace,
                    when,
                }
            }),
            // A vimrc mapping opens the vimrc; vim's other rows nothing.
            Style::Table => self.selected_entry().and_then(|e| match e.origin {
                Some(Origin::VimRc) => Some(KeymapViewEvent::EditVimRc),
                Some(Origin::HelixConfig) => Some(KeymapViewEvent::EditHelixConfig),
                Some(Origin::Vim | Origin::Helix) => None,
                _ => Some(KeymapViewEvent::Edit {
                    id: e.id,
                    action: e.spelt.trim_start_matches('-').to_string(),
                    replace: e.chord.clone().filter(|_| !e.removed),
                    when: e.when.clone(),
                }),
            }),
        };
        if let Some(event) = event {
            cx.emit(event);
        }
    }

    pub fn select_binding(
        &mut self,
        action: &str,
        chord: &str,
        when: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.style != Style::Table {
            return;
        }
        if let Some(ix) = self.shown.iter().position(|&i| {
            let entry = &self.entries[i];
            entry.spelt == action
                && entry.when.as_deref() == when
                && entry.chord.as_deref() == Some(chord)
        }) {
            self.select(ix, cx);
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != ix {
            self.selected = ix;
            cx.notify();
        }
    }

    fn hover(&mut self, ix: Option<usize>, cx: &mut Context<Self>) {
        if self.hovered != ix {
            self.hovered = ix;
            cx.notify();
        }
    }

    fn selected_menu(
        &mut self,
        _: &crate::actions::ShowContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.when_edit.is_some() || self.shown.is_empty() {
            cx.propagate();
            return;
        }
        self.row_menu(self.selected, self.anchor.menu(window.mouse_position()), cx);
    }

    fn row_menu(&mut self, ix: usize, at: impl Into<crate::menu::Origin>, cx: &mut Context<Self>) {
        let at = at.into();
        self.select(ix, cx);
        let event = match self.style {
            Style::Fleet => self
                .selected_row()
                .map(|r| KeymapViewEvent::RowMenu { id: r.id, at }),
            Style::Table => self.selected_entry().map(|e| KeymapViewEvent::EntryMenu {
                entry: e.clone(),
                at,
            }),
        };
        if let Some(event) = event {
            cx.emit(event);
        }
    }

    /// A row's chords: Fleet's spelling joined by "or", each in a box of
    /// the editor's background on a selected or hovered row. They take what
    /// the title leaves: unboxed, one line ending in an ellipsis when cut;
    /// boxed, the boxes clipped at the row's end.
    fn chords(chords: &[String], boxed: bool, theme: &Theme, m: &Metrics) -> AnyElement {
        if !boxed {
            let text = chords
                .iter()
                .map(|c| presentable(c))
                .collect::<Vec<_>>()
                .join(CHORD_JOIN);
            return div()
                .min_w_0()
                .overflow_hidden()
                .child(crate::label::fitted(SharedString::from(text)))
                .into_any_element();
        }
        let mut out = div()
            .flex()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(m.keymap_chord_gap));
        for (i, chord) in chords.iter().enumerate() {
            if i > 0 {
                out = out.child(div().flex_shrink_0().child("or"));
            }
            out = out.child(
                div()
                    .flex_shrink_0()
                    .h(px(m.keymap_chord_height))
                    .flex()
                    .items_center()
                    .px(px(m.keymap_chord_pad_x))
                    .rounded(px(m.keymap_chord_radius))
                    .bg(theme.island_background)
                    .child(SharedString::from(presentable(chord))),
            );
        }
        out.into_any_element()
    }

    /// The table's Keybinding cell: each stroke of `chord` in a box, the
    /// Fleet style's chord box with a line round it so it shows on an
    /// unlit row too (filled with the editor's background on a lit one);
    /// struck through for a removal entry.
    fn strokes(chord: &str, lit: bool, removed: bool, theme: &Theme, m: &Metrics) -> Div {
        let strokes: Vec<String> = chord.split_whitespace().map(presentable).collect();
        Self::boxes(&strokes, lit, removed, theme, m)
    }

    /// Boxes of `shown` texts, as [`Self::strokes`] draws a chord's (a
    /// vim row's keys in Vim's notation, never read as Fleet chords).
    fn boxes(shown: &[String], lit: bool, removed: bool, theme: &Theme, m: &Metrics) -> Div {
        let mut out = div()
            .flex()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .gap(px(m.keymap_chord_gap / 2.));
        for stroke in shown {
            out = out.child(
                // A box narrower than its chord keeps its frame and ends
                // the chord in "…".
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .h(px(m.keymap_chord_height))
                    .flex()
                    .items_center()
                    .px(px(m.keymap_chord_pad_x))
                    .rounded(px(m.keymap_chord_radius))
                    .border_1()
                    .border_color(theme.border)
                    .when(lit, |d| d.bg(theme.island_background))
                    .when(removed, |d| d.line_through())
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .child(crate::label::fitted(SharedString::from(stroke.clone()))),
                    ),
            );
        }
        out
    }

    fn render_rows(&self, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let theme = theme.clone();
        let m = *m;
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let (row_h, wash_h, side, pad_l, pad_r) = if tui {
            (cell.h, cell.h, cell.w * 3., cell.w, cell.w)
        } else {
            (
                m.keymap_row_height,
                m.keymap_row_wash,
                m.keymap_side_width,
                m.keymap_row_pad_x,
                m.keymap_row_pad_right,
            )
        };
        uniform_list("keymap-rows", self.shown.len(), move |range, _, cx| {
            let this = entity.read(cx);
            range
                .map(|ix| {
                    let row = &this.rows[this.shown[ix]];
                    let selected = ix == this.selected;
                    let lit = selected || this.hovered == Some(ix);
                    let wash = this
                        .wash(ix, &entity, wash_h, &theme, &m, tui)
                        .pl(px(pad_l))
                        .pr(px(pad_r))
                        .gap(px(m.keymap_chord_gap * 2.))
                        // The title keeps at least this share of the
                        // row however many chords there are.
                        .child(
                            div()
                                .flex_1()
                                .min_w(gpui::relative(TITLE_SHARE))
                                .overflow_hidden()
                                .child(crate::label::fitted(SharedString::from(row.title.clone()))),
                        )
                        .child(Self::chords(&row.chords, lit && !tui, &theme, &m));
                    this.line(ix, &entity, row_h, side, lit, wash, &theme, &m, cell, tui)
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .into_any_element()
    }

    /// The table's rows: Command, Keybinding, When and Source cells, the
    /// When cell the field while it is edited.
    fn render_entries(
        &mut self,
        cols: Columns,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let entity = cx.entity();
        let theme = theme.clone();
        let m = *m;
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let preset = preset_title(cx);
        let (row_h, wash_h) = if tui {
            (cell.h, cell.h)
        } else {
            let extra = if cols.stacked { m.keymap_row_wash } else { 0. };
            (m.keymap_row_height + extra, m.keymap_row_wash + extra)
        };
        self.keep_place(row_h);
        uniform_list("keymap-entries", self.shown.len(), move |range, _, cx| {
            let this = entity.read(cx);
            range
                .map(|ix| {
                    let e = &this.entries[this.shown[ix]];
                    let selected = ix == this.selected;
                    let lit = selected || this.hovered == Some(ix);
                    let muted = if tui {
                        theme.text_tertiary
                    } else {
                        theme.text_secondary
                    };
                    let editing = this.when_edit.as_ref().filter(|w| same_entry(&w.entry, e));
                    // A binding vim takes in the editor is muted as a
                    // removal is.
                    let taken = e.hears.is_some_and(|h| h.always());
                    let vim_keys = e.vim.as_ref().map(|v| v.keys.as_slice()).unwrap_or(&[]);
                    let keys = match &e.chord {
                        // A vim row's own keys: Vim's notation, a box each
                        // (on cells, a space between them).
                        None if !vim_keys.is_empty() && tui => div()
                            .min_w_0()
                            .overflow_hidden()
                            .child(crate::label::fitted(SharedString::from(vim_keys.join(" "))))
                            .into_any_element(),
                        None if !vim_keys.is_empty() => {
                            Self::boxes(vim_keys, lit, false, &theme, &m).into_any_element()
                        }
                        Some(chord) if tui => div()
                            .min_w_0()
                            .overflow_hidden()
                            .when(e.removed, |d| d.line_through())
                            .child(crate::label::fitted(SharedString::from(presentable(chord))))
                            .into_any_element(),
                        Some(chord) => {
                            Self::strokes(chord, lit, e.removed, &theme, &m).into_any_element()
                        }
                        None => div().into_any_element(),
                    };
                    let when = match editing {
                        Some(edit) => div()
                            .w_full()
                            .h(px(if tui {
                                cell.h
                            } else {
                                m.keymap_when_field_height
                            }))
                            .flex()
                            .items_center()
                            .when(!tui, |d| {
                                d.px(px(m.keymap_chord_pad_x))
                                    .rounded(px(m.input_radius))
                                    .bg(theme.input_bg)
                                    .border_1()
                                    .border_color(theme.input_focus_border)
                            })
                            .text_color(theme.input_text)
                            .child(edit.input.clone())
                            .into_any_element(),
                        // Where it is heard first, kept whole as far as
                        // the cell allows; what vim does with it after the
                        // dot, the part that gives way to an ellipsis.
                        None => div()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            // The same gap either side of the note's dot.
                            .gap(px(if tui { cell.w } else { m.keymap_id_gap / 2. }))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w_full()
                                    .overflow_hidden()
                                    .when(e.when.is_none(), |d| d.text_color(muted))
                                    .child(crate::label::fitted(SharedString::from(e.when_text()))),
                            )
                            .when_some(e.note(), |d, note| {
                                d.child(div().flex_shrink_0().text_color(muted).child("·"))
                                    .child(
                                        div().min_w_0().overflow_hidden().text_color(muted).child(
                                            crate::label::fitted(SharedString::from(note))
                                                .vanishing(),
                                        ),
                                    )
                            })
                            .into_any_element(),
                    };
                    let command = div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .gap(px(if tui { cell.w } else { m.keymap_id_gap }))
                        .child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .child(crate::label::fitted(SharedString::from(e.title.clone()))),
                        )
                        .when(!cols.stacked, |d| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(muted)
                                    .child(
                                        crate::label::fitted(SharedString::from(e.spelt.clone()))
                                            .vanishing(),
                                    ),
                            )
                        });
                    let source = rows::source_text(e.origin, &preset);
                    let wash = this
                        .wash(ix, &entity, wash_h, &theme, &m, tui)
                        .when(cols.stacked && editing.is_none(), |d| {
                            let detail = e.chord.as_deref().map_or_else(
                                || e.spelt.clone(),
                                |c| format!("{} · {}", e.spelt, presentable(c)),
                            );
                            d.tooltip(crate::tooltip::Tooltip::with_detail(
                                e.title.clone(),
                                detail,
                            ))
                        })
                        .when(e.removed || taken, |d| d.text_color(muted))
                        .child(
                            cols.row(
                                command.into_any_element(),
                                keys,
                                Some((
                                    when,
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .when(cols.stacked, |d| d.text_color(muted))
                                        .child(crate::label::fitted(SharedString::from(source)))
                                        .into_any_element(),
                                )),
                            ),
                        );
                    this.line(
                        ix, &entity, row_h, cols.side, lit, wash, &theme, &m, cell, tui,
                    )
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .into_any_element()
    }

    /// A row's wash: selection, hover, the presses and the double click.
    fn wash(
        &self,
        ix: usize,
        entity: &Entity<Self>,
        wash_h: f32,
        theme: &Theme,
        m: &Metrics,
        tui: bool,
    ) -> gpui::Stateful<Div> {
        let selected = ix == self.selected;
        let lit = selected || self.hovered == Some(ix);
        let (press, menu, dbl) = (entity.clone(), entity.clone(), entity.clone());
        div()
            .id(ElementId::NamedInteger("keymap-row".into(), ix as u64))
            .flex_1()
            .min_w_0()
            .h(px(wash_h))
            .flex()
            .items_center()
            .when(!tui, |d| d.rounded(px(m.popup_row_radius)))
            .whitespace_nowrap()
            .overflow_hidden()
            .text_color(if selected {
                theme.list_text_focused
            } else {
                theme.text_primary
            })
            .when(selected, |d| d.bg(theme.list_bg_focused))
            .when(!selected && lit, |d| d.bg(theme.list_bg_hovered))
            .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                press.update(cx, |this, cx| this.select(ix, cx))
            })
            .on_mouse_down(gpui::MouseButton::Right, move |e, _, cx| {
                let at = e.position;
                menu.update(cx, |this, cx| this.row_menu(ix, at, cx))
            })
            .on_click(move |e, _, cx| {
                // A double click in the When field selects its word.
                if e.click_count() == 2 {
                    dbl.update(cx, |this, cx| {
                        if this.when_edit.is_none() {
                            this.edit_selected(cx)
                        }
                    })
                }
            })
    }

    /// A whole line of the list: the wash, then the column of the "⋮"
    /// shown on a lit row.
    #[allow(clippy::too_many_arguments)]
    fn line(
        &self,
        ix: usize,
        entity: &Entity<Self>,
        row_h: f32,
        side: f32,
        lit: bool,
        wash: impl IntoElement,
        theme: &Theme,
        m: &Metrics,
        cell: Cell,
        tui: bool,
    ) -> AnyElement {
        let (hover, more) = (entity.clone(), entity.clone());
        let more_button = div()
            .id(ElementId::NamedInteger("keymap-more".into(), ix as u64))
            .size(px(if tui { cell.h } else { m.keymap_button }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.list_bg_hovered))
            .on_click(move |e, _, cx| {
                let at = e.position();
                more.update(cx, |this, cx| this.row_menu(ix, at, cx))
            })
            .child(if tui {
                div().child("⋮").into_any_element()
            } else {
                icon(
                    "expui/general/moreVertical",
                    m.icon_size,
                    theme.icon_primary,
                )
                .into_any_element()
            });
        div()
            .id(ElementId::NamedInteger("keymap-line".into(), ix as u64))
            .when(ix == self.selected, |d| {
                d.relative().child(self.anchor.child())
            })
            .w_full()
            .h(px(row_h))
            .flex()
            .items_center()
            .on_hover(move |on, _, cx| {
                let on = *on;
                hover.update(cx, |this, cx| {
                    if on {
                        this.hover(Some(ix), cx)
                    } else if this.hovered == Some(ix) {
                        this.hover(None, cx)
                    }
                })
            })
            .child(wash)
            .child(
                div()
                    .w(px(side))
                    .h_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(lit, |d| d.child(more_button)),
            )
            .into_any_element()
    }

    /// The search field: the lens (Fleet) or `›` (tui), the text, the
    /// table's Sort by Precedence toggle, the keyboard button.
    fn field(&self, window: &Window, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> Div {
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let focused = self.search.read(cx).is_focused(window);
        let record = cx.entity();
        let sort = cx.entity();
        let field = if tui {
            div()
                .h(px(cell.h))
                .flex()
                .flex_1()
                .items_center()
                .gap(px(cell.w))
                .child(div().text_color(theme.text_secondary).child("›"))
                .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
        } else {
            frame(focused, window, theme, m)
                .h(px(m.keymap_field_height))
                .pl(px(m.settings_control_pad_x))
                .pr(px(m.keymap_field_pad_right))
                .gap(px(m.popup_row_icon_gap))
                // No action found: the ring turns red (the probe).
                .when(focused && self.shown.is_empty(), |d| {
                    d.border_color(theme.text_dangerous)
                })
                .child(icon(
                    "expui/general/search",
                    m.icon_size,
                    theme.icon_secondary,
                ))
                .child(div().flex_1().min_w_0().h_full().child(self.search.clone()))
        };
        let on = self.by_precedence;
        let sort_button = (self.style == Style::Table).then(|| {
            let button = if tui {
                div()
                    .id("keymap-sort")
                    .flex_shrink_0()
                    .w(px(cell.w))
                    .h(px(cell.h))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(on, |d| {
                        d.bg(theme.list_bg_focused)
                            .text_color(theme.list_text_focused)
                    })
                    .when(!on, |d| d.text_color(theme.text_secondary))
                    .child("↓")
            } else {
                crate::search_tool::toggle_button(
                    "keymap-sort",
                    "weep/sort-precedence",
                    on,
                    theme,
                    m,
                )
            };
            button
                .tooltip(crate::tooltip::Tooltip::text("Sort by Precedence"))
                .on_click(move |_, _, cx| sort.update(cx, |this, cx| this.toggle_precedence(cx)))
        });
        field.children(sort_button).child(
            div()
                .id("keymap-record")
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .rounded(px(m.popup_row_radius))
                .when(self.recording, |d| d.bg(theme.list_bg_focused))
                .hover(|s| s.bg(theme.list_bg_hovered))
                .tooltip(crate::tooltip::Tooltip::text(if self.recording {
                    "Stop recording (Esc)"
                } else {
                    "Search by Shortcut"
                }))
                .on_click(move |_, window, cx| {
                    record.update(cx, |this, cx| this.toggle_recording(window, cx))
                })
                .child(if tui {
                    div()
                        .text_color(if self.recording {
                            theme.text_primary
                        } else {
                            theme.text_secondary
                        })
                        .child("⌨")
                        .into_any_element()
                } else {
                    icon("weep/keyboard", m.icon_size, theme.icon_primary).into_any_element()
                }),
        )
    }

    /// The gear: "More Actions...".
    fn gear(&self, theme: &Theme, m: &Metrics, cx: &Context<Self>) -> impl IntoElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let gear = cx.entity();
        div()
            .id("keymap-gear")
            .size(px(if tui { cell.h } else { m.keymap_button }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .hover(|s| s.bg(theme.list_bg_hovered))
            .tooltip(crate::tooltip::Tooltip::text("More Actions..."))
            .on_click(move |e, _, cx| {
                let at = e.position();
                gear.update(cx, |_, cx| cx.emit(KeymapViewEvent::MoreActions { at }))
            })
            .child(if tui {
                div()
                    .text_color(theme.text_secondary)
                    .child("≡")
                    .into_any_element()
            } else {
                icon("expui/general/settings", m.icon_size, theme.icon_primary).into_any_element()
            })
    }

    /// The list under the field: the rows or entries, the scrollbar, the
    /// line said when nothing is left.
    fn list(
        &self,
        rows: AnyElement,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let base = self.scroll.0.borrow().base_handle.clone();
        let hover_out = cx.entity();
        div()
            .id("keymap-list")
            .flex_1()
            .min_h_0()
            .relative()
            .on_hover(move |on, _, cx| {
                if !*on {
                    hover_out.update(cx, |this, cx| this.hover(None, cx))
                }
            })
            .child(rows)
            .child(scrollbar(
                "keymap-scrollbar",
                &base,
                m.scrollbar_thumb,
                theme,
                m,
            ))
            .when(self.shown.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(0.))
                        .left(px(m.keymap_row_pad_x))
                        .text_color(theme.text_secondary)
                        .child("No actions found"),
                )
            })
    }

    fn render_table(
        &mut self,
        size: gpui::Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        let pad = if tui { cell.w } else { m.keymap_table_pad_x };
        let cols = Columns::new(&m, cell, tui).fit(
            f32::from(size.width) - 2. * pad,
            m.zoom,
            tui.then_some(cell.w),
        );
        let header_cell = |text: &'static str| {
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(crate::label::fitted(text))
                .into_any_element()
        };
        let header = div()
            .flex_shrink_0()
            .h(px(if tui { cell.h } else { m.keymap_header_height }))
            .flex()
            .items_center()
            .text_color(theme.text_secondary)
            .child(cols.row(
                header_cell("Command"),
                header_cell("Keybinding"),
                (!cols.stacked).then(|| (header_cell("When"), header_cell("Source"))),
            ))
            .child(div().w(px(cols.side)).flex_shrink_0());
        // The rule under the header: the separator's line in the Fleet
        // skin; in the tui skin a free row the island's frame draws its
        // `├──┤` across (`workspace.rs`, the Keymap tab's edges).
        let rule = if tui {
            div().h(px(cell.h)).flex_shrink_0().into_any_element()
        } else {
            div()
                .flex_shrink_0()
                .w_full()
                .h(px(1.))
                .mb(px(m.keymap_chord_gap))
                .bg(theme.separator)
                .into_any_element()
        };
        let field = self.field(window, &theme, &m, cx);
        let entries = self.render_entries(cols, &theme, &m, cx);
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::selected_menu))
            .size_full()
            .flex()
            .flex_col()
            .px(px(pad))
            // The tui skin's text is the grid's (`docs/tui-skin.md`, rule 1).
            .map(|d| theme.panel_text(d, tui.then_some(cell)))
            .text_color(theme.text_primary)
            .child(
                div()
                    // In the tui skin on the body's first row, the frame's rule
                    // under it (`workspace.rs`).
                    .mt(px(if tui { 0. } else { m.keymap_field_top }))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(field)
                    .child(
                        div()
                            .w(px(cols.side))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.gear(&theme, &m, cx)),
                    ),
            )
            .child(div().mt(px(if tui { cell.h } else { m.keymap_list_gap })))
            .child(header)
            .child(rule)
            .child(self.list(entries, &theme, &m, cx))
            .into_any_element()
    }

    fn render_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let tui = Skin::current(cx) == Skin::Tui;
        let cell = Cell::current(cx);
        self.keep_place(if tui { cell.h } else { m.keymap_row_height });
        let side = if tui {
            cell.w * 3.
        } else {
            m.keymap_side_width
        };
        let field = self.field(window, &theme, &m, cx);
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::selected_menu))
            .size_full()
            .flex()
            .justify_center()
            .px(px(m.settings_column_inset))
            // The tui skin's text is the grid's (`docs/tui-skin.md`, rule 1).
            .map(|d| theme.panel_text(d, tui.then_some(cell)))
            .text_color(theme.text_primary)
            .child(
                div()
                    .w_full()
                    .when(!tui, |d| d.max_w(px(m.keymap_column_width + side)))
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            // In the tui skin on the body's first row, the frame's rule
                            // under it (`workspace.rs`).
                            .mt(px(if tui { 0. } else { m.keymap_field_top }))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .child(field)
                            .child(
                                div()
                                    .w(px(side))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(self.gear(&theme, &m, cx)),
                            ),
                    )
                    .child(
                        div()
                            .mt(px(if tui { cell.h } else { m.keymap_list_gap }))
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(self.list(self.render_rows(&theme, &m, cx), &theme, &m, cx)),
                    ),
            )
            .into_any_element()
    }
}

/// Whether the When field's `text` may be written: empty (none) or a key
/// context predicate that parses.
fn when_ok(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || crate::keymap::when_is_valid(text)
}

/// The table's columns: Command takes what Keybinding, When and Source
/// leave (each narrowed to its share in a narrow island, [`Columns::fit`]),
/// the cells a gap apart; the "⋮" column after them. In the
/// tui skin all in whole cells.
#[derive(Clone, Copy)]
struct Columns {
    keys: f32,
    when: f32,
    source: f32,
    gap: f32,
    pad_l: f32,
    pad_r: f32,
    side: f32,
    stacked: bool,
}

impl Columns {
    fn new(m: &Metrics, cell: Cell, tui: bool) -> Columns {
        if tui {
            Columns {
                keys: cell.w * 22.,
                when: cell.w * 30.,
                source: cell.w * 10.,
                gap: cell.w * 2.,
                pad_l: cell.w,
                pad_r: cell.w,
                side: cell.w * 3.,
                stacked: false,
            }
        } else {
            Columns {
                keys: m.keymap_keys_width,
                when: m.keymap_when_width,
                source: m.keymap_source_width,
                gap: m.keymap_cell_gap,
                pad_l: m.keymap_row_pad_x,
                pad_r: m.keymap_row_pad_x,
                side: m.keymap_side_width,
                stacked: false,
            }
        }
    }

    /// The columns for a table `width` wide (the header's, the "⋮" column
    /// in it; 0 when not yet known: as they are): Keybinding, When and
    /// Source each at most its share of what the padding, gaps and "⋮"
    /// leave ([`COLUMN_SHARES`]) and at most its own width, so Command
    /// keeps the rest, never less than the shares leave it. In the tui skin
    /// (`cell_w`) each a whole number of cells.
    fn fit(mut self, width: f32, zoom: f32, cell_w: Option<f32>) -> Columns {
        if width <= 0. {
            return self;
        }
        let usable = (width - self.pad_l - self.pad_r - self.side).max(0.);
        let avail = (usable - 3. * self.gap).max(0.);
        let [keys, when, source] = COLUMN_SHARES;
        if cell_w.is_none() && avail * source < SOURCE_MIN * zoom {
            self.stacked = true;
            self.keys = self.keys.min((usable - self.gap).max(0.) / 2.);
            return self;
        }
        let whole = |w: f32| match cell_w {
            Some(c) if c > 0. => (w / c).floor() * c,
            _ => w,
        };
        // What the three may take together: Command keeps the rest.
        let budget = avail * (keys + when + source);
        // Source never so narrow that "Default" does not fit (nor wider
        // than the budget); Keybinding and When share what it leaves.
        let floor = match cell_w {
            Some(c) => c * SOURCE_MIN_CELLS,
            None => SOURCE_MIN * zoom,
        };
        self.source = whole(self.source.min((avail * source).max(floor)).min(budget));
        let rest = budget - self.source;
        // Keybinding before When when it is tight: a short chord ("Ctrl+W")
        // whole, as far as there is room.
        let keys_floor = match cell_w {
            Some(c) => c * KEYS_MIN_CELLS,
            None => KEYS_MIN * zoom,
        };
        let k = (rest * keys / (keys + when)).max(keys_floor.min(rest));
        self.keys = whole(self.keys.min(k));
        self.when = whole(self.when.min(rest - k));
        self
    }

    fn row(
        &self,
        command: AnyElement,
        keys: AnyElement,
        details: Option<(AnyElement, AnyElement)>,
    ) -> Div {
        let cell = |w: Option<f32>, child: AnyElement| {
            div()
                .h_full()
                .flex()
                .items_center()
                .overflow_hidden()
                .map(|d| match w {
                    Some(w) => d.w(px(w)).flex_shrink_0(),
                    None => d.flex_1().min_w_0(),
                })
                .child(child)
        };
        let pair = |left, right| {
            div()
                .flex()
                .items_center()
                .gap(px(self.gap))
                .child(cell(None, left))
                .child(cell(Some(self.keys), right))
        };
        let row = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .pl(px(self.pad_l))
            .pr(px(self.pad_r));
        if self.stacked {
            return row
                .flex_col()
                .child(pair(command, keys).flex_1().min_h_0())
                .when_some(details, |row, (when, source)| {
                    row.child(pair(when, source).flex_1().min_h_0())
                });
        }
        row.items_center()
            .gap(px(self.gap))
            .child(cell(None, command))
            .child(cell(Some(self.keys), keys))
            .when_some(details, |row, (when, source)| {
                row.child(cell(Some(self.when), when))
                    .child(cell(Some(self.source), source))
            })
    }
}

/// The most of a table's width (past its padding, gaps and "⋮") that
/// Keybinding, When and Source take in a narrow island, so Command keeps
/// at least 38% (estimates; in a wide one each stops at its own width).
const COLUMN_SHARES: [f32; 3] = [0.24, 0.26, 0.12];

/// The narrowest Source column: "Default" whole (an estimate at the UI
/// font's size; in the tui skin its seven cells).
const SOURCE_MIN: f32 = 56.;
const SOURCE_MIN_CELLS: f32 = 7.;

/// The narrowest Keybinding column while there is room: a short chord
/// ("Ctrl+W") in its box whole, When giving way first (an estimate; in
/// the tui skin eight cells).
const KEYS_MIN: f32 = 72.;
const KEYS_MIN_CELLS: f32 = 8.;

/// gpui's name for this system, for a key press's spelling.
fn os() -> gpui::OperatingSystem {
    if cfg!(target_os = "macos") {
        gpui::OperatingSystem::Mac
    } else if cfg!(windows) {
        gpui::OperatingSystem::Windows
    } else {
        gpui::OperatingSystem::Linux
    }
}

impl Render for KeymapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.style {
            Style::Table => {
                let view = cx.entity();
                gpui::container_query(move |size, window, cx| {
                    view.update(cx, |this, cx| this.render_table(size, window, cx))
                })
                .size_full()
                .into_any_element()
            }
            Style::Fleet => self.render_fleet(window, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Columns {
        Columns {
            keys: 200.,
            when: 260.,
            source: 96.,
            gap: 12.,
            pad_l: 12.,
            pad_r: 12.,
            side: 32.,
            stacked: false,
        }
    }

    /// What Command keeps of a table `width` wide.
    fn command(c: &Columns, width: f32) -> f32 {
        width - c.pad_l - c.pad_r - c.side - 3. * c.gap - c.keys - c.when - c.source
    }

    #[test]
    fn the_columns_shrink_so_command_keeps_its_share() {
        // Unknown width: as they are.
        let c = cols().fit(0., 1., None);
        assert_eq!((c.keys, c.when, c.source), (200., 260., 96.));
        // Wide: each stops at its own width, Command takes the rest.
        let wide = cols().fit(1600., 1., None);
        assert_eq!((wide.keys, wide.when, wide.source), (200., 260., 96.));
        // Narrow: shares of what is left, Command at least 38% of it.
        let narrow = cols().fit(600., 1., None);
        let avail = 600. - 12. - 12. - 32. - 36.;
        assert!(narrow.keys < 200. && narrow.when < 260. && narrow.source < 96.);
        assert!(command(&narrow, 600.) >= avail * 0.38 - 0.01);
        // The tui skin: whole cells.
        let tui = cols().fit(600., 1., Some(9.));
        for w in [tui.keys, tui.when, tui.source] {
            assert_eq!(w % 9., 0., "{w}");
        }
        assert!(!narrow.stacked);
        assert_eq!(cols().fit(320., 1., Some(9.)).source, 63.);
    }

    #[test]
    fn narrow_tables_put_the_context_and_source_below_the_binding() {
        for zoom in [0.8, 1., 1.15, 1.55, 1.7, 2.] {
            let m = Metrics::at(zoom);
            let columns = Columns::new(
                &m,
                Cell {
                    w: 0.,
                    h: 0.,
                    font_size: 0.,
                },
                false,
            );
            let fit = |w: f32| columns.fit(w * zoom, zoom, None);
            let narrow = fit(405.);
            assert!(narrow.stacked && narrow.keys >= 150. * zoom);
            assert!(!fit(755.).stacked);
            assert!(!fit(0.).stacked);
            assert!(fit(20.).keys >= 0.);
            assert!(!columns.fit(405. * zoom, zoom, Some(9.)).stacked);
        }
    }
}
