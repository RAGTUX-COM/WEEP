//! The Docker tool (`docs/docker.md`): Fleet's `docker/jump-to-tool`, its
//! form WEEP's estimate (Fleet's tool was not seen running): the Compose
//! projects, containers, images, volumes and networks of the daemon the
//! `docker` command line reaches (`weep_docker::tree`), in the Symbols
//! tool's rows, a pack's tool's secondary text after a name, the Tests
//! tool's title row over them with Start, Stop, Restart, Delete and
//! Refresh. A container's icon has its state's colour, and the state is
//! the first word after its name.
//!
//! The view draws what it is given and asks for the rest
//! ([`DockerToolEvent`], `workspace/docker.rs`): the lists are read while
//! the tool is in view and at no other time. Why there are none is Fleet's
//! empty tool with the reason and a Refresh button.
//!
//! Keys: Fleet's list keys (`list.rs`); Enter or a double click folds a
//! group or a project, follows a container's logs and inspects anything
//! else; Fleet's `docker/item-context-menu/delete` asks and deletes.
//! Typing finds rows (the file tree's search field). In the tui skin
//! `▾ ≡ name`, `● name  running · image`, the buttons as bracketed words.

use crate::actions::{DockerDelete, PopupCancel, TreeEscape};
use crate::assets::icon;
use crate::empty_state::{EmptyButton, EmptyState};
use crate::git_tool::tui_list;
use crate::menu::{MenuEntry, MenuItem};
use crate::rust_tools::ToolShell;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, AnyElement, App, ClipboardItem, Context, ElementId, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyBinding, MouseButton, Render, ScrollHandle, SharedString,
    Window,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use weep_docker::act::{self, Act};
use weep_docker::model::State;
use weep_docker::tree::{self, Group, Key, Row};
use weep_docker::{Error, Snapshot};

/// The tree's indent per level in the tui skin, in cells (the Symbols tool's).
const TUI_INDENT: usize = 2;

/// The key context the tool's keys are bound in.
pub const CONTEXT: &str = "DockerTool";

/// Escape ends a search before the workspace's `focus-editor` hears it,
/// as in the file tree. Delete asks and deletes, as in WEEP's other lists,
/// and so do the chords Fleet's `intellij` preset gives the action: in
/// Fleet's own keymap Shift+Delete is `files/delete`, which from a tool
/// deletes the active editor's file.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", TreeEscape, Some(CONTEXT)),
        KeyBinding::new("delete", DockerDelete, Some(CONTEXT)),
        KeyBinding::new("shift-delete", DockerDelete, Some(CONTEXT)),
    ]);
    if cfg!(target_os = "macos") {
        cx.bind_keys([KeyBinding::new(
            "cmd-backspace",
            DockerDelete,
            Some(CONTEXT),
        )]);
    }
}

#[derive(Clone)]
pub enum DockerToolEvent {
    /// The tool is drawn and nobody watches the daemon for it.
    Shown,
    Refresh,
    /// An act on a row; a deletion is asked about first.
    Act(Key, Act),
    Logs(Key),
    Shell(Key),
    Inspect(Key),
    Menu {
        at: crate::menu::Origin,
        entries: Rc<RefCell<Vec<MenuEntry>>>,
    },
}

pub struct DockerTool {
    shell: ToolShell,
    snapshot: Option<Snapshot>,
    /// Why the last look gave nothing.
    error: Option<Error>,
    /// Whether the workspace watches the daemon for the view.
    watched: bool,
    /// What is being done to a row.
    going: HashMap<Key, Act>,
    /// The rows the user opened or closed.
    toggled: HashSet<Key>,
    selected: Option<Key>,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
    reveal: bool,
    /// What was typed to find rows (empty: no search).
    query: String,
    /// Vim mode's lists: `/` typed, so what follows finds.
    vim_slash: bool,
}

impl EventEmitter<DockerToolEvent> for DockerTool {}

