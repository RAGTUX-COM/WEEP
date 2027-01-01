//! The find and replace bar: Fleet's search field in the editor island's
//! top-right corner (batch 5, `docs/fleet-probe.md`), a second field under it
//! for the replacement, the match counter, ↑ ↓, the match-case, whole-words
//! and regex toggles, and the close box. Each split or panel half searches
//! its own active editor. The matches it finds are painted by
//! the editor (`EditorView::search`), the current one is selected and
//! scrolled into view.
//!
//! M5: a Terminal tool hosts one too, built `detached`: the same field,
//! counter, arrows, toggles and close box without the replace row, the
//! search left to the host, which hears the query and the steps as
//! [`FindBarEvent`]s and reports the counter back ([`FindBar::set_tally`]).

use crate::actions::{GoToNextHistoryItem, GoToPrevHistoryItem};
use crate::assets::icon;
use crate::editor::selection_shape::Piece;
use crate::editor::{EditorEvent, EditorView, SearchMatches};
use crate::input::{InputEvent, TextInput};
use crate::list_popup::{tui_gap, tui_input_row, tui_toggle};
use crate::settings::AppSettings;
use crate::skin::{self, Cell, Skin};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    actions, div, point, prelude::*, px, App, Context, Div, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, Hsla, KeyBinding, SharedString, Stateful, Subscription, Window,
};

actions!(
    find_bar,
    [
        FindBarTab,
        FindBarBackTab,
        FindBarPress,
        FindBarEnter,
        FindBarCancel
    ]
);

/// The keys of a bar button holding the focus (the `find-tab` scene): Tab and
/// Shift+Tab walk the bar, Space presses the button, Enter does nothing and
/// Escape closes the bar.
pub fn bind_keys(cx: &mut App) {
    let ctx = Some("FindBarButton");
    cx.bind_keys([
        KeyBinding::new("tab", FindBarTab, ctx),
        KeyBinding::new("shift-tab", FindBarBackTab, ctx),
        KeyBinding::new("space", FindBarPress, ctx),
        KeyBinding::new("enter", FindBarEnter, ctx),
        KeyBinding::new("escape", FindBarCancel, ctx),
    ]);
}
use std::ops::Range;
use weep_text::search::{Query, SearchOptions};

#[derive(Clone, Debug)]
pub enum FindBarEvent {
    /// The bar closed; the editor takes the focus back.
    Closed,
    /// Opened, closed or the query changed: the pane lays the editor out
    /// again.
    Changed,
    /// A detached bar's query or toggles changed (an empty `text` clears).
    Query {
        text: String,
        case_sensitive: bool,
        whole_word: bool,
        regex: bool,
    },
    /// A detached bar's next (`forward`) or previous match.
    Step { forward: bool },
}

pub struct FindBar {
    editor: Option<Entity<EditorView>>,
    editor_subscription: Option<Subscription>,
    pub find: Entity<TextInput>,
    pub replace: Entity<TextInput>,
    window: Option<gpui::AnyWindowHandle>,
    history: weep_search::QueryHistory,
    replace_shown: bool,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    matches: SearchMatches,
    current: Option<usize>,
    error: Option<String>,
    origin: Range<usize>,
    /// Held while one of the bar's buttons has the keyboard focus; `button`
    /// says which one.
    focus_handle: FocusHandle,
    button: Stop,
    host: Host,
    /// A detached bar's counter as the host reported it: the current match
    /// and the count.
    tally: (Option<usize>, usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Host {
    Editor,
    Terminal,
    Diff,
    Grid,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SearchFrom {
    /// Opening a bar or editing the document may update the count, never the selection.
    Caret,
    Query,
    Next,
}

impl EventEmitter<FindBarEvent> for FindBar {}

impl FindBar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let placeholder = crate::search_tool::query_placeholder(cx);
        let mut input = |hint: SharedString| {
            cx.new(|cx| {
                let mut field = TextInput::new(hint, cx);
                field.tui_prompt = false;
                field
            })
        };
        let find = input(placeholder);
        let replace = input("Replace".into());
        cx.subscribe(&find, Self::on_find_input).detach();
        cx.subscribe(&replace, Self::on_replace_input).detach();
        FindBar {
            editor: None,
            editor_subscription: None,
            find,
            replace,
            window: None,
            history: Default::default(),
            replace_shown: false,
            case_sensitive: false,
            whole_word: false,
            regex: false,
            matches: SearchMatches::default(),
            current: None,
            error: None,
            origin: 0..0,
            focus_handle: cx.focus_handle(),
            button: Stop::Prev,
            host: Host::Editor,
            tally: (None, 0),
        }
    }

    /// A bar whose host does the searching (M5: a terminal's).
    pub fn detached(cx: &mut Context<Self>) -> Self {
        FindBar {
            host: Host::Terminal,
            ..Self::new(cx)
        }
    }

    pub(crate) fn inline(cx: &mut Context<Self>) -> Self {
        FindBar {
            host: Host::Diff,
            ..Self::new(cx)
        }
    }

    pub(crate) fn grid(cx: &mut Context<Self>) -> Self {
        let bar = Self {
            host: Host::Grid,
            ..Self::new(cx)
        };
        bar.find.update(cx, |input, cx| {
            input.set_placeholder("Find on this page", cx)
        });
        bar
    }

    /// A detached bar opens: seeded with `seed` (the host's selection),
    /// else with the last query selected, and focused.
    pub fn show_detached(
        &mut self,
        seed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history.stop();
        self.window = Some(window.window_handle());
        cx.emit(FindBarEvent::Changed);
        match seed.filter(|s| !s.is_empty()) {
            Some(seed) => {
                self.find.update(cx, |f, cx| f.set_text(&seed, cx));
            }
            None => self.find.update(cx, |f, cx| f.select_all(cx)),
        }
        let handle = self.find.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.search(SearchFrom::Query, cx);
        cx.notify();
    }

    /// The host's search ran: the counter's current match and count, or
    /// the bad pattern's message.
    pub fn set_tally(
        &mut self,
        current: Option<usize>,
        count: usize,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.tally != (current, count) || self.error != error {
            self.tally = (current, count);
            self.error = error;
            cx.notify();
        }
    }

    pub fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub fn query(&self, cx: &App) -> String {
        self.find.read(cx).text().to_string()
    }

    pub(crate) fn editor(&self) -> Option<&Entity<EditorView>> {
        self.editor.as_ref()
    }

    pub fn set_editor(&mut self, editor: Option<&Entity<EditorView>>, cx: &mut Context<Self>) {
        if self.editor() == editor {
            return;
        }
        self.clear_editor(cx);
        self.editor_subscription = editor.map(|e| {
            cx.subscribe(e, |this, _, event: &EditorEvent, cx| {
                if this.is_open() && matches!(event, EditorEvent::Changed) {
                    this.origin = this.selection(cx);
                    this.search(SearchFrom::Caret, cx);
                }
            })
        });
        self.editor = editor.cloned();
        self.current = None;
        self.matches = SearchMatches::default();
        if self.is_open() {
            self.origin = self.selection(cx);
            self.search(SearchFrom::Caret, cx);
            self.reserve_editor_space(cx);
        }
        cx.notify();
    }

    /// `find` / `replace`: opens the bar (with the replace row when
    /// `with_replace`), seeds the field with the selection when
    /// `editor.useSelectionForSearch` and the selection is on one line, and
    /// focuses the field with its text selected.
    pub fn show(&mut self, with_replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let (selected, origin) = editor.update(cx, |e, cx| {
            e.close_smart_popups(cx);
            (e.selected_text(cx), e.selection_range(cx))
        });
        // Fleet's find opens without the replace row even after replace
        // was used; an open bar keeps it.
        self.replace_shown = with_replace || (self.is_open() && self.replace_shown);
        self.history.stop();
        self.window = Some(window.window_handle());
        cx.emit(FindBarEvent::Changed);
        self.origin = origin;
        let use_selection = cx
            .global::<AppSettings>()
            .settings
            .editor_use_selection_for_search();
        // Fleet has no search in the selection: a multi-line selection gives
        // the query its first line and the whole file is searched (M10 pass,
        // `find-selection`: "impl Record {" 1/1, then "Record" 3/8).
        let first_line = selected.lines().next().unwrap_or_default();
        if use_selection && !first_line.is_empty() {
            self.find.update(cx, |f, cx| f.set_text(first_line, cx));
        } else {
            self.find.update(cx, |f, cx| f.select_all(cx));
        }
        let field = if with_replace && !self.find.read(cx).is_empty() {
            self.replace.clone()
        } else {
            self.find.clone()
        };
        let handle = field.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.search(SearchFrom::Caret, cx);
        self.reserve_editor_space(cx);
        cx.notify();
    }

    fn clear_editor(&self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |e, cx| {
                e.set_search(None, cx);
                e.set_find_inset(px(0.), false, cx);
            });
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        self.remember_query(cx);
        self.history.stop();
        self.window = None;
        self.tally = (None, 0);
        self.error = None;
        self.clear_editor(cx);
        cx.emit(FindBarEvent::Changed);
        cx.emit(FindBarEvent::Closed);
        cx.notify();
    }