impl Focusable for DockerTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// A row's icon and its glyph in the tui skin.
fn row_icon(row: &Row, theme: &Theme) -> (&'static str, &'static str, Hsla) {
    match &row.key {
        Key::Group(Group::Projects) | Key::Project(_) => {
            ("expui/nodes/folder", "≡", theme.icon_secondary)
        }
        Key::Group(Group::Containers) => ("weep/docker", "■", theme.icon_secondary),
        Key::Group(Group::Images) | Key::Image { .. } => ("weep/layers", "◆", theme.icon_secondary),
        Key::Group(Group::Volumes) | Key::Volume(_) => ("weep/database", "■", theme.icon_secondary),
        Key::Group(Group::Networks) | Key::Network(_) => {
            ("weep/hierarchy", "◇", theme.icon_secondary)
        }
        Key::Container(_) => {
            let state = row.state.unwrap_or(State::Unknown);
            let color = match state {
                State::Running => theme.icon_green,
                State::Unhealthy | State::Dead => theme.icon_red,
                State::Paused | State::Restarting | State::Removing => theme.icon_yellow,
                // Stopped by a signal (137, 143) or by itself: no error of
                // Docker's; the code is in the words.
                State::Created | State::Exited(_) | State::Unknown => theme.icon_secondary,
            };
            let glyph = if state.is_up() { "●" } else { "○" };
            ("weep/docker", glyph, color)
        }
    }
}

/// A button of the title row.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Button {
    Act(Act),
    Refresh,
}

impl Button {
    const ALL: [Button; 5] = [
        Button::Act(Act::Start),
        Button::Act(Act::Stop),
        Button::Act(Act::Restart),
        Button::Act(Act::Delete),
        Button::Refresh,
    ];

    fn label(self) -> &'static str {
        match self {
            Button::Act(act) => act.label(),
            Button::Refresh => "Refresh",
        }
    }

    fn icon(self, theme: &Theme) -> (&'static str, Hsla) {
        match self {
            Button::Act(Act::Start) => ("expui/run/run", theme.icon_green),
            Button::Act(Act::Stop) => ("expui/run/stop", theme.icon_red),
            Button::Act(Act::Restart) => ("expui/run/rerun", theme.icon_primary),
            Button::Act(Act::Delete) => ("expui/general/delete", theme.icon_primary),
            Button::Refresh => ("expui/general/refresh", theme.icon_primary),
        }
    }

    fn tui(self) -> &'static str {
        match self {
            Button::Act(Act::Start) => "[ ▶ ]",
            Button::Act(Act::Stop) => "[ ■ ]",
            Button::Act(Act::Restart) => "[Restart]",
            Button::Act(Act::Delete) => "[Delete]",
            Button::Refresh => "[Refresh]",
        }
    }
}