    pub(crate) fn options(&self) -> SearchOptions {
        SearchOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            in_range: None,
        }
    }

    fn search(&mut self, from: SearchFrom, cx: &mut Context<Self>) {
        if self.host != Host::Editor {
            cx.emit(FindBarEvent::Query {
                text: self.query(cx),
                case_sensitive: self.case_sensitive,
                whole_word: self.whole_word,
                regex: self.regex,
            });
            return;
        }
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let query_text = self.query(cx);
        let previous = self.current.and_then(|i| self.matches.get(i).cloned());
        (self.matches, self.error) = search_buffer(
            &editor.read(cx).document.read(cx).buffer,
            Query::new(&query_text, self.options()),
        );
        self.current = match from {
            SearchFrom::Caret => match_at(&self.matches, &self.origin, true),
            SearchFrom::Query => match_at(&self.matches, &self.origin, false),
            SearchFrom::Next => next_match(
                &self.matches,
                None,
                previous
                    .as_ref()
                    .map_or(self.origin.start, |range| range.start),
                true,
            ),
        };
        editor.update(cx, |e, cx| {
            e.set_search(Some(self.matches.clone()), cx);
            if from == SearchFrom::Caret {
                return;
            }
            if let Some(i) = self.current {
                e.select_range(self.matches[i].clone(), cx);
            } else if previous.is_some_and(|range| range == e.selection_range(cx)) {
                e.select_range(self.origin.start..self.origin.start, cx);
            }
        });
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.remember_query(cx);
        if self.host != Host::Editor {
            cx.emit(FindBarEvent::Step { forward });
            return;
        }
        let Some(next) = next_match(&self.matches, self.current, self.origin.start, forward) else {
            return;
        };
        self.current = Some(next);
        if let Some(editor) = &self.editor {
            editor.update(cx, |e, cx| e.select_range(self.matches[next].clone(), cx));
        }
        cx.notify();
    }

    fn selection(&self, cx: &mut App) -> Range<usize> {
        self.editor
            .as_ref()
            .map(|editor| editor.update(cx, |e, cx| e.selection_range(cx)))
            .unwrap_or_default()
    }

    fn occurrence(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.is_open() && self.host == Host::Editor {
            self.origin = self.selection(cx);
            self.search(SearchFrom::Caret, cx);
        }
        self.step(forward, cx);
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.occurrence(true, cx);
    }

    pub fn prev(&mut self, cx: &mut Context<Self>) {
        self.occurrence(false, cx);
    }

    /// `replace-one`: replaces the current match and moves to the next.
    pub fn replace_one(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.replace_target(cx) else {
            return;
        };
        let Some(i) = self.current else {
            return;
        };
        let Some(range) = self.matches.get(i).cloned() else {
            return;
        };
        let Ok(query) = Query::new(&self.query(cx), self.options()) else {
            return;
        };
        let replacement = self.replace.read(cx).text().to_string();
        let end = editor.update(cx, |e, cx| {
            let text = e.document.read(cx).buffer.text();
            let with = query.replacement_for(&text, range.clone(), &replacement);
            let end = range.start + with.chars().count();
            e.replace_range(range, &with, cx);
            end
        });
        // The editor's change event reaches the bar only after this update,
        // so search now, from the caret after the replacement: the next
        // match is current and selected (the event's search then keeps it).
        self.origin = end..end;
        self.current = None;
        self.search(SearchFrom::Next, cx);
    }

    fn replace_target(&self, cx: &App) -> Option<&Entity<EditorView>> {
        self.editor
            .as_ref()
            .filter(|e| self.is_open() && self.replace_shown && e.read(cx).can_edit(cx))
    }

    /// `replace-all`: every match, last to first, in one undo step.
    pub fn replace_all(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.replace_target(cx) else {
            return;
        };
        let Ok(query) = Query::new(&self.query(cx), self.options()) else {
            return;
        };
        let replacement = self.replace.read(cx).text().to_string();
        let matches = self.matches.clone();
        if matches.is_empty() {
            return;
        }
        editor.update(cx, |e, cx| {
            let buffer = &e.document.read(cx).buffer;
            let text = query.options.regex.then(|| buffer.text());
            let edits: Vec<(Range<usize>, String)> = matches
                .iter()
                .map(|m| {
                    let with = match &text {
                        None => replacement.clone(),
                        Some(text) => {
                            let bytes = buffer.char_to_byte(m.start)..buffer.char_to_byte(m.end);
                            query.replacement_for_bytes(text, bytes, &replacement)
                        }
                    };
                    (m.clone(), with)
                })
                .collect();
            e.replace_ranges(edits, cx);
        });
    }

    fn toggle(&mut self, which: Toggle, cx: &mut Context<Self>) {
        match which {
            Toggle::Case => self.case_sensitive = !self.case_sensitive,
            Toggle::Word => self.whole_word = !self.whole_word,
            Toggle::Regex => self.regex = !self.regex,
        }
        self.search(SearchFrom::Next, cx);
    }

    fn toggle_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host != Host::Editor {
            return;
        }
        self.replace_shown = !self.replace_shown;
        if !self.replace_shown && self.replace.read(cx).is_focused(window) {
            let handle = self.find.read(cx).focus_handle(cx);
            handle.focus(window, cx);
        }
        self.reserve_editor_space(cx);
        cx.notify();
    }

    fn on_find_input(&mut self, _: Entity<TextInput>, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Changed => {
                self.history.stop();
                self.edited_query(cx);
            }
            InputEvent::Submit { shift } => self.step(!shift, cx),
            InputEvent::Cancel => self.close(cx),
            InputEvent::Tab { shift } => self.tab_from_field(!shift, cx),
        }
    }

    fn edited_query(&mut self, cx: &mut Context<Self>) {
        self.search(SearchFrom::Query, cx);
        cx.emit(FindBarEvent::Changed);
    }

    fn remember_query(&mut self, cx: &App) {
        if self.error.is_none() && self.history.shown().is_none() {
            self.history.record(self.find.read(cx).text());
        }
    }

    fn history_step(&mut self, older: bool, cx: &mut Context<Self>) {
        let text = if older {
            self.history.older(self.find.read(cx).text())
        } else {
            self.history.newer()
        };
        if let Some(text) = text {
            self.find
                .update(cx, |field, cx| field.set_text_at_end(text, cx));
            self.edited_query(cx);
        }
    }

    fn query_field(&self, cx: &Context<Self>) -> Div {
        div()
            .key_context("FindQuery")
            .on_action(
                cx.listener(|bar, _: &GoToPrevHistoryItem, _, cx| bar.history_step(true, cx)),
            )
            .on_action(
                cx.listener(|bar, _: &GoToNextHistoryItem, _, cx| bar.history_step(false, cx)),
            )
            .min_w_0()
            .h_full()
            .child(self.find.clone())
    }

    fn on_replace_input(
        &mut self,
        _: Entity<TextInput>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => {}
            InputEvent::Submit { shift: false } => self.replace_one(cx),
            InputEvent::Submit { shift: true } => self.replace_all(cx),
            InputEvent::Cancel => self.close(cx),
            InputEvent::Tab { shift } => self.tab_from_field(!shift, cx),
        }
    }

    /// The bar's Tab stops in Fleet's order (the `find-tab` scene): the find
    /// field, the replace field when shown, ↑, ↓, the three toggles, the
    /// close box and the chevron, round and round; Replace and Replace All
    /// are not stops. The tui skin's bar keeps Tab between its fields.
    fn stops(&self, cx: &App) -> Vec<Stop> {
        let mut stops = vec![Stop::Find];
        if self.replace_shown {
            stops.push(Stop::Replace);
        }
        if Skin::current(cx) != Skin::Tui {
            stops.extend([
                Stop::Prev,
                Stop::Next,
                Stop::Case,
                Stop::Word,
                Stop::Regex,
                Stop::Close,
            ]);
            if self.host == Host::Editor {
                stops.push(Stop::Chevron);
            }
        }
        stops
    }

    pub(crate) fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focused_stop(window, cx).is_some()
    }

    fn focused_stop(&self, window: &Window, cx: &App) -> Option<Stop> {
        if self.find.read(cx).is_focused(window) {
            Some(Stop::Find)
        } else if self.replace.read(cx).is_focused(window) {
            Some(Stop::Replace)
        } else if self.focus_handle.is_focused(window) {
            Some(self.button)
        } else {
            None
        }
    }

    /// The button drawing the focus ring, if one holds the focus.
    fn focused_button(&self, window: &Window) -> Option<Stop> {
        self.focus_handle.is_focused(window).then_some(self.button)
    }

    fn move_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let stops = self.stops(cx);
        let n = stops.len();
        let at = self
            .focused_stop(window, cx)
            .and_then(|s| stops.iter().position(|t| *t == s));
        let next = match at {
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => 0,
        };
        match stops[next] {
            Stop::Find => self.find.read(cx).focus_handle(cx).focus(window, cx),
            Stop::Replace => self.replace.read(cx).focus_handle(cx).focus(window, cx),
            button => {
                self.button = button;
                self.focus_handle.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn tab_from_field(&self, forward: bool, cx: &mut Context<Self>) {
        let Some(window) = self.window else { return };
        let bar = cx.entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                bar.update(cx, |bar, cx| {
                    if bar.is_focused(window, cx) {
                        bar.move_focus(forward, window, cx);
                    }
                })
            });
        });
    }

    fn on_tab(&mut self, _: &FindBarTab, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(true, window, cx);
    }

    fn on_back_tab(&mut self, _: &FindBarBackTab, window: &mut Window, cx: &mut Context<Self>) {
        self.move_focus(false, window, cx);
    }

    /// Space on a focused button: what a click does.
    fn on_press(&mut self, _: &FindBarPress, window: &mut Window, cx: &mut Context<Self>) {
        self.press(self.button, window, cx);
    }

    fn press(&mut self, button: Stop, window: &mut Window, cx: &mut Context<Self>) {
        match button {
            Stop::Prev => self.step(false, cx),
            Stop::Next => self.step(true, cx),
            Stop::Case => self.toggle(Toggle::Case, cx),
            Stop::Word => self.toggle(Toggle::Word, cx),
            Stop::Regex => self.toggle(Toggle::Regex, cx),
            Stop::Close => self.close(cx),
            Stop::Chevron => self.toggle_replace(window, cx),
            Stop::Find | Stop::Replace => {}
        }
    }

    /// Fleet's Enter on a focused button neither presses it nor reaches the
    /// editor.
    fn on_enter(&mut self, _: &FindBarEnter, _: &mut Window, _: &mut Context<Self>) {}

    fn on_cancel(&mut self, _: &FindBarCancel, _: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
    }

    /// The node holding the focus for the buttons, with their keys. It is
    /// not an ancestor of the fields, so Space still types in them.
    fn focus_node(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .track_focus(&self.focus_handle)
            .key_context("FindBarButton")
            .on_action(cx.listener(Self::on_tab))
            .on_action(cx.listener(Self::on_back_tab))
            .on_action(cx.listener(Self::on_press))
            .on_action(cx.listener(Self::on_enter))
            .on_action(cx.listener(Self::on_cancel))
    }

    fn tally(&self) -> (Option<usize>, usize) {
        match self.host {
            Host::Editor => (self.current, self.matches.len()),
            Host::Terminal | Host::Diff | Host::Grid => self.tally,
        }
    }

    fn counter(&self, cx: &App, normal: Hsla) -> (Option<SharedString>, Hsla) {
        let danger = cx.global::<Theme>().text_dangerous;
        if let Some(error) = &self.error {
            return (Some(error.clone().into()), danger);
        }
        match self.tally() {
            (_, 0) if self.find.read(cx).is_empty() => (None, normal),
            (_, 0) => (Some("0/0".into()), danger),
            (Some(i), n) => (Some(format!("{}/{}", i + 1, n).into()), normal),
            (None, n) => (Some(format!("{n}").into()), normal),
        }
    }
}

pub(crate) fn search_buffer(
    buffer: &weep_text::Buffer,
    query: Result<Query, String>,
) -> (SearchMatches, Option<String>) {
    match query {
        Ok(query) => (query.find_in(buffer).into(), None),
        Err(msg) => (SearchMatches::default(), (!msg.is_empty()).then_some(msg)),
    }
}

pub(crate) fn match_at(
    matches: &[Range<usize>],
    selection: &Range<usize>,
    touching_only: bool,
) -> Option<usize> {
    let i = matches.partition_point(|m| m.end < selection.start);
    let Some(hit) = matches.get(i) else {
        return (!touching_only && !matches.is_empty()).then_some(0);
    };
    if hit.end == selection.start && matches.get(i + 1) == Some(selection) {
        return Some(i + 1);
    }
    (!touching_only || hit.start <= selection.start).then_some(i)
}

pub(crate) fn next_match(
    matches: &[Range<usize>],
    current: Option<usize>,
    origin: usize,
    forward: bool,
) -> Option<usize> {
    let n = matches.len();
    (n != 0).then(|| match current {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None => step_from(matches, origin, forward),
    })
}

/// The first step from no current match: the first match at or after the
/// caret going forward (round to the first), the last before it going back
/// (round to the last).
fn step_from(matches: &[Range<usize>], origin: usize, forward: bool) -> usize {
    if forward {
        let i = matches.partition_point(|m| m.start < origin);
        if i == matches.len() {
            0
        } else {
            i
        }
    } else {
        matches
            .partition_point(|m| m.end <= origin)
            .checked_sub(1)
            .unwrap_or(matches.len().saturating_sub(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggle {
    Case,
    Word,
    Regex,
}

/// A Tab stop of the bar: its two fields and its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Find,
    Replace,
    Prev,
    Next,
    Case,
    Word,
    Regex,
    Close,
    Chevron,
}

fn bar_icon(
    id: &'static str,
    path: &'static str,
    stop: Stop,
    focused: bool,
    enabled: bool,
    theme: &Theme,
    m: &Metrics,
) -> Stateful<Div> {
    let color = match stop {
        _ if !enabled => theme.text_disabled,
        Stop::Chevron => theme.icon_secondary,
        _ => theme.icon_primary,
    };
    let inset = (m.find_bar_focus_ring - m.icon_size) / 2.;
    div()
        .id(id)
        .relative()
        .size(px(m.icon_size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3. * m.zoom))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(theme.ghost_hovered))
                .active(|s| s.bg(theme.ghost_pressed))
        })
        .child(icon(path, m.icon_size, color))
        .when(focused, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(-inset))
                    .left(px(-inset))
                    .size(px(m.find_bar_focus_ring))
                    .rounded(px(m.button_radius))
                    .border_1()
                    .border_color(theme.ghost_focus_border),
            )
        })
}