impl DockerTool {
    pub fn new(cx: &mut Context<Self>) -> Self {
        DockerTool {
            shell: ToolShell::new(cx),
            snapshot: None,
            error: None,
            watched: false,
            going: HashMap::new(),
            toggled: HashSet::new(),
            selected: None,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
            reveal: false,
            query: String::new(),
            vim_slash: false,
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// The watch began or ended; once it ended the next frame asks again.
    pub fn set_watched(&mut self, watched: bool) {
        self.watched = watched;
    }

    /// What a look at the daemon gave.
    pub fn set_found(&mut self, found: Result<Snapshot, Error>, cx: &mut Context<Self>) {
        match found {
            Ok(snapshot) => {
                if self.error.is_none() && self.snapshot.as_ref() == Some(&snapshot) {
                    return;
                }
                let before = self.selected_index(&self.rows());
                self.snapshot = Some(snapshot);
                self.error = None;
                let rows = self.rows();
                // The selected row is gone: the one in its place.
                if self.selected_index(&rows).is_none() && !rows.is_empty() {
                    let at = before.unwrap_or(0).min(rows.len() - 1);
                    self.selected = Some(rows[at].key.clone());
                }
            }
            Err(error) => {
                if self.error.as_ref() == Some(&error) {
                    return;
                }
                self.snapshot = None;
                self.error = Some(error);
            }
        }
        cx.notify();
    }

    pub fn set_going(&mut self, key: Key, act: Option<Act>, cx: &mut Context<Self>) {
        match act {
            Some(act) => self.going.insert(key, act),
            None => self.going.remove(&key),
        };
        cx.notify();
    }

    /// Whether something is being done to the row.
    pub fn is_going(&self, key: &Key) -> bool {
        self.going.contains_key(key)
    }

    fn rows(&self) -> Vec<Row> {
        let Some(snapshot) = &self.snapshot else {
            return Vec::new();
        };
        let mut rows = tree::rows(snapshot, &self.toggled, "");
        for row in &mut rows {
            if let Some(act) = self.going.get(&row.key) {
                row.detail = act.going().into();
            }
        }
        rows
    }

    fn selected_index(&self, rows: &[Row]) -> Option<usize> {
        let key = self.selected.as_ref()?;
        rows.iter().position(|r| r.key == *key)
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows().get(ix) {
            self.selected = Some(row.key.clone());
            self.reveal = true;
            cx.notify();
        }
    }

    fn toggle(&mut self, key: Key, cx: &mut Context<Self>) {
        if !self.toggled.remove(&key) {
            self.toggled.insert(key);
        }
        cx.notify();
    }

    fn activate_at(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows().into_iter().nth(ix) else {
            return;
        };
        match row.key {
            key if row.open.is_some() => self.toggle(key, cx),
            key @ Key::Container(_) => cx.emit(DockerToolEvent::Logs(key)),
            key => cx.emit(DockerToolEvent::Inspect(key)),
        }
    }

    fn click(&mut self, ix: usize, count: usize, cx: &mut Context<Self>) {
        self.select(ix, cx);
        if count == 2 {
            self.activate_at(ix, cx);
        }
    }

    /// The shown rows the query finds, with their matched chars.
    fn matches(&self, rows: &[Row]) -> Vec<(usize, Vec<usize>)> {
        if self.query.is_empty() {
            return Vec::new();
        }
        rows.iter()
            .enumerate()
            .filter_map(|(ix, row)| Some((ix, find(&row.label, &self.query)?)))
            .collect()
    }

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let found: Vec<usize> = self.matches(&rows).into_iter().map(|(i, _)| i).collect();
        let at = self.selected_index(&rows);
        if !at.is_some_and(|at| found.contains(&at)) {
            if let Some(&first) = found.first() {
                self.select(first, cx);
            }
        }
        cx.notify();
    }

    /// Typing in the tree, as a pack's tool: a printable char extends the
    /// search, Backspace takes one back. Runs only for keys no binding took.
    fn key_down(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let m = ks.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        if self.query.is_empty() && !self.vim_slash && crate::vim::lists(cx) {
            return;
        }
        if ks.key == "backspace" {
            if self.query.pop().is_some() {
                cx.stop_propagation();
                self.search_changed(cx);
            }
            return;
        }
        let Some(typed) = ks.key_char.as_ref() else {
            return;
        };
        if typed.is_empty() || typed.chars().any(char::is_control) {
            return;
        }
        if typed == " " && self.query.is_empty() {
            return;
        }
        cx.stop_propagation();
        self.query.push_str(typed);
        self.search_changed(cx);
    }

    fn escape(&mut self, _: &TreeEscape, _: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.vim_slash) && self.query.is_empty() {
            return;
        }
        if self.query.is_empty() {
            cx.propagate();
            return;
        }
        self.query.clear();
        cx.notify();
    }

    fn delete(&mut self, _: &DockerDelete, _: &mut Window, cx: &mut Context<Self>) {
        self.press(Button::Act(Act::Delete), cx);
    }

    /// The acts the selected row can take now.
    fn offered(&self) -> Vec<Act> {
        match (&self.selected, &self.snapshot) {
            (Some(key), Some(snapshot)) if !self.is_going(key) => act::offered(key, snapshot),
            _ => Vec::new(),
        }
    }