fn separator(theme: &Theme, m: &Metrics, stroke: gpui::Pixels) -> Div {
    div()
        .w(stroke)
        .h(px(m.find_bar_separator_height))
        .flex_shrink_0()
        .bg(theme.separator)
}

/// The focus ring sits outside the field so it never shifts its contents.
fn frame(focused: bool, width: f32, border: gpui::Pixels, theme: &Theme, m: &Metrics) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(px(m.input_radius))
        .bg(theme.input_bg)
        .border(border)
        .map(|d| {
            if focused {
                // The ring as a border outside the field's (a 0-blur shadow
                // paints nothing under wgpu, M10 pass); the field stays clear.
                d.relative().border_color(theme.input_focus_border).child(
                    crate::dialog::focus_ring(
                        border,
                        m.focus_outline,
                        m.input_radius,
                        theme.input_focus_outline,
                    ),
                )
            } else {
                d.border_color(theme.input_border)
            }
        })
}

struct FindLayout {
    width: f32,
    right: f32,
    stacked: bool,
    floating: bool,
}

impl FindLayout {
    fn inset(&self, height: f32, line: f32, replace: bool, m: &Metrics) -> f32 {
        let band = find_band(self.stacked, replace, m);
        if height >= band + line {
            band
        } else {
            0.
        }
    }

    fn outside_diff(&self, height: f32, m: &Metrics) -> bool {
        let first = m.diff_card_header + m.diff_strip + m.diff_row + 2. * m.diff_card_padding;
        self.floating || self.inset(height, first, false, m) == 0.
    }

    fn fit(w: f32, h: f32, host: Host, replace: bool, editor_gutter: f32, m: &Metrics) -> Self {
        let (natural, right, left) = if host == Host::Editor {
            (
                m.find_bar_width,
                editor_gutter + m.editor_find_pad,
                m.icon_size + m.find_bar_chevron_gap,
            )
        } else {
            let check = if host == Host::Diff {
                m.diff_card_inset + m.diff_card_check_x + m.checkbox + m.diff_count_gap
            } else {
                0.
            };
            (m.find_bar_detached_width, m.find_bar_detached_right, check)
        };
        let available = w - left - m.find_bar_cover_left - right;
        let controls = 3. * (m.icon_size + m.find_bar_toggle)
            + m.find_bar_pad_left
            + m.find_bar_pad_right
            + 2. * m.input_focus_border
            + 2. * m.find_bar_toggle_gap
            + 2. * if host == Host::Editor { m.zoom } else { 1. };
        let gaps = m.find_bar_counter_gap
            + m.find_bar_arrow_gap
            + m.find_bar_separator_gap_right
            + m.find_bar_separator_gap_left
            + 2. * m.find_bar_close_gap;
        let inline = controls + gaps + 4. * m.find_bar_height;
        let stacked = available < inline && h >= find_band(true, replace, m) + m.find_bar_height;
        let minimum = if stacked {
            controls.max(5. * m.find_bar_height)
        } else {
            inline
        };
        Self {
            width: available.clamp(minimum, natural),
            right,
            stacked,
            floating: available < minimum,
        }
    }
}

fn replace_cover(radius: f32, background: Hsla) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // The left edge turns in under the chevron. The right edge
            // continues straight from the search row.
            let cover = Piece {
                left: skin::snap(window, bounds.left().into()),
                right: skin::snap(window, bounds.right().into()),
                convex: [0., 0., radius, radius],
                concave: [radius, 0., 0., 0.],
            };
            crate::editor::paint_selection_piece(
                &cover,
                bounds.top(),
                bounds.size.height,
                background,
                window,
            );
        },
    )
    .absolute()
    .inset_0()
}

fn find_band(stacked: bool, replace: bool, m: &Metrics) -> f32 {
    let extra = if stacked { m.find_bar_height } else { 0. };
    let replace_row = if replace {
        m.find_bar_row_gap + m.find_bar_height + extra
    } else {
        0.
    };
    m.find_bar_push + extra + replace_row
}

pub(crate) fn diff_bar_space(bounds: gpui::Size<gpui::Pixels>, m: &Metrics) -> (f32, f32) {
    let h = bounds.height.into();
    let layout = FindLayout::fit(bounds.width.into(), h, Host::Diff, false, 0., m);
    if layout.outside_diff(h, m) {
        (0., 0.)
    } else {
        (
            layout.width + layout.right + m.find_bar_cover_left,
            find_band(layout.stacked, false, m),
        )
    }
}

pub(crate) fn terminal_bar_height(bounds: gpui::Size<gpui::Pixels>, m: &Metrics) -> f32 {
    let layout = FindLayout::fit(
        bounds.width.into(),
        bounds.height.into(),
        Host::Terminal,
        false,
        0.,
        m,
    );
    m.find_bar_height * if layout.stacked { 2. } else { 1. }
}

pub(crate) fn grid_bar_height(m: &Metrics) -> f32 {
    m.find_bar_cover_top + m.find_bar_height + m.find_bar_cover_bottom
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.is_open() {
            return div().into_any_element();
        }
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let bar = cx.entity();
        gpui::container_query(move |size, window, cx| {
            bar.update(cx, |bar, cx| bar.fields(size, window, cx))
        })
        .absolute()
        .top_0()
        .left_0()
        .into_any_element()
    }
}

impl FindBar {
    // The editor renders before the bar's container query. Reserve the new
    // height now so its badge moves in the same frame as the fields.
    fn reserve_editor_space(&self, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else {
            return;
        };
        if Skin::current(cx) != Skin::Tui {
            let size = editor.read(cx).eval_view_bounds().size;
            let m = *cx.global::<Metrics>();
            self.layout_bar(size, &m, cx);
        }
    }