    fn press(&mut self, button: Button, cx: &mut Context<Self>) {
        match button {
            Button::Refresh => cx.emit(DockerToolEvent::Refresh),
            Button::Act(act) => {
                if let Some(key) = self
                    .selected
                    .clone()
                    .filter(|_| self.offered().contains(&act))
                {
                    cx.emit(DockerToolEvent::Act(key, act));
                }
            }
        }
    }

    /// The row menu (WEEP's words, but for Fleet's id behind Delete).
    fn menu(&mut self, ix: usize, at: impl Into<crate::menu::Origin>, cx: &mut Context<Self>) {
        self.select(ix, cx);
        let (Some(key), Some(snapshot)) = (self.selected.clone(), &self.snapshot) else {
            return;
        };
        let entity = cx.entity();
        let item = |label: &str, event: DockerToolEvent| {
            let entity = entity.clone();
            MenuEntry::Item(MenuItem {
                label: SharedString::from(label.to_string()),
                shortcut: None,
                action: Box::new(PopupCancel),
                enabled: true,
                on_select: Some(Rc::new(move |_, cx| {
                    let event = event.clone();
                    entity.update(cx, |_, cx| cx.emit(event));
                })),
                icon: None,
                extra: Default::default(),
            })
        };
        let offered = self.offered();
        let mut entries: Vec<MenuEntry> = offered
            .iter()
            .filter(|a| **a != Act::Delete)
            .map(|a| item(a.label(), DockerToolEvent::Act(key.clone(), *a)))
            .collect();
        if act::logs(&key).is_some() {
            entries.push(item("Show Logs", DockerToolEvent::Logs(key.clone())));
        }
        if let Key::Container(id) = &key {
            let running = snapshot
                .container(id)
                .is_some_and(|c| matches!(c.state, State::Running | State::Unhealthy));
            if running {
                entries.push(item("Open Shell", DockerToolEvent::Shell(key.clone())));
            }
        }
        if act::inspects(&key) {
            entries.push(item("Inspect", DockerToolEvent::Inspect(key.clone())));
        }
        if let Some(id) = act::id_of(&key).map(str::to_string) {
            // A volume and a project have no id but their name.
            let label = match key {
                Key::Volume(_) | Key::Project(_) => "Copy Name",
                _ => "Copy ID",
            };
            entries.push(MenuEntry::Item(MenuItem {
                label: label.into(),
                shortcut: None,
                action: Box::new(PopupCancel),
                enabled: true,
                on_select: Some(Rc::new(move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.clone()))
                })),
                icon: None,
                extra: Default::default(),
            }));
        }
        if offered.contains(&Act::Delete) {
            entries.push(MenuEntry::Separator);
            entries.push(item("Delete...", DockerToolEvent::Act(key, Act::Delete)));
        }
        if entries.is_empty() {
            return;
        }
        cx.emit(DockerToolEvent::Menu {
            at: at.into(),
            entries: Rc::new(RefCell::new(entries)),
        });
    }

    fn empty_state(&self, cx: &mut Context<Self>) -> EmptyState<String> {
        let (title, text, button) = match &self.error {
            Some(error) => {
                let (title, text) = error.words();
                (title, text, true)
            }
            None if self.snapshot.is_some() => {
                let text = "Docker has no containers, images, volumes or networks";
                ("Docker", text.to_string(), true)
            }
            None => ("Docker", "Asking Docker…".to_string(), false),
        };
        let this = cx.weak_entity();
        EmptyState {
            icon: "weep/docker",
            glyph: "■",
            title,
            description: text,
            button: button.then(|| EmptyButton {
                id: "docker-tool-refresh",
                label: "Refresh",
                chord: None,
                on_click: Rc::new(move |_, cx| {
                    let _ = this.update(cx, |_, cx| cx.emit(DockerToolEvent::Refresh));
                }),
            }),
        }
    }

    /// The title row with the buttons at its right (the Tests tool's).
    fn render_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let entity = cx.entity();
        let offered = self.offered();
        let enabled = |b: Button| match b {
            Button::Refresh => true,
            Button::Act(act) => offered.contains(&act),
        };
        let id = |ix: usize| ElementId::NamedInteger("docker-tool-button".into(), ix as u64);
        if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            let (cols, _) = self.shell.tui_grid();
            let mut row = div()
                .h(px(cell.h))
                .w(cell.cols(cols))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .overflow_hidden();
            for (ix, b) in Button::ALL.into_iter().enumerate() {
                let press = entity.clone();
                let on = enabled(b);
                row = row.child(div().w(px(cell.w)).flex_shrink_0()).child(
                    div()
                        .id(id(ix))
                        .flex_shrink_0()
                        .w(cell.cols(Cell::text_cols(b.tui())))
                        .text_color(if on {
                            theme.button_secondary_text
                        } else {
                            theme.text_disabled
                        })
                        .when(on, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(theme.button_secondary_bg_hovered))
                                .on_click(move |_, _, cx| {
                                    press.update(cx, |this, cx| this.press(b, cx))
                                })
                        })
                        .child(b.tui()),
                );
            }
            return row
                .child(div().w(px(cell.w)).flex_shrink_0())
                .into_any_element();
        }
        let m = *cx.global::<Metrics>();
        let buttons: Vec<AnyElement> = Button::ALL
            .into_iter()
            .enumerate()
            .map(|(ix, b)| {
                let (path, color) = b.icon(&theme);
                let press = entity.clone();
                let on = enabled(b);
                div()
                    .id(id(ix))
                    .size(px(m.debug_toolbar_button))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(m.button_radius))
                    .tooltip(Tooltip::text(b.label()))
                    .when(on, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .on_click(move |_, _, cx| {
                                press.update(cx, |this, cx| this.press(b, cx))
                            })
                    })
                    .child(icon(
                        path,
                        m.icon_size,
                        if on { color } else { theme.text_disabled },
                    ))
                    .into_any_element()
            })
            .collect();
        div()
            .flex_shrink_0()
            .mt(px(m.breakpoints_top))
            .mx(px(m.panel_pad_x))
            .h(px(m.breakpoints_header))
            .px(px(m.debug_row_pad))
            .flex()
            .items_center()
            .justify_end()
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .gap(px(m.debug_toolbar_gap))
                    .children(buttons),
            )
            .into_any_element()
    }
}