    fn layout_bar(
        &self,
        size: gpui::Size<gpui::Pixels>,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> (FindLayout, bool) {
        let height = size.height.into();
        let gutter = self
            .editor
            .as_ref()
            .map_or(0., |e| e.read(cx).overlay_gutter(cx));
        let layout = FindLayout::fit(
            size.width.into(),
            height,
            self.host,
            self.replace_shown,
            gutter,
            m,
        );
        let outside = if let Some(editor) = &self.editor {
            let line = editor.read(cx).line_height();
            let inset = layout.inset(height, line.into(), self.replace_shown, m);
            editor.update(cx, |e, cx| {
                e.set_find_inset(px(inset), self.current.is_some(), cx)
            });
            inset == 0.
        } else if self.host == Host::Grid {
            height + 1. < grid_bar_height(m)
        } else {
            self.host == Host::Diff && layout.outside_diff(height, m)
        };
        (layout, outside)
    }

    fn fields(
        &self,
        size: gpui::Size<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.global::<Theme>().clone();
        let mut m = if self.host == Host::Diff {
            crate::diff_view::view_metrics(window, cx).0
        } else {
            *cx.global::<Metrics>()
        };
        if self.host == Host::Grid {
            m.find_bar_top = m.find_bar_cover_top;
            m.find_bar_detached_right = m.find_bar_cover_left;
        }
        let (layout, outside) = self.layout_bar(size, &m, cx);
        let field_width = layout.width;
        let editor_field = self.host == Host::Editor;
        let field_frame = |focused| {
            let border = if editor_field {
                px(m.control_border_at(window.scale_factor()))
            } else if focused {
                crate::theme::device_line(window, m.input_focus_border)
            } else {
                px(1.)
            };
            // Fleet measures the text inset from the outside of the border.
            let pad = if editor_field {
                (window.pixel_snap(px(m.find_bar_pad_left)) - border).max(px(0.))
            } else {
                px(m.find_bar_pad_left)
            };
            frame(focused, field_width, border, &theme, &m).pl(pad)
        };
        let stroke = if editor_field {
            crate::theme::device_line(window, m.zoom)
        } else {
            px(1.)
        };
        let entity = cx.entity();
        let find_focused = self.find.read(cx).is_focused(window);
        let replace_focused = self.replace.read(cx).is_focused(window);
        let ring = self.focused_button(window);
        // Fleet keeps the find field's focus border while a button inside it
        // holds the focus; the chevron sits outside the field.
        let find_frame_focused = find_focused || ring.is_some_and(|b| b != Stop::Chevron);
        let (counter, counter_color) = self.counter(cx, theme.text_tertiary);
        let has_matches = self.tally().1 > 0;
        let toggle =
            |id: &'static str, glyph: &'static str, on: bool, which: Toggle, stop: Stop| {
                let entity = entity.clone();
                let hint = match which {
                    Toggle::Case => "Match Case",
                    Toggle::Word => "Match Words",
                    Toggle::Regex => "Use Regex",
                };
                crate::search_tool::toggle_button(id, glyph, on, &theme, &m)
                    .tooltip(Tooltip::text(hint))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .when(ring == Some(stop), |d| {
                        d.border_color(if on {
                            theme.toggle_on_focus_border
                        } else {
                            theme.toggle_off_focus_border
                        })
                    })
                    .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.toggle(which, cx)))
            };
        let counter = if self.host == Host::Grid
            && self.error.is_none()
            && field_width >= m.find_bar_detached_width
        {
            counter.map(|c| SharedString::from(format!("Page · {c}")))
        } else {
            counter
        };
        let button = |id, path, stop, tip: &'static str| {
            let enabled = has_matches || !matches!(stop, Stop::Prev | Stop::Next);
            let entity = entity.clone();
            bar_icon(id, path, stop, ring == Some(stop), enabled, &theme, &m)
                .tooltip(Tooltip::text(tip))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .when(enabled, |d| {
                    d.on_click(move |_, window, cx| {
                        entity.update(cx, |bar, cx| bar.press(stop, window, cx))
                    })
                })
        };
        let chevron = (self.host == Host::Editor).then(|| {
            let path = if self.replace_shown {
                "expui/general/chevronDown"
            } else {
                "expui/general/chevronRight"
            };
            button("find-toggle-replace", path, Stop::Chevron, "Toggle Replace")
                .mr(px(m.find_bar_chevron_gap))
        });
        let up = button(
            "find-prev",
            "weep/arrow-up",
            Stop::Prev,
            "Previous Occurrence",
        );
        let down = button(
            "find-next",
            "weep/arrow-down",
            Stop::Next,
            "Next Occurrence",
        );
        let close = button("find-close", "expui/general/close", Stop::Close, "Close");
        let input = self.query_field(cx).flex_1();
        let query = |row: Div| {
            row.child(input).children(counter.map(|c| {
                // Tabular figures, as Fleet's: its "1/8" has Inter's
                // `one.tf` (6.5 of ink against the default 4; seventeenth
                // pass), and the counter keeps its width as it counts.
                div()
                    .flex_shrink_0()
                    .whitespace_nowrap()
                    .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![(
                        "tnum".into(),
                        1,
                    )])))
                    .text_color(counter_color)
                    .max_w(gpui::relative(0.5))
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(c)
            }))
        };
        let gap = |w| div().w(px(w));
        let buttons = |row: Div| {
            row.child(gap(m.find_bar_counter_gap))
                .child(up)
                .child(gap(m.find_bar_arrow_gap))
                .child(down)
                .child(gap(m.find_bar_close_gap))
                .child(separator(&theme, &m, stroke))
                .child(gap(m.find_bar_separator_gap_right))
                .child(toggle(
                    "find-case",
                    "weep/match-case",
                    self.case_sensitive,
                    Toggle::Case,
                    Stop::Case,
                ))
                .child(gap(m.find_bar_toggle_gap))
                .child(toggle(
                    "find-word",
                    "weep/whole-word",
                    self.whole_word,
                    Toggle::Word,
                    Stop::Word,
                ))
                .child(gap(m.find_bar_toggle_gap))
                .child(toggle(
                    "find-regex",
                    "weep/regex",
                    self.regex,
                    Toggle::Regex,
                    Stop::Regex,
                ))
                .child(gap(m.find_bar_separator_gap_left))
                .child(separator(&theme, &m, stroke))
                .child(gap(m.find_bar_close_gap))
                .child(close)
        };
        let field = field_frame(find_frame_focused).pr(px(m.find_bar_pad_right));
        let row = || div().flex().min_w_0().items_center();
        let pair = |frame: Div, input: Div, buttons: Div| {
            let line = px(m.find_bar_height);
            if layout.stacked {
                frame
                    .flex_col()
                    .h(line * 2.)
                    .child(input.w_full().flex_1())
                    .child(buttons.max_w_full().flex_1())
            } else {
                frame
                    .h(line)
                    .child(input.flex_1().h_full())
                    .child(buttons.flex_shrink_0().h_full())
            }
        };
        let find_row = div()
            .flex()
            .items_start()
            .children(chevron.map(|c| c.mt(px((m.find_bar_height - m.icon_size) / 2.))))
            .child(pair(field, query(row()), buttons(row())));
        let replace_row = self.replace_shown.then(|| {
            let editable = self.replace_target(cx).is_some();
            let button = |id: &'static str,
                          label: &'static str,
                          enabled,
                          action: fn(&mut Self, &mut Context<Self>)| {
                let entity = entity.clone();
                div()
                    .id(id)
                    .h(px(m.button_height))
                    .px(px(m.find_bar_replace_button_pad_x))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .rounded(px(m.button_radius))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.button_secondary_text_disabled)
                    .when(!editable, |d| {
                        d.tooltip(Tooltip::text(crate::file_states::READ_ONLY_TEXT))
                    })
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .when(editable && enabled, |d| {
                        d.cursor_pointer()
                            .text_color(theme.button_secondary_text)
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .active(|s| s.bg(theme.ghost_pressed))
                            .on_click(move |_, _, cx| entity.update(cx, action))
                    })
                    .child(label)
            };
            let frame = field_frame(replace_focused)
                .pr(px(m.find_bar_pad_right - m.find_bar_replace_button_pad_x));
            let buttons = row()
                .child(button(
                    "replace-one",
                    "Replace",
                    self.current.is_some(),
                    Self::replace_one,
                ))
                .child(button(
                    "replace-all",
                    "Replace All",
                    has_matches,
                    Self::replace_all,
                ));
            pair(
                frame,
                row().child(div().size_full().child(self.replace.clone())),
                buttons,
            )
        });
        let bar = div()
            .id("find-bar")
            .when_some(self.error.clone(), |d, error| {
                d.tooltip(Tooltip::text(error))
            })
            .flex()
            .flex_col()
            .items_end()
            .map(|d| theme.ui_text(d))
            .text_color(theme.text_primary)
            .child(self.focus_node(cx));
        let popup = layout.floating || outside;
        let embedded = editor_field && !popup;
        let bar = if embedded {
            let pad = px(m.editor_find_pad);
            let gap = window.pixel_snap(px(m.find_bar_row_gap));
            let half_gap = window.pixel_snap(gap / 2.);
            let width = field_width + m.find_bar_cover_left + m.icon_size + m.find_bar_chevron_gap;
            let search = find_row
                .w(px(width) + pad)
                .justify_end()
                .pr(pad)
                .pt(pad)
                .pb(if self.replace_shown { half_gap } else { pad })
                .bg(theme.island_background)
                .rounded(px(m.editor_overlay_radius))
                .when(replace_row.is_some(), |d| d.rounded_br(px(0.)))
                .occlude();
            bar.child(search).children(replace_row.map(|field| {
                div()
                    .relative()
                    .px(pad)
                    .pt(gap - half_gap)
                    .pb(pad)
                    .occlude()
                    .child(replace_cover(
                        m.editor_overlay_radius,
                        theme.island_background,
                    ))
                    .child(field)
            }))
        } else {
            bar.pt(px(m.find_bar_cover_top))
                .pl(px(m.find_bar_cover_left))
                .pb(px(m.find_bar_cover_bottom))
                .bg(theme.island_background)
                .occlude()
                .child(find_row)
                .children(replace_row.map(|row| row.mt(px(m.find_bar_row_gap))))
        };
        let (top, right) = if embedded {
            (
                px(m.find_bar_top - m.editor_find_pad),
                px(layout.right - m.editor_find_pad),
            )
        } else {
            (px(m.find_bar_top - m.find_bar_cover_top), px(layout.right))
        };
        if popup {
            use gpui::{anchored, deferred, Anchor, AnchoredPositionMode};
            let popup = anchored().position_mode(AnchoredPositionMode::Local);
            let popup = if outside {
                let edge = if self.host == Host::Grid {
                    Anchor::BottomRight
                } else {
                    Anchor::TopRight
                };
                popup
                    .anchor(Anchor::BottomRight)
                    .attach(gpui::Bounds::new(point(px(0.), px(0.)), size), edge)
                    .offset(point(-right, px(0.)))
            } else {
                popup
                    .anchor(Anchor::TopRight)
                    .position(point(size.width - right, top))
            };
            div()
                .size_full()
                .child(deferred(
                    popup
                        .snap_to_window_with_margin(px(m.find_bar_cover_left))
                        .child(
                            bar.pr(px(m.find_bar_cover_left))
                                .py(px(m.find_bar_cover_left))
                                .rounded(px(m.popup_radius))
                                .bg(theme.popup_bg)
                                .border_1()
                                .border_color(theme.popup_border)
                                .shadow_md(),
                        ),
                ))
                .into_any_element()
        } else {
            div()
                .size_full()
                .child(bar.absolute().top(top).right(right))
                .into_any_element()
        }
    }
}

// ---- the tui skin ---------------------------------------------------------------

impl FindBar {
    /// The rows the bar takes at the bottom of the editor's island in the
    /// tui skin, its rule included: 0 closed, 2, or 3 with the replace row.
    /// The rule is the second of them counted up from the frame's bottom
    /// edge plus the replace row (`Edges::rules_from_bottom`).
    pub fn tui_rows(&self) -> usize {
        if self.is_open() {
            2 + usize::from(self.replace_shown)
        } else {
            0
        }
    }

    /// The command line (`docs/tui-skin.md`, Find / replace bar): a rule
    /// across the island, then `/ query  [Aa] [W] [.*] [↪]  3/17  ↑ ↓ ×`
    /// and, with replace, `↪ text  [ Replace ] [ All ]`; at the bottom of
    /// the editor's body, which the bar is laid over.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let entity = cx.entity();
        let find_focused = self.find.read(cx).is_focused(window);
        let replace_focused = self.replace.read(cx).is_focused(window);
        let (counter, counter_color) = self.counter(cx, theme.text_secondary);
        let counter = skin::fit_text(counter.as_deref().unwrap_or_default(), 24);
        let toggle = |label: &'static str, on: bool, which: Option<Toggle>, ix: u64| {
            let entity = entity.clone();
            tui_toggle(
                ElementId::NamedInteger("find-option".into(), ix),
                label,
                on,
                &theme,
                cell,
            )
            .on_click(move |_, window, cx| {
                entity.update(cx, |this, cx| match which {
                    Some(which) => this.toggle(which, cx),
                    None => this.toggle_replace(window, cx),
                })
            })
            .into_any_element()
        };
        let mark =
            |id: &'static str, glyph: &'static str, f: fn(&mut FindBar, &mut Context<FindBar>)| {
                let entity = entity.clone();
                div()
                    .id(id)
                    .w(cell.cols(1))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(theme.text_secondary)
                    .hover(|s| s.bg(theme.list_bg_hovered).text_color(theme.text_primary))
                    .on_click(move |_, _, cx| entity.update(cx, f))
                    .child(glyph)
                    .into_any_element()
            };
        let find_row = tui_input_row(
            "/",
            find_focused,
            self.query_field(cx).w_full(),
            vec![
                tui_gap(cell, 1),
                toggle("Aa", self.case_sensitive, Some(Toggle::Case), 0),
                tui_gap(cell, 1),
                toggle("W", self.whole_word, Some(Toggle::Word), 1),
                tui_gap(cell, 1),
                toggle(".*", self.regex, Some(Toggle::Regex), 2),
            ]
            .into_iter()
            .chain(
                (self.host == Host::Editor)
                    .then(|| [tui_gap(cell, 1), toggle("↪", self.replace_shown, None, 3)])
                    .into_iter()
                    .flatten(),
            )
            .chain([
                tui_gap(cell, 2),
                div()
                    .flex_shrink_0()
                    .w(cell.cols(Cell::text_cols(&counter)))
                    .whitespace_nowrap()
                    .text_color(counter_color)
                    .child(SharedString::from(counter))
                    .into_any_element(),
                tui_gap(cell, 2),
                mark("find-prev", "↑", |this, cx| this.step(false, cx)),
                tui_gap(cell, 1),
                mark("find-next", "↓", |this, cx| this.step(true, cx)),
                tui_gap(cell, 1),
                mark("find-close", "×", |this, cx| this.close(cx)),
                tui_gap(cell, 1),
            ])
            .collect(),
            &theme,
            cell,
        );
        let replace_row = self.replace_shown.then(|| {
            let one = entity.clone();
            let all = entity.clone();
            tui_input_row(
                "↪",
                replace_focused,
                self.replace.clone(),
                vec![
                    tui_gap(cell, 1),
                    skin::button("replace-one", "Replace", false, &theme, cell)
                        .on_click(move |_, _, cx| one.update(cx, |this, cx| this.replace_one(cx)))
                        .into_any_element(),
                    tui_gap(cell, 1),
                    skin::button("replace-all", "All", false, &theme, cell)
                        .on_click(move |_, _, cx| all.update(cx, |this, cx| this.replace_all(cx)))
                        .into_any_element(),
                    tui_gap(cell, 1),
                ],
                &theme,
                cell,
            )
        });
        // The island's frame is focused while one of the bar's fields is.
        let line = if find_focused || replace_focused {
            theme.border_focused
        } else {
            theme.border
        };
        let rule = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let t = skin::stroke(window, &m);
                let y = skin::snap(window, f32::from(bounds.origin.y) + cell.h / 2.) - t / 2.;
                window.paint_quad(gpui::fill(
                    gpui::Bounds::new(
                        point(bounds.origin.x, px(y)),
                        gpui::size(bounds.size.width, px(t)),
                    ),
                    line,
                ));
            },
        )
        .w_full()
        .h(px(cell.h))
        .flex_shrink_0();
        div()
            .id("find-bar")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(cell.rows(self.tui_rows()))
            .flex()
            .flex_col()
            .bg(theme.island_background)
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .text_color(theme.text_primary)
            // The bar sits over the text; clicks on it must not reach the editor.
            .occlude()
            .child(self.focus_node(cx))
            .child(rule)
            .child(find_row)
            .children(replace_row)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{match_at, step_from, FindLayout, Host, Metrics};

    #[test]
    fn a_diff_find_bar_must_leave_room_for_the_entire_first_line() {
        let mut m = Metrics::at(1.5);
        m.diff_row = 48.;
        let layout = FindLayout::fit(1140., 450., Host::Diff, false, 0., &m);
        let band = super::find_band(layout.stacked, false, &m);
        let min = band + m.diff_card_header + m.diff_strip + m.diff_row + 2. * m.diff_card_padding;
        assert!(layout.outside_diff(min - 1., &m));
        assert!(!layout.outside_diff(min, &m));
    }

    #[test]
    fn search_in_a_split_comparison_never_covers_the_first_diff_row() {
        for z in [0.8, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(z);
            let short = FindLayout::fit(505. * z, 86. * z, Host::Diff, false, 0., &m);
            assert!(short.outside_diff(86. * z, &m));
            let small = FindLayout::fit(125. * z, 174. * z, Host::Diff, false, 0., &m);
            assert!(small.outside_diff(174. * z, &m));
            let stacked = FindLayout::fit(236. * z, 220. * z, Host::Diff, false, 0., &m);
            assert!(stacked.stacked && !stacked.outside_diff(220. * z, &m));
            assert!(stacked.width + stacked.right + m.find_bar_cover_left + m.checkbox < 236. * z);
        }
    }
    #[test]
    fn find_keeps_the_query_and_controls_in_a_narrow_editor() {
        let m = super::Metrics::at(1.55);
        let gutter = crate::editor::overlay_gutter(&m, false);
        let bar = FindLayout::fit(301., 321., Host::Editor, true, gutter, &m);
        assert!(bar.stacked);
        assert!(
            bar.width + bar.right + m.find_bar_cover_left + m.icon_size + m.find_bar_chevron_gap
                <= 301.01
        );
        assert!(
            bar.width
                >= 3. * (m.icon_size + m.find_bar_toggle)
                    + m.find_bar_pad_left
                    + m.find_bar_pad_right
        );
    }

    #[test]
    fn find_leaves_a_line_to_read_below_the_bar() {
        let m = super::Metrics::at(2.);
        let gutter = crate::editor::overlay_gutter(&m, false);
        let short = FindLayout::fit(388., 222., Host::Editor, true, gutter, &m);
        assert!(!short.stacked);
        assert!(short.floating);
        let tall = FindLayout::fit(388., 680., Host::Editor, true, gutter, &m);
        assert!(tall.stacked);
        assert!(!tall.floating);
    }

    #[test]
    fn a_short_pane_leaves_a_full_text_line_even_when_find_fits_across() {
        let m = super::Metrics::at(1.55);
        for replace in [true, false] {
            let gutter = crate::editor::overlay_gutter(&m, false);
            let bar = FindLayout::fit(820., 89., Host::Editor, replace, gutter, &m);
            assert!(!bar.stacked);
            assert_eq!(bar.inset(89., 40., replace, &m), 0.);
            let full = super::find_band(false, replace, &m);
            assert_eq!(bar.inset(full + 40., 40., replace, &m), full);
        }
    }

    #[test]
    fn both_find_rows_clear_the_scrollbar_and_its_marks() {
        for style in ["fleet", "wide", "vscode"] {
            let settings =
                weep_settings::Settings::parse(&format!(r#"{{"weep.scrollbar.thumb":"{style}"}}"#))
                    .unwrap();
            for z in [0.8, 1., 1.1, 1.15, 1.25, 1.5, 1.75, 2.] {
                let m = Metrics::for_settings(z, &settings);
                let zone = crate::scrollbar::zone(m.scrollbar_thumb, &m);
                for git in [false, true] {
                    let gutter = crate::editor::overlay_gutter(&m, git);
                    let expected = if git {
                        16.
                    } else if style == "fleet" {
                        12.
                    } else {
                        14.
                    };
                    assert!((gutter - expected * z).abs() < 0.001);
                    assert!(gutter >= zone && gutter >= m.scrollbar_mark_width);
                    for width in [245., 380., 740.] {
                        let fit = |replace| {
                            FindLayout::fit(width * z, 350. * z, Host::Editor, replace, gutter, &m)
                        };
                        let (find, both) = (fit(false), fit(true));
                        assert!(!find.floating && !both.floating);
                        assert_eq!(find.right, gutter + m.editor_find_pad);
                        assert_eq!(
                            (both.right, both.width, both.stacked),
                            (find.right, find.width, find.stacked)
                        );
                        let left = m.find_bar_cover_left + m.icon_size + m.find_bar_chevron_gap;
                        assert!(left + both.width + both.right <= width * z + 0.001);
                        let row = m.find_bar_height * if both.stacked { 2. } else { 1. };
                        let delta = both.inset(350. * z, 22. * z, true, &m)
                            - find.inset(350. * z, 22. * z, false, &m);
                        assert!((delta - row - m.find_bar_row_gap).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn wide_bars_keep_the_measured_field_and_right_gutter() {
        use super::{FindLayout, Host, Metrics};
        for z in [0.8, 1., 1.1, 1.2, 1.55, 2.] {
            let m = Metrics::at(z);
            for (host, width, right) in [
                (Host::Editor, m.find_bar_width, 16. * z),
                (
                    Host::Terminal,
                    m.find_bar_detached_width,
                    m.find_bar_detached_right,
                ),
            ] {
                let gutter = crate::editor::overlay_gutter(&m, false);
                let bar = FindLayout::fit(550. * z, 350. * z, host, false, gutter, &m);
                assert_eq!((bar.width, bar.right), (width, right));
                assert!(!bar.stacked && !bar.floating);
            }
        }
    }

    #[test]
    fn an_exact_selection_beats_the_match_ending_at_its_start() {
        let matches = [0..1, 1..2, 2..3];
        for opening in [true, false] {
            assert_eq!(match_at(&matches, &(1..2), opening), Some(1));
            assert_eq!(match_at(&matches, &(1..1), opening), Some(0));
            assert_eq!(match_at(&matches, &(1..3), opening), Some(0));
        }
    }

    #[test]
    fn reopening_seats_only_a_touched_match() {
        let matches = vec![10..16, 30..36, 50..56];
        assert_eq!(match_at(&matches, &(16..16), true), Some(0));
        assert_eq!(match_at(&matches, &(30..30), true), Some(1));
        assert_eq!(match_at(&matches, &(0..0), true), None);
        assert_eq!(match_at(&matches, &(40..40), true), None);
        assert_eq!(match_at(&matches, &(40..40), false), Some(2));
        assert_eq!(match_at(&matches, &(60..60), false), Some(0));
        assert_eq!(match_at(&[], &(0..0), false), None);
    }

    #[test]
    fn the_first_step_goes_from_the_caret() {
        let matches = vec![10..16, 30..36, 50..56];
        assert_eq!(step_from(&matches, 20, true), 1);
        assert_eq!(step_from(&matches, 20, false), 0);
        assert_eq!(step_from(&matches, 60, true), 0);
        assert_eq!(step_from(&matches, 5, false), 2);
    }
}