/// The chars of `label` where `query` stands in it, whatever case.
fn find(label: &str, query: &str) -> Option<Vec<usize>> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let label: Vec<char> = label.chars().map(lower).collect();
    let query: Vec<char> = query.chars().map(lower).collect();
    let at = label
        .windows(query.len().max(1))
        .position(|w| w == query.as_slice())?;
    Some((at..at + query.len()).collect())
}

impl crate::list::ListKeys for DockerTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.rows().len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.selected_index(&self.rows())
    }
    /// While a query is typed, Up and Down go to the previous or next
    /// match, as in the file tree.
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if self.query.is_empty() {
            return self.select(ix, cx);
        }
        let rows = self.rows();
        let found: Vec<usize> = self.matches(&rows).into_iter().map(|(i, _)| i).collect();
        let from = self.selected_index(&rows).unwrap_or(0);
        let to = if ix > from {
            found.iter().find(|i| **i > from)
        } else {
            found.iter().rev().find(|i| **i < from)
        };
        if let Some(&to) = to.filter(|_| ix != from) {
            self.select(to, cx);
        }
    }
    fn list_search(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        self.vim_slash = true;
        cx.notify();
        true
    }
    /// Closes the row, or goes to its parent.
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(ix) = self.selected_index(&rows) else {
            return;
        };
        if rows[ix].open == Some(true) {
            self.toggle(rows[ix].key.clone(), cx);
        } else if let Some(p) = rows[..ix].iter().rposition(|r| r.depth < rows[ix].depth) {
            self.select(p, cx);
        }
    }
    /// Opens the row, or goes to its first child.
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let Some(ix) = self.selected_index(&rows) else {
            return;
        };
        match rows[ix].open {
            Some(false) => self.toggle(rows[ix].key.clone(), cx),
            Some(true) => self.select(ix + 1, cx),
            None => {}
        }
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected_index(&self.rows()) {
            self.activate_at(ix, cx);
        }
    }
    fn list_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected_index(&self.rows()) {
            let at = self.shell.anchor.menu(window.mouse_position());
            self.menu(ix, at, cx);
        }
    }
}

impl Render for DockerTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.watched {
            self.watched = true;
            cx.emit(DockerToolEvent::Shown);
        }
        // A search ends when the tool loses the focus.
        if !self.shell.focus_handle().is_focused(window) {
            self.query.clear();
            self.vim_slash = false;
        }
        let tui = Skin::current(cx) == Skin::Tui;
        let root = crate::list::keys(self.shell.list_root(CONTEXT, cx), cx)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::delete))
            .flex()
            .flex_col();
        let rows = self.rows();
        if rows.is_empty() {
            let state = self.empty_state(cx);
            return root.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(self.shell.empty(state, cx)),
            );
        }
        let selected = self.selected_index(&rows);
        let marks: HashMap<usize, Vec<usize>> = self.matches(&rows).into_iter().collect();
        let toolbar = self.render_toolbar(cx);
        let body = if tui {
            self.render_tui(rows, selected, &marks, window, cx)
        } else {
            self.render_fleet(rows, selected, &marks, window, cx)
        };
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let field = crate::file_tree::search_field(&self.query, tui, window, &theme, &m, cx);
        root.child(toolbar).child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(body)
                .children(field),
        )
    }
}

impl DockerTool {
    fn render_fleet(
        &mut self,
        rows: Vec<Row>,
        selected: Option<usize>,
        found: &HashMap<usize, Vec<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        if std::mem::take(&mut self.reveal) {
            if let Some(at) = selected {
                self.scroll.scroll_to_item(at);
            }
        }
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(at, row)| {
                let is_selected = selected == Some(at);
                let (click, menu, chevron_click) = (entity.clone(), entity.clone(), entity.clone());
                let key = row.key.clone();
                let chevron = div()
                    .id(ElementId::NamedInteger(
                        "docker-tool-chevron".into(),
                        at as u64,
                    ))
                    .size(px(m.icon_size))
                    .flex_shrink_0()
                    .mr(px(m.tree_icon_gap))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(row.open, |d, open| {
                        d.child(icon(
                            if open {
                                "expui/general/chevronDown"
                            } else {
                                "expui/general/chevronRight"
                            },
                            m.icon_size,
                            theme.icon_secondary,
                        ))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            let key = key.clone();
                            chevron_click.update(cx, |this, cx| this.toggle(key, cx));
                        })
                    });
                let (path, _, color) = row_icon(row, &theme);
                let text = if is_selected && focused {
                    theme.list_text_focused
                } else {
                    theme.list_text
                };
                div()
                    .id(ElementId::NamedInteger("docker-tool-row".into(), at as u64))
                    .relative()
                    .h(px(m.tree_row_height))
                    .flex_shrink_0()
                    .py(px(m.tree_row_inset))
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(at, count, cx));
                    })
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let place = e.position;
                        menu.update(cx, |this, cx| this.menu(at, place, cx));
                    })
                    .when(is_selected, |d| d.child(anchor.child()))
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .pl(px(m.tree_pad_left
                                + weep_syntax::outline::indent(
                                    row.depth,
                                    m.symbols_tree_indent,
                                    m.symbols_tree_indent_deeper,
                                )))
                            .pr(px(m.panel_pad_x))
                            .rounded(px(m.tree_row_radius))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                            .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                            .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .child(chevron)
                            .child(
                                div()
                                    .size(px(m.icon_size))
                                    .flex_shrink_0()
                                    .mr(px(m.tree_icon_gap))
                                    .child(icon(path, m.icon_size, color)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_shrink(1.)
                                    .truncate()
                                    .text_color(text)
                                    .child(crate::file_tree::marked_text(
                                        &row.label,
                                        found.get(&at).map_or(&[], Vec::as_slice),
                                        None,
                                        &theme,
                                    )),
                            )
                            .child(
                                div()
                                    .ml(px(m.tree_icon_gap))
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .text_color(theme.list_text_secondary)
                                    .child(SharedString::from(row.detail.clone())),
                            ),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .id("docker-tool-list")
            .size_full()
            .px(px(m.panel_pad_x))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .font(theme.ui_font.clone())
            .text_size(gpui::rems(1.))
            .children(children)
            .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m))
            .into_any_element()
    }

    fn render_tui(
        &mut self,
        rows: Vec<Row>,
        selected: Option<usize>,
        found: &HashMap<usize, Vec<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, visible) = self.shell.tui_grid();
        // The toolbar's row comes off the list's.
        let visible = visible.saturating_sub(1);
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        let total = rows.len();
        if std::mem::take(&mut self.reveal) {
            crate::file_tree::reveal_rows(&mut self.tui_scroll, selected, total, visible);
        }
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        let children: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .skip(top)
            .take(visible)
            .map(|(at, row)| {
                let is_selected = selected == Some(at);
                let (click, menu) = (entity.clone(), entity.clone());
                let indent = 1 + row.depth * TUI_INDENT;
                let chevron = match row.open {
                    Some(true) => "▾ ",
                    Some(false) => "▸ ",
                    None => "  ",
                };
                let (_, glyph, color) = row_icon(row, &theme);
                let room = cols.saturating_sub(indent + 4 + 1);
                let text = skin::fit_text(&row.label, room);
                let rest = room.saturating_sub(Cell::text_cols(&text) + 2);
                let detail = Some(&row.detail)
                    .filter(|d| rest > 1 && !d.is_empty())
                    .map(|d| format!("  {}", skin::fit_text(d, rest)));
                div()
                    .id(ElementId::NamedInteger(
                        "docker-tool-row".into(),
                        (at - top) as u64,
                    ))
                    .relative()
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |e, _, cx| {
                        let count = e.click_count();
                        click.update(cx, |this, cx| this.click(at, count, cx));
                    })
                    .on_mouse_down(MouseButton::Right, move |e, _, cx| {
                        let place = e.position;
                        menu.update(cx, |this, cx| this.menu(at, place, cx));
                    })
                    .when(is_selected, |d| d.child(anchor.child()))
                    .child(div().w(cell.cols(indent)).flex_shrink_0())
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(theme.icon_primary)
                            .child(chevron),
                    )
                    .child(
                        div()
                            .w(cell.cols(2))
                            .flex_shrink_0()
                            .text_color(color)
                            .child(glyph),
                    )
                    .child(
                        div()
                            .text_color(if is_selected && focused {
                                theme.list_text_focused
                            } else {
                                theme.list_text
                            })
                            .child(crate::file_tree::marked_text(
                                &text,
                                found.get(&at).map_or(&[], Vec::as_slice),
                                None,
                                &theme,
                            )),
                    )
                    .children(detail.map(|d| {
                        div()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(d))
                    }))
                    .into_any_element()
            })
            .collect();
        tui_list(
            "docker-tool-list",
            &entity,
            |this: &mut DockerTool| &mut this.tui_scroll,
            top,
            total,
            cols,
            visible,
            div()
                .flex()
                .flex_col()
                .children(children)
                .into_any_element(),
            cell,
            &self.shell.tui_bars(),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_finds_a_name_whatever_its_case() {
        assert_eq!(find("shop-Web-1", "web"), Some(vec![5, 6, 7]));
        assert_eq!(find("shop", "x"), None);
        assert_eq!(find("é", "é1"), None);
    }
}
