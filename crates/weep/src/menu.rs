//! Context menus and the main menu: Fleet's popup (`popup.*`) holding a
//! column of `listItem.*` rows, each a label with its shortcut in
//! `text.secondary` at the right, separators between groups, and submenus
//! that open beside the row (`Open In ›`, the main menu's `File ›`).
//! Opened at the pointer (right click, `show-context-menu`) or under a
//! toolbar button (the main menu); a row dispatches its action to the view
//! that had the focus before the menu opened.
//!
//! Batch 7 measured these (`docs/fleet-probe.md`, sixth pass): the popup's
//! top-left corner at the pointer, 6 px padding, 28 px rows with 8 px row
//! padding, a 12 px separator block, the width following the longest row.
//!
//! A filter menu (`ContextMenu::with_filter`, the History tool's chips, M10
//! git pass) starts with a field: typing keeps the rows whose label holds
//! the text, a section's label ("Recent") stays while a row under it does,
//! and the rows a `search` gives for the text follow. Its geometry is
//! `metrics::FILTER_MENU_*`.

use crate::actions::{PopupCancel, PopupConfirm, PopupDown, PopupLeft, PopupRight, PopupUp};
use crate::assets::icon;
use crate::input::{InputEvent, TextInput};
use crate::list::Move;
use crate::scrollbar::{menu_scrollbar, popup_list, scrolling_list};
use crate::skin::{self, Cell, Skin};
use crate::theme::{Metrics, Theme};
use std::rc::Rc;

use gpui::{
    deferred, div, point, prelude::*, px, Action, AnyElement, App, Bounds, BoxShadow, Context,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable, Hsla, Pixels, Point, ScrollEvent,
    ScrollHandle, SharedString, Size, Subscription, TextRun, WeakEntity, Window,
};

/// What a data row runs when chosen.
pub type SelectFn = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct MenuItem {
    pub label: SharedString,
    pub shortcut: Option<SharedString>,
    pub action: Box<dyn Action>,
    pub enabled: bool,
    /// Runs instead of `action` (a row made from data, such as a branch).
    pub on_select: Option<SelectFn>,
    /// An icon before the label (the gutter run icon's menu: Fleet's green
    /// run and debug icons, twenty-fourth pass).
    pub icon: Option<MenuIcon>,
    /// What else the row carries (the branch menu's rows).
    pub extra: RowExtra,
}

/// What a row carries besides its label (M10, the branch-menu lane: the
/// branch tag's rows, `docs/fleet-probe.md` "M10 forms: branch-menu").
#[derive(Clone, Default)]
pub struct RowExtra {
    /// Text after the label in `text.secondary` (a branch's "↑0 ↓0").
    pub detail: Option<SharedString>,
    /// A dot in the icon's place (the current branch), or, with
    /// `icon_room`, an empty icon place keeping the labels in a column.
    pub dot: Option<Hsla>,
    pub icon_room: bool,
    /// The label's colour instead of the list's (Delete in red).
    pub color: Option<Hsla>,
    /// The rows of the "⋮" button at the row's right end, shown while the
    /// row is hovered or selected; a click (or Right) opens them beside the
    /// row as a submenu.
    pub more: Option<Rc<Vec<MenuEntry>>>,
    /// A tooltip over the row, not over its "⋮" ("Checkout 'feature'").
    pub tooltip: Option<SharedString>,
    /// A title row with its chord (the workspace menu's "Recent workspaces
    /// Ctrl+Alt+W"): label and chord in `text.secondary`, never selected
    /// (the row is made disabled).
    pub title: bool,
    /// An action above the results, such as Fetch in Remote Branches.
    pub hide_on_search: bool,
    pub alias: Option<SharedString>,
    pub matches: Vec<std::ops::Range<usize>>,
}

impl RowExtra {
    fn highlights(
        &self,
        theme: &Theme,
    ) -> impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)> + '_ {
        let style = gpui::HighlightStyle {
            color: Some(theme.search_match_text),
            background_color: Some(theme.search_match_bg),
            ..Default::default()
        };
        self.matches
            .iter()
            .cloned()
            .map(move |range| (range, style))
    }
}

/// A row's icon: an asset (`expui/run/run`) in `color`, 16 px at the row's
/// left padding with the popup's 4 px gap to the label (twenty-fourth pass:
/// the run icon's menu, label ink 20 px after the row's padding); the tui
/// skin puts `glyph` in a cell of its own instead.
#[derive(Clone)]
pub struct MenuIcon {
    pub path: SharedString,
    pub color: Hsla,
    pub glyph: &'static str,
}

pub enum MenuEntry {
    Item(MenuItem),
    Separator,
    /// A row with a chevron that opens `entries` beside it; with `filter`,
    /// a filter menu headed by a search row with that placeholder (the
    /// branch menu's "Remote Branches ›", remote-01).
    Submenu {
        label: SharedString,
        entries: Vec<MenuEntry>,
        filter: Option<SharedString>,
    },
    /// A line of help in `text.tertiary` closing the menu, never selected
    /// (the gutter run icon's "⇧Click on icon to Run, ⌥Click to Debug",
    /// right under the last row with no separator; twenty-fourth pass).
    Hint(SharedString),
    /// M10: a title over the rows after it in `text.secondary`, never
    /// selected (the problems widget's "Sort by"; `MENU_HEADER_HEIGHT`).
    Header(SharedString),
    /// A filter menu's group label with a rule after it ("Recent", the
    /// History tool's path chip); its rows sit further in. Never selected.
    Section(SharedString),
}

impl MenuEntry {
    /// A row for a Fleet action id: its title and chord from the keymap.
    pub fn action(id: &str, cx: &App) -> Option<MenuEntry> {
        let action = crate::keymap::action_for(id)?;
        Some(MenuEntry::Item(MenuItem {
            label: crate::keymap::action_title(id).into(),
            shortcut: crate::keymap::hint_for(cx, id).map(Into::into),
            action,
            enabled: true,
            on_select: None,
            icon: None,
            extra: RowExtra::default(),
        }))
    }

    /// A row that runs a closure (the branch tag's menu lists branches).
    pub fn custom(
        label: impl Into<SharedString>,
        f: impl Fn(&mut Window, &mut App) + 'static,
    ) -> MenuEntry {
        MenuEntry::Item(MenuItem {
            label: label.into(),
            shortcut: None,
            action: Box::new(PopupCancel),
            enabled: true,
            on_select: Some(Rc::new(f)),
            icon: None,
            extra: RowExtra::default(),
        })
    }

    /// A row with its own label (the id gives the action and the chord).
    pub fn labelled(label: impl Into<SharedString>, id: &str, cx: &App) -> Option<MenuEntry> {
        let mut entry = Self::action(id, cx)?;
        if let MenuEntry::Item(item) = &mut entry {
            item.label = label.into();
        }
        Some(entry)
    }

    /// A greyed row that does nothing (a feature of a later milestone).
    pub fn disabled(label: impl Into<SharedString>) -> MenuEntry {
        MenuEntry::Item(MenuItem {
            label: label.into(),
            shortcut: None,
            action: Box::new(PopupCancel),
            enabled: false,
            on_select: None,
            icon: None,
            extra: RowExtra::default(),
        })
    }

    pub fn submenu(label: impl Into<SharedString>, entries: Vec<MenuEntry>) -> MenuEntry {
        MenuEntry::Submenu {
            label: label.into(),
            entries,
            filter: None,
        }
    }

    /// A submenu headed by a search row filtering its rows (`placeholder`,
    /// Fleet's "Search").
    pub fn filtered_submenu(
        label: impl Into<SharedString>,
        placeholder: impl Into<SharedString>,
        entries: Vec<MenuEntry>,
    ) -> MenuEntry {
        MenuEntry::Submenu {
            label: label.into(),
            entries,
            filter: Some(placeholder.into()),
        }
    }

    /// The row's extras, when it is a row.
    pub fn extra_mut(&mut self) -> Option<&mut RowExtra> {
        match self {
            MenuEntry::Item(i) => Some(&mut i.extra),
            _ => None,
        }
    }

    fn clone_entry(&self) -> MenuEntry {
        match self {
            MenuEntry::Item(i) => MenuEntry::Item(MenuItem {
                label: i.label.clone(),
                shortcut: i.shortcut.clone(),
                action: i.action.boxed_clone(),
                enabled: i.enabled,
                on_select: i.on_select.clone(),
                icon: i.icon.clone(),
                extra: i.extra.clone(),
            }),
            MenuEntry::Separator => MenuEntry::Separator,
            MenuEntry::Hint(text) => MenuEntry::Hint(text.clone()),
            MenuEntry::Header(text) => MenuEntry::Header(text.clone()),
            MenuEntry::Section(text) => MenuEntry::Section(text.clone()),
            MenuEntry::Submenu {
                label,
                entries,
                filter,
            } => MenuEntry::Submenu {
                label: label.clone(),
                entries: entries.iter().map(MenuEntry::clone_entry).collect(),
                filter: filter.clone(),
            },
        }
    }

    fn selectable(&self) -> bool {
        match self {
            MenuEntry::Item(i) => i.enabled,
            MenuEntry::Separator
            | MenuEntry::Hint(_)
            | MenuEntry::Header(_)
            | MenuEntry::Section(_) => false,
            MenuEntry::Submenu { .. } => true,
        }
    }

    /// The text a filter matches: a row's or a submenu's label.
    fn label(&self) -> Option<&SharedString> {
        match self {
            MenuEntry::Item(i) => Some(&i.label),
            MenuEntry::Submenu { label, .. } => Some(label),
            _ => None,
        }
    }
}

/// The rows of `all` a filter menu shows for `query`: every row whose label
/// holds it (ignoring case), a section while a row under it stays, and no
/// separators or hints once something is typed. An empty query keeps all.
pub fn filter_entries(all: &[MenuEntry], query: &str) -> Vec<MenuEntry> {
    let query = query.trim();
    if query.is_empty() {
        return all.iter().map(MenuEntry::clone_entry).collect();
    }
    let Ok(search) = weep_search::GrepQuery::new(query, Default::default()) else {
        return Vec::new();
    };
    let mut out: Vec<MenuEntry> = Vec::new();
    let mut section: Option<&MenuEntry> = None;
    for entry in all {
        match entry {
            MenuEntry::Section(_) => section = Some(entry),
            MenuEntry::Separator | MenuEntry::Hint(_) => {}
            MenuEntry::Item(item) if item.extra.hide_on_search => {}
            _ => {
                let Some(label) = entry.label() else { continue };
                let matches = search.find_in_line(label);
                if matches.is_empty()
                    && !matches!(entry, MenuEntry::Item(row)
                    if row.extra.alias.as_deref().is_some_and(|alias| !search.find_in_line(alias).is_empty()))
                {
                    continue;
                }
                if let Some(head) = section.take() {
                    out.push(head.clone_entry());
                }
                let mut row = entry.clone_entry();
                if let Some(extra) = row.extra_mut() {
                    extra.matches = matches;
                }
                out.push(row);
            }
        }
    }
    out
}

/// The y offset of entry `ix` among `entries` in a menu of `row` tall rows
/// whose separators' lines are `separator_line` thick (the pads around them
/// `MENU_SEPARATOR_PAD`): the same sum the rows' column lays out, so a
/// submenu meets its opener row under every separator.
///
/// Each height is taken as gpui lays it, on whole device pixels at `scale`
/// (a 28 px row at zoom 1.1 is 30.8, laid 31 at scale 2): summed unrounded,
/// nine rows came 1.5 px over the frame made for them and the menu showed
/// a scrollbar (the owner's shot, 2026-12-18).
fn offset_of(
    entries: &[MenuEntry],
    ix: usize,
    row: f32,
    separator_line: f32,
    scale: f32,
    m: &Metrics,
) -> f32 {
    let snap = |h: f32| (h * scale).round() / scale;
    entries
        .iter()
        .take(ix)
        .map(|e| match e {
            MenuEntry::Separator => separator_line + 2. * snap(m.menu_separator_pad),
            MenuEntry::Hint(_) => snap(m.menu_hint_height),
            MenuEntry::Header(_) => snap(m.menu_header_height),
            MenuEntry::Section(_) => snap(m.filter_menu_section_height),
            _ => snap(row),
        })
        .sum()
}

type MatchLabels = std::sync::Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;
type AppendMatch = Rc<dyn Fn(&mut Vec<MenuEntry>, String)>;

/// Search a large list off the UI thread. Only the matching labels cross
/// back to the menu, where their actions can capture views.
pub(crate) struct MenuSearch {
    pub find: MatchLabels,
    pub add: AppendMatch,
}

/// A filter menu's field and every row it filters.
struct MenuFilter {
    input: Entity<TextInput>,
    all: Vec<MenuEntry>,
    awaiting_rows: bool,
    search: Option<MenuSearch>,
    search_task: Option<gpui::Task<()>>,
    /// Whether any row sits in a section (the frame then ends closer).
    sections: bool,
    /// The search row's form (a magnifier, the text, a rule under it; the
    /// branch menu's "Remote Branches ›", remote-01) instead of a boxed field.
    search_row: bool,
    _subscription: Subscription,
}

#[derive(Clone, Debug)]
pub enum MenuEvent {
    /// Left, Escape in a root menu or a click elsewhere closed this menu (a
    /// submenu's parent stays).
    Dismissed,
    /// A row ran its action, or Escape came in a submenu: every menu in the
    /// chain closes.
    Activated,
}

#[derive(Default)]
struct PendingSelection(Option<isize>);

impl PendingSelection {
    fn for_query(query: &str) -> Self {
        Self((!query.trim().is_empty()).then_some(0))
    }

    fn step(&mut self, mv: Move) {
        self.0 = Some(match mv {
            Move::Down => self.0.map_or(0, |row| row + 1),
            Move::Up => self.0.unwrap_or(0) - 1,
            Move::Home => 0,
            Move::End => -1,
            Move::PageUp | Move::PageDown => return,
        });
    }

    fn resolve(self, rows: &[usize]) -> Option<usize> {
        if rows.is_empty() {
            return None;
        }
        Some(rows[self.0?.rem_euclid(rows.len() as isize) as usize])
    }
}

fn menu_selection(rows: &[usize], selected: Option<usize>, mv: Move, page: usize) -> Option<usize> {
    if matches!(mv, Move::Up | Move::Down) {
        return crate::list::wrap_among(rows, selected, mv == Move::Down);
    }
    let at = selected.and_then(|ix| rows.binary_search(&ix).ok());
    crate::list::step(at, rows.len(), mv, page).map(|ix| rows[ix])
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    Point(Point<Pixels>),
    Row(Bounds<Pixels>),
}

impl From<Point<Pixels>> for Origin {
    fn from(p: Point<Pixels>) -> Self {
        Self::Point(p)
    }
}

impl Origin {
    fn point(self) -> Point<Pixels> {
        match self {
            Self::Point(p) => p,
            Self::Row(bounds) => bounds.bottom_left(),
        }
    }
}

pub struct ContextMenu {
    entries: Vec<MenuEntry>,
    origin: Origin,
    selected: Option<usize>,
    loading: Option<PendingSelection>,
    focus_handle: FocusHandle,
    /// The view to give the focus back to, and to dispatch the action on.
    return_focus: Option<FocusHandle>,
    /// The open submenu, and the row it belongs to.
    child: Option<(usize, Entity<ContextMenu>, Subscription)>,
    /// Where the last frame put the menu, for placing a submenu and for
    /// telling a click on the submenu from a click outside.
    laid: Bounds<Pixels>,
    /// The frame's border as of the last frame (`theme::popup_border`).
    border: f32,
    /// The window's device pixels per pixel as of the last frame: rows are
    /// laid on whole device pixels (`offset_of`).
    scale: f32,
    /// The rows, which scroll when the menu is cut to the window's height.
    scroll: ScrollHandle,
    tui_scroll: skin::RowScroll,
    /// A submenu's parent menu and the row it opened from: the Fleet skin
    /// places the submenu beside that row each frame, and the parent gets
    /// the keys back when the submenu closes from the keyboard.
    parent: Option<(WeakEntity<ContextMenu>, usize)>,
    /// A filter menu's field (`with_filter`).
    filter: Option<MenuFilter>,
    /// The most the frame grows to (`with_max_width`); a row's detail is
    /// cut with "..." to fit (the workspace menu's recent paths).
    max_width: Option<f32>,
    /// The frame's width whatever its rows (`with_width`, unzoomed).
    width: Option<f32>,
    dropdown: Option<Dropdown>,
    /// The position is the menu's top-right corner (the toolbar gear's
    /// menu, its right edge on the gear's).
    from_right: bool,
    /// Every row's width counts the gap before a chord, shown or not: Fleet's
    /// main menu and its submenus (View 288.5 wide from its soft wrap row's
    /// label + 40 + 28, the 2026-12-18 Linux pass). Kept by the submenus.
    chord_room: bool,
    /// An options menu follows the live settings and stays open after a
    /// toggle. The model determines both the checks and the enabled rows.
    options: Option<Options>,
}

struct Dropdown {
    trigger: crate::list::Anchor,
    kind: DropdownKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DropdownKind {
    Options,
    PanelTab,
    OpenTool,
}

struct Options {
    _subscription: Subscription,
    beside: Option<crate::list::Anchor>,
}

impl EventEmitter<MenuEvent> for ContextMenu {}

impl Focusable for ContextMenu {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        // A filter menu takes the keys in its field; the arrows, Enter and
        // Escape reach the menu through it.
        match &self.filter {
            Some(filter) => filter.input.read(cx).focus_handle(cx),
            None => self.focus_handle.clone(),
        }
    }
}

impl ContextMenu {
    pub fn new(
        entries: Vec<MenuEntry>,
        position: impl Into<Origin>,
        return_focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Fleet's menus start with no row selected; the first arrow key selects.
        ContextMenu {
            entries,
            origin: position.into(),
            selected: None,
            loading: None,
            focus_handle: cx.focus_handle(),
            return_focus,
            child: None,
            laid: Bounds::default(),
            border: 1.,
            scale: 1.,
            scroll: ScrollHandle::new(),
            tui_scroll: skin::RowScroll::default(),
            parent: None,
            filter: None,
            max_width: None,
            width: None,
            dropdown: None,
            from_right: false,
            chord_room: false,
            options: None,
        }
    }

    pub(crate) fn options<T: 'static>(
        model: &Entity<T>,
        position: impl Into<Origin>,
        beside: Option<crate::list::Anchor>,
        rows: impl Fn(Entity<T>, &App) -> Vec<MenuEntry> + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut menu = Self::new(rows(model.clone(), cx), position, None, cx);
        let subscription = cx.observe(model, move |menu, model, cx| {
            menu.entries = rows(model, cx);
            if menu.entries.is_empty() {
                cx.emit(MenuEvent::Dismissed);
                return;
            }
            menu.selected = menu.selected.filter(|i| *i < menu.entries.len());
            cx.notify();
        });
        menu.options = Some(Options {
            _subscription: subscription,
            beside,
        });
        menu
    }

    /// Only arrows carry over to the live menu. Never run Enter on an
    /// action the user couldn't see when they pressed it.
    pub(crate) fn loading(
        label: &'static str,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut menu = Self::new(vec![MenuEntry::disabled(label)], position, None, cx);
        menu.loading = Some(PendingSelection::default());
        menu
    }

    pub(crate) fn finish_loading(&mut self, entries: Vec<MenuEntry>, cx: &mut Context<Self>) {
        let Some(pending) = self.loading.take() else {
            return;
        };
        self.entries = entries;
        self.selected = pending.resolve(&self.selectable_indices());
        if let Some(ix) = self.selected {
            self.scroll.scroll_to_item(ix);
        }
        cx.notify();
    }

    pub(crate) fn with_dropdown(
        mut self,
        trigger: crate::list::Anchor,
        index: Option<usize>,
    ) -> Self {
        self.dropdown = Some(Dropdown {
            trigger,
            kind: DropdownKind::Options,
        });
        self.with_selection(index)
    }

    pub(crate) fn with_selection(mut self, index: Option<usize>) -> Self {
        self.selected = index.filter(|i| self.entries.get(*i).is_some_and(MenuEntry::selectable));
        self
    }

    pub(crate) fn tab_picker(
        entries: Vec<MenuEntry>,
        trigger: crate::list::Anchor,
        button_focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = if button_focus.is_some() {
            DropdownKind::OpenTool
        } else {
            DropdownKind::PanelTab
        };
        let mut menu = Self::new(entries, Point::default(), button_focus, cx);
        menu.dropdown = Some(Dropdown { trigger, kind });
        let menu = menu.with_filter("Search", window, cx);
        cx.on_blur(&menu.focus_handle(cx), window, |_, _, cx| {
            cx.emit(MenuEvent::Dismissed);
        })
        .detach();
        menu
    }

    fn tools_dropdown(&self) -> Option<&Dropdown> {
        self.dropdown
            .as_ref()
            .filter(|d| d.kind != DropdownKind::Options)
    }

    pub(crate) fn opened_from(&self, anchor: &crate::list::Anchor) -> bool {
        self.dropdown
            .as_ref()
            .is_some_and(|d| d.trigger.same_as(anchor))
    }

    /// The position names the menu's top-right corner, not its top-left.
    pub fn anchored_right(mut self) -> Self {
        self.from_right = true;
        self
    }

    /// The frame grows with its rows up to `width` (unzoomed), a row's
    /// detail then ending in "..." (the workspace menu).
    pub fn with_max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// Rows without a chord keep the gap before one (Fleet's main menu).
    pub fn with_chord_room(mut self) -> Self {
        self.chord_room = true;
        self
    }

    /// The frame `width` wide (unzoomed) whatever its rows need: the
    /// toolbar gear's menu, as wide as Fleet's.
    pub fn with_width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// History chips use a boxed field. A submenu (Remote Branches)
    /// uses Fleet's search row. Both receive keys in their own window.
    pub(crate) fn with_filter(
        mut self,
        placeholder: impl Into<SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
        let subscription = cx.subscribe_in(
            &input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Changed => this.refilter(cx),
                InputEvent::Submit { .. } => this.submit_from_field(window, cx),
                InputEvent::Cancel => this.dismiss_from_field(window, cx),
                InputEvent::Tab { .. } => {}
            },
        );
        self.filter = Some(MenuFilter {
            input,
            all: self.entries.iter().map(MenuEntry::clone_entry).collect(),
            awaiting_rows: self.loading.is_some(),
            search: None,
            search_task: None,
            sections: self
                .entries
                .iter()
                .any(|e| matches!(e, MenuEntry::Section(_))),
            search_row: self.parent.is_some() || self.tools_dropdown().is_some(),
            _subscription: subscription,
        });
        self
    }

    pub(crate) fn finish_filter_loading(
        &mut self,
        entries: Vec<MenuEntry>,
        search: Option<MenuSearch>,
        cx: &mut Context<Self>,
    ) {
        let Some(filter) = &mut self.filter else {
            return;
        };
        filter.sections = entries.iter().any(|e| matches!(e, MenuEntry::Section(_)));
        filter.all = entries;
        filter.awaiting_rows = false;
        filter.search = search;
        self.apply_filter(cx);
    }

    /// Whether the keys are with this menu (its frame or its field).
    fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.is_focused(window)
            || self
                .filter
                .as_ref()
                .is_some_and(|f| f.input.read(cx).is_focused(window))
    }

    /// The rows again for the field's text; the first row is selected while
    /// something is typed.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let Some(filter) = &self.filter else {
            return;
        };
        self.loading = Some(PendingSelection::for_query(filter.input.read(cx).text()));
        self.close_child(cx);
        self.scroll.set_offset(Point::default());
        self.tui_scroll.reset();
        self.apply_filter(cx);
    }

    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        let Some(filter) = &mut self.filter else {
            return;
        };
        if filter.awaiting_rows {
            return;
        }
        // Dropping the old task cancels its reply, including when the field
        // is cleared or the menu closes.
        filter.search_task = None;
        let query = filter.input.read(cx).text().trim();
        let mut entries = filter_entries(&filter.all, query);
        if entries.is_empty() && self.dropdown.is_some() {
            entries.push(MenuEntry::disabled("Nothing found"));
        }
        let Some(search) = filter.search.as_ref().filter(|_| !query.is_empty()) else {
            self.finish_loading(entries, cx);
            return;
        };
        let query = query.to_owned();
        let find = search.find.clone();
        let add = search.add.clone();
        self.entries = vec![MenuEntry::disabled("Searching…")];
        self.selected = None;
        filter.search_task = Some(cx.spawn(async move |menu, cx| {
            let hits = cx.background_spawn(async move { find(&query) }).await;
            let _ = menu.update(cx, |menu, cx| {
                for label in hits {
                    if !entries
                        .iter()
                        .any(|e| e.label().is_some_and(|l| l.as_ref() == label.as_str()))
                    {
                        add(&mut entries, label);
                    }
                }
                menu.finish_loading(entries, cx);
            });
        }));
        cx.notify();
    }

    /// Enter in the field: the selected row, else the first.
    fn submit_from_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self
            .selected
            .or_else(|| self.entries.iter().position(MenuEntry::selectable))
        {
            self.activate(ix, window, cx);
        }
    }

    /// Escape in the field closes the menu. A search row with text clears
    /// it first, and a second Escape closes every menu in the chain (Fleet,
    /// remote-03, remote-05).
    fn dismiss_from_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(filter) = self.filter.as_ref().filter(|f| f.search_row) {
            if !filter.input.read(cx).is_empty() {
                // The row selected stays selected (remote-03).
                let kept = self
                    .selected
                    .and_then(|ix| self.entries.get(ix))
                    .and_then(MenuEntry::label)
                    .cloned();
                let input = filter.input.clone();
                input.update(cx, |i, cx| i.set_text_at_end("", cx));
                self.refilter(cx);
                self.selected = kept
                    .and_then(|label| self.entries.iter().position(|e| e.label() == Some(&label)));
                if let Some(ix) = self.selected {
                    self.scroll.scroll_to_item(ix);
                }
                return;
            }
            if self.parent.is_some() {
                self.close_chain(window, cx);
                return;
            }
        }
        self.dismiss(window, cx);
    }

    fn frame(
        &self,
        frame: gpui::Div,
        page: usize,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let frame = frame
            .id("context-menu")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(move |this, _: &PopupUp, _, cx| this.step(Move::Up, page, cx)))
            .on_action(
                cx.listener(move |this, _: &PopupDown, _, cx| this.step(Move::Down, page, cx)),
            )
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_mouse_down_out(
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if !this.contains(event.position, cx) {
                        this.dismiss(window, cx);
                    }
                }),
            )
            .occlude();
        if self.dropdown.is_none() && self.filter.is_some() {
            return frame.key_context("Popup");
        }
        let entity = cx.entity();
        let frame = frame
            .key_context(crate::list::context("Popup"))
            .on_action(cx.listener(|this, _: &crate::list::Left, window, cx| {
                this.left(&PopupLeft, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::list::Right, window, cx| {
                this.right(&PopupRight, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::list::Confirm, window, cx| {
                this.confirm(&PopupConfirm, window, cx)
            }));
        crate::list::scroll_keys(frame, None, move |mv, _, cx| {
            entity.update(cx, |this, cx| this.step(mv, page, cx));
        })
    }

    fn selectable_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.selectable())
            .map(|(ix, _)| ix)
            .collect()
    }

    /// Fleet's menu: no row at first, the first Down the first row, Up
    /// from the first the last (the lists' wrapping, `list.rs`).
    fn step(&mut self, mv: Move, page: usize, cx: &mut Context<Self>) {
        if let Some(pending) = &mut self.loading {
            pending.step(mv);
            return;
        }
        let rows = self.selectable_indices();
        let Some(next) = menu_selection(&rows, self.selected, mv, page) else {
            return;
        };
        self.selected = Some(next);
        self.scroll.scroll_to_item(next);
        self.close_child(cx);
        cx.notify();
    }

    /// Enter on a submenu row opens it as Right does (Fleet, the menu lane:
    /// the submenu takes the keys with its first row selected); on any
    /// other row it runs the row.
    fn confirm(&mut self, _: &PopupConfirm, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected {
            self.activate(ix, window, cx);
        }
    }
    /// Escape closes a root menu; in a submenu it closes every menu in the
    /// chain (Fleet, the menu lane), where Left goes back one.
    fn cancel(&mut self, _: &PopupCancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.parent.is_some() {
            self.close_chain(window, cx);
        } else {
            self.dismiss(window, cx);
        }
    }
    /// Right opens the selected submenu and moves the focus into it.
    /// On a row with a "⋮", Right opens its menu (estimate: Fleet's keys
    /// for it were not tried).
    fn right(&mut self, _: &PopupRight, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected {
            self.open_into(ix, window, cx);
        }
    }
    /// Row `ix`'s submenu or "⋮" menu open at once, holding the keys with
    /// its first row selected (a filter menu's field takes them instead).
    fn open_into(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.open_child(ix, window, cx);
        let Some((owner, child, _)) = &self.child else {
            return;
        };
        if *owner != ix {
            return;
        }
        child.update(cx, |c, cx| {
            if c.filter.is_none() {
                c.selected = c.selectable_indices().first().copied();
                if let Some(first) = c.selected {
                    c.scroll.scroll_to_item(first);
                }
            }
            cx.notify();
        });
        child.read(cx).focus_handle(cx).focus(window, cx);
    }
    /// Left closes a submenu and goes back to its parent.
    fn left(&mut self, _: &PopupLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.parent.is_some() {
            self.dismiss(window, cx);
        }
    }

    /// Every menu of the chain closes and the focus goes back to the view
    /// the chain came from.
    fn close_chain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_child(cx);
        self.restore_focus(window, cx);
        cx.emit(MenuEvent::Activated);
    }

    /// The pointer on row `ix`: the row is selected and its submenu opens
    /// at once, or another row's closes.
    fn hover_row(&mut self, ix: usize, submenu: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != Some(ix) {
            self.selected = Some(ix);
            cx.notify();
        }
        let open = self.child.as_ref().map(|(o, _, _)| *o);
        if open == Some(ix) {
            return;
        }
        let focused = self
            .child
            .as_ref()
            .is_some_and(|(_, c, _)| c.read(cx).chain_focused(window, cx));
        if submenu {
            self.open_child(ix, window, cx);
        } else if open.is_none() {
            return;
        } else {
            self.close_child(cx);
        }
        if focused {
            self.focus_handle.focus(window, cx);
        }
    }

    /// Whether the keys are with this menu or one of its open submenus.
    fn chain_focused(&self, window: &Window, cx: &App) -> bool {
        self.has_focus(window, cx)
            || self
                .child
                .as_ref()
                .is_some_and(|(_, c, _)| c.read(cx).chain_focused(window, cx))
    }

    /// A menu opened without a view to go back to takes the one that had
    /// the focus as it opened: without it, Escape left the focus on the
    /// closed menu and no key reached the window (M10 walkthrough).
    pub fn return_focus_or(&mut self, focused: Option<FocusHandle>) {
        if self.return_focus.is_none() {
            self.return_focus = focused;
        }
    }

    /// The focus back to the view the menu came from. With none (a menu
    /// opened while nothing had the focus: the branch tag over an empty
    /// pane), the window is blurred: the closed menu's handle kept the keys
    /// from every binding (M10 branch-menu lane).
    fn restore_focus(&self, window: &mut Window, cx: &mut App) {
        match &self.return_focus {
            Some(handle) => handle.focus(window, cx),
            None => window.blur(cx),
        }
    }

    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_child(cx);
        if self.parent.is_none() {
            self.restore_focus(window, cx);
        } else if self.has_focus(window, cx) {
            // Left or Escape: the parent hears the keys again.
            if let Some(parent) = self.parent.as_ref().and_then(|(p, _)| p.upgrade()) {
                let handle = parent.read(cx).focus_handle.clone();
                handle.focus(window, cx);
            }
        }
        cx.emit(MenuEvent::Dismissed);
    }

    /// Runs row `ix`: the focus goes back first, so an editor action lands in
    /// the editor the menu was opened on. A submenu row opens its menu.
    fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.entries.get(ix) {
            Some(MenuEntry::Item(item)) if item.enabled => {
                if let (Some(_), Some(toggle)) = (&self.options, &item.on_select) {
                    return toggle(window, cx);
                }
                self.restore_focus(window, cx);
                match &item.on_select {
                    Some(f) => f(window, cx),
                    None => window.dispatch_action(item.action.boxed_clone(), cx),
                }
                cx.emit(MenuEvent::Activated);
            }
            Some(MenuEntry::Submenu { .. }) => self.open_into(ix, window, cx),
            _ => {}
        }
    }

    fn close_child(&mut self, cx: &mut Context<Self>) {
        if self.child.take().is_some() {
            cx.notify();
        }
    }

    /// The wheel over a scrolling menu closes its submenu, which would
    /// otherwise hang beside a row that moved.
    fn scroll_rows(&mut self, _: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.child.is_some() {
            self.close_child(cx);
            self.focus_handle(cx).focus(window, cx);
        }
    }

    fn open_child(&mut self, ix: usize, window: &Window, cx: &mut Context<Self>) {
        if self
            .child
            .as_ref()
            .is_some_and(|(owner, _, _)| *owner == ix)
        {
            return;
        }
        let (entries, filter) = match self.entries.get(ix) {
            Some(MenuEntry::Submenu {
                entries, filter, ..
            }) => (entries, filter.clone()),
            Some(MenuEntry::Item(item)) if item.enabled => {
                let Some(entries) = item.extra.more.as_deref() else {
                    return;
                };
                (entries, None)
            }
            _ => return,
        };
        let entries = entries.iter().map(MenuEntry::clone_entry).collect();
        self.child.take();
        self.spawn_child(ix, entries, filter, window, cx);
    }

    /// A child menu for row `ix` beside it: a plain one, or a filter menu
    /// with Fleet's search row whose first row sits level with row `ix`
    /// (estimate: Fleet's "Remote Branches ›" hung 4.5 higher, remote-01).
    fn spawn_child(
        &mut self,
        ix: usize,
        entries: Vec<MenuEntry>,
        filter: Option<SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        // The tui skin places the submenu once, on cells: its first row
        // beside this row, its frame on this menu's right frame column. The
        // Fleet skin places it each frame from this menu (`placement`).
        let position = if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            let row =
                ix.saturating_sub(self.tui_scroll.top) + if self.filter.is_some() { 2 } else { 0 };
            let position = point(
                self.laid.origin.x + self.laid.size.width - px(cell.w),
                self.laid.origin.y + cell.rows(row),
            );
            match &filter {
                Some(_) => position - point(px(0.), cell.rows(2)),
                None => position,
            }
        } else {
            Point::default()
        };
        let return_focus = self.return_focus.clone();
        let parent = cx.weak_entity();
        let chord_room = self.chord_room;
        let child = cx.new(|cx| {
            let mut menu = ContextMenu::new(entries, position, return_focus, cx);
            menu.parent = Some((parent, ix));
            menu.chord_room = chord_room;
            match filter {
                Some(placeholder) => menu.with_filter(placeholder, window, cx),
                None => menu,
            }
        });
        let subscription = cx.subscribe(&child, |this, _, event: &MenuEvent, cx| match event {
            MenuEvent::Activated => cx.emit(MenuEvent::Activated),
            MenuEvent::Dismissed => {
                this.child = None;
                cx.notify();
            }
        });
        self.child = Some((ix, child, subscription));
        self.selected = Some(ix);
        cx.notify();
    }

    /// The y offset of row `ix` inside the padded column.
    fn offset_of(&self, ix: usize, m: &Metrics) -> Pixels {
        let row = if self.boxed_filter() {
            m.filter_menu_row_height
        } else {
            m.menu_row_height
        };
        px(offset_of(
            &self.entries,
            ix,
            row,
            self.separator_line(),
            self.scale,
            m,
        ))
    }

    /// A filter menu's frame above its rows (the field and the gap under
    /// it) and below them, from the frame's outer edges.
    fn filter_pads(&self, m: &Metrics) -> Option<(f32, f32)> {
        let filter = self.filter.as_ref()?;
        if filter.search_row {
            // remote-01: the frame's pad, the 24 px row, the pad, a rule,
            // the pad, then the rows; the pad under them.
            let top = 3. * m.popup_pad + m.popup_field_height + 1.;
            return Some((top, m.popup_pad));
        }
        let top = m.filter_menu_pad + m.filter_menu_field_height + m.filter_menu_field_gap;
        let bottom = if filter.sections {
            m.filter_menu_section_bottom_pad
        } else {
            m.filter_menu_bottom_pad
        };
        Some((top, bottom))
    }

    /// A filter menu with the boxed field (the History chips' form).
    pub(crate) fn boxed_filter(&self) -> bool {
        self.filter.as_ref().is_some_and(|f| !f.search_row)
    }

    /// With the Windows and Linux skins a plain menu's pad starts at the
    /// outer edge. The border occupies part of it, not another two pixels.
    fn edge(&self) -> f32 {
        if cfg!(target_os = "linux")
            || (cfg!(target_os = "windows")
                && (self.filter.is_none() || self.tools_dropdown().is_some()))
        {
            0.
        } else {
            1.
        }
    }

    /// A separator's line: one device px on Linux (`theme::popup_border`,
    /// as of the last frame), 1 px elsewhere (`MENU_SEPARATOR_PAD`).
    fn separator_line(&self) -> f32 {
        if cfg!(target_os = "linux") {
            self.border
        } else {
            1.
        }
    }

    fn separator_inset(&self, m: &Metrics) -> f32 {
        if cfg!(any(target_os = "linux", target_os = "windows")) {
            (m.menu_separator_inset - m.popup_pad - self.edge()).max(0.)
        } else {
            0.
        }
    }

    /// The menu's height at the current metrics, its frame included, to
    /// keep it inside the window.
    fn height(&self, m: &Metrics) -> Pixels {
        self.row_inset(m) + self.offset_of(self.entries.len(), m) + self.bottom_inset(m)
    }

    fn bottom_inset(&self, m: &Metrics) -> Pixels {
        px(match self.filter_pads(m) {
            // The boxed field's pads are taken from the frame's outer edges.
            Some((_, bottom)) if self.boxed_filter() => bottom,
            Some((_, bottom)) => bottom + self.edge(),
            None => m.popup_pad + self.edge(),
        })
    }

    /// The first row's offset from the frame's outer top edge.
    fn row_inset(&self, m: &Metrics) -> Pixels {
        match self.filter_pads(m) {
            Some((top, _)) if self.boxed_filter() => px(top),
            Some((top, _)) => px(top + self.edge()),
            None => px(m.popup_pad + self.edge()),
        }
    }

    /// Where the Fleet skin puts the menu (`menu_placement::context_menu`):
    /// a root menu at its position; a submenu with its first row level with
    /// its opener row as scrolled now (a filter submenu's field above it),
    /// overlapping the parent by the frame's pad.
    fn placement(
        &self,
        desired: Size<Pixels>,
        viewport: Size<Pixels>,
        m: &Metrics,
        cx: &App,
    ) -> Bounds<Pixels> {
        if let Some(dropdown) = &self.dropdown {
            let frame = crate::menu_placement::inside(viewport, px(m.island_margin));
            let mut trigger = dropdown.trigger.bounds();
            if dropdown.kind == DropdownKind::Options {
                return crate::menu_placement::dropdown(
                    trigger,
                    desired,
                    frame,
                    px(m.settings_options_gap),
                );
            }
            if dropdown.kind == DropdownKind::PanelTab {
                trigger.origin.x += px(m.popup_offset_x);
            }
            let all = self.filter.as_ref().map_or(0, |f| f.all.len());
            let full =
                self.row_inset(m) + px(all as f32 * m.menu_row_height) + self.bottom_inset(m);
            return crate::menu_placement::filtered_dropdown(
                trigger,
                desired,
                full.min(px(m.popup_max_height)),
                frame,
                px(m.popup_offset_y + m.focus_outline),
            );
        }
        if let Origin::Row(row) = self.origin {
            let frame = crate::menu_placement::inside(viewport, px(m.island_margin));
            return crate::menu_placement::row_menu(row, desired, frame);
        }
        let parent = self.parent.as_ref().and_then(|(menu, ix)| {
            let menu = menu.upgrade()?;
            let menu = menu.read(cx);
            let offset = menu.row_inset(m) + menu.offset_of(*ix, m) + menu.scroll.offset().y
                - self.row_inset(m);
            Some((menu.laid, offset))
        });
        // Amend changes both the field height and the Commit label width.
        let origin = self.origin.point();
        let mut position = self
            .options
            .as_ref()
            .and_then(|options| options.beside.as_ref())
            .map_or(origin, |button| button.beside(origin));
        if self.from_right && parent.is_none() {
            position.x -= desired.width;
        }
        crate::menu_placement::context_menu(
            position,
            desired,
            viewport,
            Size {
                width: px(m.island_margin),
                height: px(m.menu_window_margin_y),
            },
            parent,
            px(m.popup_pad),
        )
    }

    /// Whether `position` falls on this menu or any open submenu.
    pub fn contains(&self, position: Point<Pixels>, cx: &App) -> bool {
        self.laid.contains(&position)
            || self
                .dropdown
                .as_ref()
                .is_some_and(|dropdown| dropdown.trigger.bounds().contains(&position))
            || self
                .child
                .as_ref()
                .is_some_and(|(_, c, _)| c.read(cx).contains(position, cx))
    }

    /// Whether a row keeps a dot's room (the branch menu): its submenu rows
    /// then start their labels there too ("Remote Branches ›", remote-01).
    fn dot_room(&self) -> bool {
        self.entries.iter().any(|e| match e {
            MenuEntry::Item(i) => i.extra.dot.is_some() || i.extra.icon_room,
            _ => false,
        })
    }

    /// The widest row: label, the gap, and the shortcut or the chevron.
    fn content_width(&self, theme: &Theme, m: &Metrics, window: &Window) -> Pixels {
        let measure = |text: &SharedString| -> Pixels {
            let run = TextRun {
                len: text.len(),
                font: theme.ui_font.clone(),
                color: theme.text_primary,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(text.clone(), window.rem_size(), &[run], None)
                .width
                // A text's box is its shaped width rounded up.
                .ceil()
        };
        let mut widest = px(0.);
        let rows = match &self.filter {
            Some(filter) if filter.search_row => &filter.all,
            _ => &self.entries,
        };
        let room = self.dot_room();
        for e in rows {
            let w = match e {
                MenuEntry::Item(i) => {
                    measure(&i.label)
                        + if i.extra.dot.is_some() || i.extra.icon_room {
                            px(m.menu_dot_slot + m.popup_row_icon_gap)
                        } else if i.icon.is_some() {
                            px(m.icon_size + m.popup_row_icon_gap)
                        } else {
                            px(0.)
                        }
                        + i.extra
                            .detail
                            .as_ref()
                            .map(|d| px(m.menu_detail_gap) + measure(d))
                            .unwrap_or(px(0.))
                        + i.extra
                            .more
                            .as_ref()
                            .map(|_| px(m.menu_more_gap + m.menu_more_button))
                            .unwrap_or(px(0.))
                        + match &i.shortcut {
                            Some(s) => px(m.menu_shortcut_gap) + measure(s),
                            None if self.chord_room => px(m.menu_shortcut_gap),
                            None => px(0.),
                        }
                }
                MenuEntry::Submenu { label, .. } => {
                    measure(label)
                        + px(m.menu_submenu_gap)
                        + px(m.icon_size)
                        + if room {
                            px(m.menu_dot_slot + m.popup_row_icon_gap)
                        } else {
                            px(0.)
                        }
                }
                MenuEntry::Hint(text) | MenuEntry::Header(text) | MenuEntry::Section(text) => {
                    measure(text)
                }
                MenuEntry::Separator => px(0.),
            };
            widest = widest.max(w);
        }
        let section_indent = if self.filter.as_ref().is_some_and(|f| f.sections) {
            m.filter_menu_section_indent
        } else {
            0.
        };
        // Use the frame's actual inset, including the border only where
        // it adds to the padding (the boxed field already includes it).
        let border = if self.boxed_filter() {
            0.
        } else {
            2. * self.edge()
        };
        let width = widest + px(2. * m.menu_row_pad_x + 2. * m.popup_pad + border + section_indent);
        if cfg!(target_os = "windows") {
            let scale = window.scale_factor();
            (width * scale).ceil() / scale
        } else {
            width
        }
    }
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let mut m = Metrics::for_menu(window, cx);
        let entity = cx.entity();
        let viewport = window.viewport_size();
        self.border = f32::from(crate::theme::popup_border(window));
        self.scale = window.scale_factor();
        // The pads inside the border, so the rows keep their place from
        // the frame's outer edge (`edge`).
        let inner = self.edge() - self.border;
        let mut gap = 0.;
        let tools = self.tools_dropdown().is_some();
        if let Some(dropdown) = &self.dropdown {
            let snap = |value: f32| (value * self.scale).round() / self.scale;
            m.menu_row_pad_x = snap(m.popup_row_pad_x);
            if tools {
                m.popup_pad = snap(m.popup_pad);
                m.menu_row_height = snap(m.icon_size) + 2. * m.popup_pad;
                m.popup_field_height = snap(m.popup_field_height);
            } else {
                m.menu_min_width = f32::from(dropdown.trigger.bounds().size.width);
                m.menu_row_height = snap(m.settings_option_wash);
                m.popup_pad = snap(m.settings_options_pad) - inner;
                gap = snap(m.settings_option_gap);
            }
        }
        let min_width = if tools {
            m.popup_width
        } else if self.boxed_filter() {
            m.filter_menu_width
        } else if self.filter.is_some() {
            m.search_menu_min_width
        } else {
            m.menu_min_width
        };
        let mut width = self.content_width(&theme, &m, window).max(px(min_width));
        if let Some(max) = self.max_width {
            width = width.min(px(max * m.zoom).max(px(min_width)));
        }
        if let Some(fixed) = self.width {
            width = px(fixed * m.zoom);
        }
        let height = self.height(&m) + px(gap * self.entries.len().saturating_sub(1) as f32);
        let row_height = if self.boxed_filter() {
            m.filter_menu_row_height
        } else {
            m.menu_row_height
        };
        // Rows under a section sit further in.
        let mut in_section = false;
        let room = self.dot_room();
        let indents: Vec<f32> = self
            .entries
            .iter()
            .map(|e| {
                if matches!(e, MenuEntry::Section(_)) {
                    in_section = true;
                }
                if in_section {
                    m.filter_menu_section_indent
                } else {
                    0.
                }
            })
            .collect();
        let frame = self.placement(Size { width, height }, viewport, &m, cx);
        if self.laid.size.height != frame.size.height {
            if let Some(ix) = self.selected {
                self.scroll.scroll_to_item(ix);
            }
        }
        self.laid = frame;
        let (separator_line, separator_inset) = (self.separator_line(), self.separator_inset(&m));
        let separator_color = if cfg!(any(target_os = "linux", target_os = "windows")) {
            theme.popup_border
        } else {
            theme.popup_separator
        };
        let rows = self
            .entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| match entry {
                MenuEntry::Separator => div()
                    .id(ElementId::NamedInteger("menu-sep".into(), ix as u64))
                    .my(px(m.menu_separator_pad))
                    .mx(px(separator_inset))
                    .h(px(separator_line))
                    .flex_shrink_0()
                    .bg(separator_color)
                    .into_any_element(),
                // The hint sits on a row's 28 px line but its box ends
                // `menu_hint_height` down, the line running into the
                // padding (Fleet's menu ends 26.5 under the hint's top).
                MenuEntry::Hint(text) => div()
                    .id(ElementId::NamedInteger("menu-hint".into(), ix as u64))
                    .h(px(m.menu_hint_height))
                    .flex_shrink_0()
                    .child(
                        div()
                            .h(px(m.menu_row_height))
                            .px(px(m.menu_row_pad_x))
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .text_color(theme.text_tertiary)
                            .child(text.clone()),
                    )
                    .into_any_element(),
                // Its text on a row's 28 px line at the top of a taller box.
                MenuEntry::Header(text) => div()
                    .id(ElementId::NamedInteger("menu-header".into(), ix as u64))
                    .h(px(m.menu_header_height))
                    .flex_shrink_0()
                    .child(
                        div()
                            .h(px(m.menu_row_height))
                            .px(px(m.menu_row_pad_x))
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .text_color(theme.text_secondary)
                            .child(text.clone()),
                    )
                    .into_any_element(),
                // A section: its label at the field's left, a rule to the
                // field's right edge (M10 git pass, `history-03`).
                MenuEntry::Section(text) => div()
                    .id(ElementId::NamedInteger("menu-section".into(), ix as u64))
                    .h(px(m.filter_menu_section_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px(px(m.filter_menu_pad - m.popup_pad))
                    .gap(px(m.filter_menu_section_rule_gap))
                    .child(
                        div()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_size(px(m.filter_menu_section_font))
                            .text_color(theme.text_tertiary)
                            .child(text.clone()),
                    )
                    .child(div().flex_1().h(px(1.)).bg(theme.popup_border))
                    .into_any_element(),
                MenuEntry::Item(_) | MenuEntry::Submenu { .. } => {
                    let (label, shortcut, enabled, submenu, row_icon) = match entry {
                        MenuEntry::Item(i) => (
                            i.label.clone(),
                            i.shortcut.clone(),
                            i.enabled,
                            false,
                            i.icon.clone(),
                        ),
                        MenuEntry::Submenu { label, .. } => (label.clone(), None, true, true, None),
                        MenuEntry::Separator
                        | MenuEntry::Hint(_)
                        | MenuEntry::Header(_)
                        | MenuEntry::Section(_) => {
                            unreachable!()
                        }
                    };
                    let extra = match entry {
                        MenuEntry::Item(i) => i.extra.clone(),
                        _ => RowExtra::default(),
                    };
                    let selected = self.selected == Some(ix);
                    let entity = entity.clone();
                    // The "⋮" at the row's right end, on the hovered or
                    // selected row (diff-forms branch-12, -13; more-02):
                    // `MENU_MORE_BUTTON` square, `ghostButton.off.background.
                    // hovered` under the pointer.
                    let more = extra.more.as_ref().filter(|_| enabled).map(|_| {
                        let entity = entity.clone();
                        div()
                            .id(ElementId::NamedInteger("menu-more".into(), ix as u64))
                            .flex_shrink_0()
                            .ml(px(m.menu_more_gap))
                            .size(px(m.menu_more_button))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m.menu_more_radius))
                            .when(!selected, |d| d.invisible())
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                entity.update(cx, |this, cx| this.open_into(ix, window, cx));
                            })
                            .child(icon(
                                "expui/general/moreVertical",
                                m.icon_size,
                                theme.list_text_focused,
                            ))
                    });
                    let dot =
                        (extra.dot.is_some() || extra.icon_room || (submenu && room)).then(|| {
                            div()
                                .w(px(m.menu_dot_slot))
                                .h(px(m.icon_size))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .when_some(extra.dot, |slot, color| {
                                    if cfg!(target_os = "windows") {
                                        slot.child(icon("weep/git-dot", m.icon_size, color))
                                    } else {
                                        slot.justify_center().child(
                                            div().size(px(m.menu_dot)).rounded_full().bg(color),
                                        )
                                    }
                                })
                        });
                    let label_color = extra
                        .color
                        .filter(|_| enabled)
                        .or(extra.title.then_some(theme.text_secondary));
                    let capped = self.max_width.is_some();
                    // The row's text colour, which the chevron takes too.
                    let text_color = if !enabled {
                        theme.text_disabled
                    } else if selected && !tools {
                        theme.list_text_focused
                    } else {
                        theme.list_text
                    };
                    div()
                        .id(ElementId::NamedInteger("menu-row".into(), ix as u64))
                        .h(px(row_height))
                        .pl(px(m.menu_row_pad_x + indents[ix]))
                        .pr(px(m.menu_row_pad_x))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .rounded(px(m.popup_row_radius))
                        .whitespace_nowrap()
                        .text_color(text_color)
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .when(selected, |d| {
                                    d.bg(if tools {
                                        theme.popup_border
                                    } else {
                                        theme.list_bg_focused
                                    })
                                })
                                .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                                .on_mouse_move({
                                    let entity = entity.clone();
                                    move |_, window, cx| {
                                        entity.update(cx, |this, cx| {
                                            this.hover_row(ix, submenu, window, cx)
                                        })
                                    }
                                })
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |this, cx| this.activate(ix, window, cx))
                                })
                        })
                        .child(
                            div()
                                .id(ElementId::NamedInteger("menu-label".into(), ix as u64))
                                .flex_1()
                                // Cut to the window's width, the label ends in "…".
                                .min_w_0()
                                .overflow_hidden()
                                .h_full()
                                .flex()
                                .items_center()
                                .gap(px(m.popup_row_icon_gap))
                                .children(row_icon.map(|i| icon(&i.path, m.icon_size, i.color)))
                                .children(dot)
                                .child(
                                    div()
                                        .overflow_hidden()
                                        // A capped menu cuts the detail, not the name.
                                        .when(capped && extra.detail.is_some(), |d| {
                                            d.flex_shrink_0()
                                        })
                                        .when_some(label_color, |d, c| d.text_color(c))
                                        .child(
                                            crate::label::fitted(label)
                                                .highlights(extra.highlights(&theme)),
                                        ),
                                )
                                .children(extra.detail.clone().map(|d| {
                                    div()
                                        .ml(px(m.menu_detail_gap - m.popup_row_icon_gap))
                                        .text_color(theme.text_secondary)
                                        .when(!capped, |d| d.flex_shrink_0())
                                        .when(capped, |d| {
                                            d.min_w_0().overflow_hidden().text_overflow(
                                                gpui::TextOverflow::Truncate("...".into()),
                                            )
                                        })
                                        .child(d)
                                }))
                                .when_some(extra.tooltip.clone().filter(|_| enabled), |d, t| {
                                    d.tooltip(crate::tooltip::Tooltip::in_menu(t))
                                }),
                        )
                        .children(more)
                        .children(shortcut.map(|s| {
                            div()
                                .flex_shrink_0()
                                .ml(px(m.menu_shortcut_gap))
                                .text_color(if enabled || extra.title {
                                    theme.text_secondary
                                } else {
                                    theme.text_disabled
                                })
                                .child(s)
                        }))
                        // WEEP's own chevron in the label's colour (Fleet's
                        // `#E0E1E4` ink 4.5 x 9, its right end 19.5 from the
                        // frame's edge, centred on the row; the menu lane).
                        .when(submenu, |d| {
                            d.child(
                                icon("weep/menu-chevron", m.icon_size, text_color)
                                    .ml(px(m.menu_submenu_gap)),
                            )
                        })
                        .into_any_element()
                }
            });
        let child = self.child.as_ref().map(|(_, c, _)| c.clone());
        // A filter menu's field heads the rows; the frame's pads count from
        // its outer edge, inside the 1 px border.
        let field = self.filter.as_ref().map(|filter| {
            if filter.search_row {
                // remote-01: the magnifier at the rows' text inset, the
                // text 4 after it, a 1 px `popup.separator` rule under the
                // 24 px row with the pads around it.
                return div()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(m.popup_field_height))
                            .pl(px(m.popup_row_pad_x))
                            .flex()
                            .items_center()
                            .gap(px(m.popup_row_icon_gap))
                            .child(icon(
                                "expui/general/search",
                                m.icon_size,
                                theme.icon_secondary,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .child(filter.input.clone()),
                            ),
                    )
                    .child(
                        div()
                            .my(px(m.popup_pad))
                            .h(px(1.))
                            .mx(px(self.separator_inset(&m)))
                            .bg(separator_color),
                    );
            }
            let focused = filter.input.read(cx).is_focused(window);
            // The focus outline is a ring of its own around the field (2 px
            // `inputField.focusOutline`, history-02), drawn as a box behind it.
            let ring = if focused { m.focus_outline } else { 0. };
            let field = div()
                .size_full()
                .flex()
                .items_center()
                .px(px(m.filter_menu_field_pad_x))
                .rounded(px(m.input_radius))
                .map(|d| {
                    if focused {
                        d.bg(theme.popup_bg.blend(theme.input_bg))
                            .border(crate::theme::device_line(window, m.input_focus_border))
                            .border_color(theme.input_focus_border)
                    } else {
                        d.bg(theme.input_bg)
                            .border_1()
                            .border_color(theme.input_border)
                    }
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(filter.input.clone()),
                );
            div()
                .flex_shrink_0()
                .mx(px(m.filter_menu_pad - m.popup_pad - ring))
                .mt(px(-ring))
                .mb(px(m.filter_menu_field_gap - ring))
                .h(px(m.filter_menu_field_height + 2. * ring))
                .p(px(ring))
                .rounded(px(m.input_radius + ring))
                .when(focused, |d| d.bg(theme.input_focus_outline))
                .child(field)
        });
        let pads = self.filter_pads(&m);
        let usable = f32::from(self.laid.size.height - self.row_inset(&m) - self.bottom_inset(&m));
        let page = ((usable + gap) / (row_height + gap)) as usize;
        let frame = self
            .frame(div(), page, cx)
            .absolute()
            .left(self.laid.left())
            .top(self.laid.top())
            .w(self.laid.size.width)
            .h(self.laid.size.height)
            .flex()
            .flex_col()
            .map(|d| match pads {
                Some(_) if !self.boxed_filter() => d.p(px(m.popup_pad + inner)),
                Some((_, bottom)) => d
                    .pt(px(m.filter_menu_pad - self.border))
                    .pb(px(bottom - self.border))
                    .px(px(m.popup_pad - self.border)),
                None => d.p(px(m.popup_pad + inner)),
            })
            .rounded(px(m.popup_radius))
            .map(|d| crate::theme::with_border(d, px(self.border)))
            .border_color(theme.popup_border)
            .bg(theme.popup_bg)
            .map(|d| theme.ui_text(d))
            .text_color(theme.popup_text)
            .shadow(vec![BoxShadow {
                color: theme.shadow_medium,
                offset: point(px(0.), px(m.menu_shadow_y)),
                blur_radius: px(m.menu_shadow_blur),
                spread_radius: px(0.),
                inset: false,
            }])
            .children(field)
            .map(|frame| {
                // Cut to the window's height, the rows scroll: a plain menu's
                // bar against the frame's border, a filter menu's beside
                // its rows as the other popups'.
                let list = div()
                    .id("menu-rows")
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(gap))
                    .on_scroll(cx.listener(Self::scroll_rows))
                    .children(rows);
                if self.filter.is_some() {
                    frame.child(
                        popup_list(list, "menu-scrollbar", &self.scroll, &theme, &m)
                            .flex_1()
                            .w_full(),
                    )
                } else {
                    frame
                        .child(scrolling_list(list, &self.scroll).flex_1().w_full())
                        .child(menu_scrollbar("menu-scrollbar", &self.scroll, &theme, &m))
                }
            });
        // The box in window coordinates, and an open submenu beside it (a
        // child of the box would be placed against the box's origin).
        deferred(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .child(frame)
                .children(child),
        )
        .into_any_element()
    }
}

impl ContextMenu {
    /// The menu in the tui skin: a box of whole cells on the window's grid,
    /// a row per entry (`  Label      ⌘C `), separators as rules joining the
    /// frame, `▸` closing a submenu row, the selected row filled.
    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let entity = cx.entity();
        let focused = self.focus_handle.is_focused(window)
            || self
                .filter
                .as_ref()
                .is_some_and(|f| f.input.read(cx).is_focused(window));
        let inner = self
            .entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item(i) => {
                    2 + Cell::text_cols(&i.label)
                        + if i.icon.is_some() || i.extra.dot.is_some() || i.extra.icon_room {
                            2
                        } else {
                            0
                        }
                        + i.extra
                            .detail
                            .as_ref()
                            .map(|d| 1 + Cell::text_cols(d))
                            .unwrap_or(0)
                        + i.extra.more.as_ref().map(|_| 3).unwrap_or(0)
                        + i.shortcut
                            .as_ref()
                            .map(|s| 3 + Cell::text_cols(s))
                            .unwrap_or(0)
                }
                MenuEntry::Submenu { label, .. } => {
                    2 + Cell::text_cols(label) + 3 + if self.dot_room() { 2 } else { 0 }
                }
                MenuEntry::Hint(text) | MenuEntry::Header(text) | MenuEntry::Section(text) => {
                    2 + Cell::text_cols(text)
                }
                MenuEntry::Separator => 0,
            })
            .max()
            .unwrap_or(0)
            .max(12);
        // A filter menu: its field on the first row, a rule under it, the
        // rows under a section one cell further in.
        let head = if self.filter.is_some() { 2 } else { 0 };
        let inner = if self.filter.is_some() {
            inner.max(20)
        } else {
            inner
        };
        let viewport = window.viewport_size();
        let max_cols = Cell::fit(viewport.width, cell.w).max(4);
        let max_rows = Cell::fit(viewport.height, cell.h).max(3);
        let cols = (inner + 2).min(max_cols);
        let rows = (self.entries.len() + head + 2).min(max_rows);
        let width = cell.cols(cols);
        let (left, top, rows) = if let Some(dropdown) = &self.dropdown {
            let b = dropdown.trigger.bounds();
            let full = self
                .filter
                .as_ref()
                .map_or(rows, |f| f.all.len() + head + 2);
            let (col, row, count) = crate::menu_placement::dropdown_cells(
                (
                    Cell::fit(b.left(), cell.w),
                    Cell::fit(b.top(), cell.h),
                    Cell::fit(b.bottom(), cell.h),
                ),
                (cols, full),
                (max_cols, max_rows),
            );
            (cell.cols(col), cell.rows(row), count.min(rows).max(3))
        } else {
            let position = self.origin.point();
            let x = if self.from_right && self.parent.is_none() {
                position.x - width
            } else {
                position.x
            };
            let y = position.y.min(viewport.height - cell.rows(rows));
            (
                skin::floor_to(x.min(viewport.width - width).max(px(0.)), cell.w),
                skin::floor_to(y.max(px(0.)), cell.h),
                rows,
            )
        };
        let height = cell.rows(rows);
        self.laid = Bounds {
            origin: point(left, top),
            size: Size { width, height },
        };
        let total = self.entries.len();
        let visible = rows.saturating_sub(head + 2);
        crate::file_tree::reveal_rows(&mut self.tui_scroll, self.selected, total, visible);
        let start = self.tui_scroll.top;
        let mut rules: Vec<usize> = self
            .entries
            .iter()
            .skip(start)
            .take(visible)
            .enumerate()
            .filter(|(_, e)| matches!(e, MenuEntry::Separator))
            .map(|(ix, _)| ix + 1 + head)
            .collect();
        if head > 0 {
            rules.insert(0, 2);
        }
        let room = self.dot_room();
        let mut in_section = false;
        let indents: Vec<bool> = self
            .entries
            .iter()
            .map(|e| {
                in_section |= matches!(e, MenuEntry::Section(_));
                in_section
            })
            .collect();
        let rows_el: Vec<AnyElement> = self
            .entries
            .iter()
            .enumerate()
            .skip(start)
            .take(visible)
            .map(|(ix, entry)| {
                let (label, shortcut, enabled, submenu, row_icon) = match entry {
                    MenuEntry::Separator => {
                        return div().h(px(cell.h)).flex_shrink_0().into_any_element();
                    }
                    // A dim row of its own, never selected.
                    MenuEntry::Hint(text) | MenuEntry::Header(text) | MenuEntry::Section(text) => {
                        return div()
                            .h(px(cell.h))
                            .w_full()
                            .flex_shrink_0()
                            .px(px(cell.w))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(theme.text_tertiary)
                            .child(text.clone())
                            .into_any_element();
                    }
                    MenuEntry::Item(i) => (
                        i.label.clone(),
                        i.shortcut.clone(),
                        i.enabled,
                        false,
                        i.icon.clone(),
                    ),
                    MenuEntry::Submenu { label, .. } => (label.clone(), None, true, true, None),
                };
                let selected = self.selected == Some(ix);
                let extra = match entry {
                    MenuEntry::Item(i) => i.extra.clone(),
                    _ => RowExtra::default(),
                };
                let entity = entity.clone();
                // The "⋮" in a cell at the row's end while the row is
                // selected; the dot as a glyph in the icon's cell.
                let more = extra.more.as_ref().filter(|_| enabled).map(|_| {
                    let entity = entity.clone();
                    div()
                        .id(ElementId::NamedInteger("menu-more".into(), ix as u64))
                        .flex_shrink_0()
                        .w(cell.cols(2))
                        .pl(px(cell.w))
                        .when(!selected, |d| d.invisible())
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            entity.update(cx, |this, cx| this.open_into(ix, window, cx));
                        })
                        .child("⋮")
                });
                let dot =
                    (extra.dot.is_some() || extra.icon_room || (submenu && room)).then(|| {
                        div()
                            .flex_shrink_0()
                            .w(cell.cols(2))
                            .when_some(extra.dot, |d, c| d.text_color(c).child("●"))
                    });
                let label_color = extra.color.filter(|_| enabled);
                let indent = if indents[ix] { 2. } else { 1. };
                div()
                    .id(ElementId::NamedInteger("menu-row".into(), ix as u64))
                    .h(px(cell.h))
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .pl(px(cell.w * indent))
                    .pr(px(cell.w))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(if enabled {
                        theme.list_text
                    } else {
                        theme.text_disabled
                    })
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .when(selected && focused, |d| {
                                d.bg(theme.list_bg_focused)
                                    .text_color(theme.list_text_focused)
                            })
                            .when(selected && !focused, |d| d.bg(theme.list_bg_selected))
                            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .on_mouse_move({
                                let entity = entity.clone();
                                move |_, window, cx| {
                                    entity.update(cx, |this, cx| {
                                        this.hover_row(ix, submenu, window, cx)
                                    })
                                }
                            })
                            .on_click(move |_, window, cx| {
                                entity.update(cx, |this, cx| this.activate(ix, window, cx))
                            })
                    })
                    // An icon is a glyph in its cell, then a blank cell.
                    .children(row_icon.map(|i| {
                        div()
                            .flex_shrink_0()
                            .w(cell.cols(2))
                            .text_color(i.color)
                            .child(i.glyph)
                    }))
                    .children(dot)
                    .child(
                        div()
                            .id(ElementId::NamedInteger("menu-label".into(), ix as u64))
                            .flex_1()
                            .flex()
                            .overflow_hidden()
                            .child(
                                div().when_some(label_color, |d, c| d.text_color(c)).child(
                                    gpui::StyledText::new(label)
                                        .with_highlights(extra.highlights(&theme)),
                                ),
                            )
                            .children(extra.detail.clone().map(|d| {
                                div()
                                    .pl(px(cell.w))
                                    .text_color(theme.text_tertiary)
                                    .child(d)
                            }))
                            .when_some(extra.tooltip.clone().filter(|_| enabled), |d, t| {
                                d.tooltip(crate::tooltip::Tooltip::in_menu(t))
                            }),
                    )
                    .children(more)
                    .children(shortcut.map(|s| {
                        div()
                            .flex_shrink_0()
                            .pl(cell.cols(2))
                            .text_color(if enabled {
                                theme.text_tertiary
                            } else {
                                theme.text_disabled
                            })
                            .child(s)
                    }))
                    .when(submenu, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .pl(cell.cols(2))
                                .text_color(theme.text_secondary)
                                .child("▸"),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        let field = self.filter.as_ref().map(|filter| {
            div()
                .h(px(cell.h))
                .w_full()
                .flex_shrink_0()
                .child(filter.input.clone())
        });
        let rule_row = field.as_ref().map(|_| div().h(px(cell.h)).flex_shrink_0());
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .children(field)
            .children(rule_row)
            .children(rows_el)
            .into_any_element();
        let child = self.child.as_ref().map(|(_, c, _)| c.clone());
        let frame = skin::boxed(
            cell,
            cols,
            rows,
            Vec::new(),
            rules,
            body,
            theme.popup_bg,
            if focused {
                theme.border_focused
            } else {
                theme.border
            },
            &theme,
            m,
        )
        .map(|frame| self.frame(frame, visible, cx))
        .on_scroll(cx.listener(move |this, event, window, cx| {
            cx.stop_propagation();
            if this.tui_scroll.wheel(event, cell, total, visible) {
                this.selected = None;
                this.scroll_rows(event, window, cx);
                cx.notify();
            }
        }))
        .absolute()
        .left(left)
        .top(top)
        .text_color(theme.popup_text);
        // The box in window coordinates, and an open submenu beside it.
        deferred(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_0()
                .child(frame)
                .children(child),
        )
        .into_any_element()
    }
}

// `native_items` and what follows it were added after the tests; moving them is not this
// change's to do.
#[allow(clippy::items_after_test_module)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_pages_stop_on_enabled_rows_and_only_arrows_wrap() {
        let go = |row, mv| menu_selection(&[1, 3, 5, 6], row, mv, 2);
        assert_eq!(go(None, Move::Home), Some(1));
        assert_eq!(go(None, Move::End), Some(6));
        assert_eq!(go(Some(1), Move::PageDown), Some(5));
        assert_eq!(go(Some(3), Move::PageUp), Some(1));
        assert_eq!(go(Some(6), Move::PageDown), Some(6));
        assert_eq!(go(Some(6), Move::Down), Some(1));
        assert_eq!(go(Some(1), Move::Up), Some(6));
        assert_eq!(menu_selection(&[], None, Move::End, 0), None);
    }

    #[test]
    fn keys_during_loading_match_live_navigation_and_skip_disabled_rows() {
        for rows in [&[][..], &[2][..], &[0, 2, 5][..]] {
            for query in ["", " ", "main"] {
                for keys in [
                    "", "U", "D", "UUD", "UD", "DU", "DDDDD", "UUUU", "ED", "HU", "E", "DH",
                ] {
                    let mut pending = PendingSelection::for_query(query);
                    let mut selected = rows.first().copied().filter(|_| !query.trim().is_empty());
                    for key in keys.bytes() {
                        let mv = match key {
                            b'E' => Move::End,
                            b'H' => Move::Home,
                            b'D' => Move::Down,
                            _ => Move::Up,
                        };
                        pending.step(mv);
                        selected = menu_selection(rows, selected, mv, 5);
                    }
                    assert_eq!(
                        pending.resolve(rows),
                        selected,
                        "{keys} on {rows:?} for {query:?}"
                    );
                }
            }
        }
    }

    fn labels(entries: &[MenuEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item(i) => i.label.to_string(),
                MenuEntry::Section(t) | MenuEntry::Header(t) => format!("[{t}]"),
                MenuEntry::Separator => "-".to_string(),
                MenuEntry::Hint(t) => format!("({t})"),
                MenuEntry::Submenu { label, .. } => format!("{label} >"),
            })
            .collect()
    }

    #[test]
    fn rows_under_a_separator_sit_where_the_column_lays_them() {
        let m = Metrics::at(1.);
        let row = |label: &str| MenuEntry::custom(label.to_string(), |_, _| {});
        let entries = [
            row("Tools..."),
            MenuEntry::Separator,
            row("AI Assistant"),
            MenuEntry::Separator,
            row("Layout"),
        ];
        let at = |ix, line| offset_of(&entries, ix, m.menu_row_height, line, 2., &m);
        assert_eq!(at(0, 1.), 0.);
        assert_eq!(at(1, 1.), 28.);
        // A block is the line and a pad above and below it.
        let block = 2. * m.menu_separator_pad;
        assert_eq!(at(2, 1.), 28. + 1. + block);
        assert_eq!(at(4, 1.), 56. + 2. * (1. + block));
        // Linux at scale 2: one device px, Fleet's 12.5 block (6 + 0.5 + 6).
        if cfg!(target_os = "linux") {
            assert_eq!(at(2, 0.5), 40.5);
            assert_eq!(at(4, 0.5), 81.);
        }
        // Zoom 1.1 at scale 2: nine 30.8 px rows are laid 31 each.
        let z = Metrics::at(1.1);
        let rows: Vec<MenuEntry> = (0..9).map(|i| row(&format!("{i}"))).collect();
        let laid = offset_of(&rows, 9, z.menu_row_height, 0.5, 2., &z);
        assert!((laid - 279.).abs() < 1e-3, "{laid}");
    }

    #[test]
    fn a_tool_matches_its_alias_without_highlighting_unrelated_letters() {
        let mut history = MenuEntry::custom("History", |_, _| {});
        history.extra_mut().unwrap().alias = Some("Git History".into());
        let all = [MenuEntry::custom("Git", |_, _| {}), history];
        let mut filtered = filter_entries(&all, "git");
        assert_eq!(labels(&filtered), ["Git", "History"]);
        assert!(filtered[1].extra_mut().unwrap().matches.is_empty());
        assert_eq!(labels(&filter_entries(&all, "ist")), ["History"]);
    }

    #[test]
    fn file_aliases_filter_open_tabs_by_folder() {
        let entries = ["src", "tests"].map(|dir| {
            let mut row = MenuEntry::custom("stock.rs", |_, _| {});
            row.extra_mut().unwrap().alias = Some(format!("{dir}/stock.rs").into());
            row
        });
        let mut filtered = filter_entries(&entries, "tests");
        assert_eq!(filtered.len(), 1);
        let extra = filtered[0].extra_mut().unwrap();
        assert_eq!(extra.alias.as_deref(), Some("tests/stock.rs"));
        assert!(extra.matches.is_empty());
    }

    #[test]
    fn a_filter_keeps_matching_rows_and_their_sections() {
        let row = |label: &str| MenuEntry::custom(label.to_string(), |_, _| {});
        let all = vec![
            row("all users"),
            row("me"),
            MenuEntry::Separator,
            MenuEntry::Section("Recent".into()),
            row("hunks (git root)"),
            row("src/main.rs"),
            MenuEntry::Section("Other".into()),
            row("README.md"),
        ];
        assert_eq!(labels(&filter_entries(&all, "")).len(), all.len());
        assert_eq!(
            labels(&filter_entries(&all, "MAIN")),
            ["[Recent]", "src/main.rs"]
        );
        assert_eq!(
            labels(&filter_entries(&all, "r")),
            [
                "all users",
                "[Recent]",
                "hunks (git root)",
                "src/main.rs",
                "[Other]",
                "README.md"
            ]
        );
        assert!(filter_entries(&all, "zzz").is_empty());
        // A section never takes the selection.
        assert!(!MenuEntry::Section("Recent".into()).selectable());
    }

    #[test]
    fn remote_search_never_selects_fetch_and_marks_only_the_matched_text() {
        let mut fetch = MenuEntry::custom("Fetch", |_, _| {});
        fetch.extra_mut().unwrap().hide_on_search = true;
        let rows = [
            fetch,
            MenuEntry::Separator,
            MenuEntry::custom("origin/é.FEature", |_, _| {}),
            MenuEntry::custom("origin/team/main", |_, _| {}),
        ];
        assert_eq!(
            labels(&filter_entries(&rows, "")),
            ["Fetch", "-", "origin/é.FEature", "origin/team/main"]
        );
        let results = filter_entries(&rows, "fe");
        assert_eq!(labels(&results), ["origin/é.FEature"]);
        assert!(results[0].selectable());
        let MenuEntry::Item(item) = &results[0] else {
            panic!("branch")
        };
        assert_eq!(&item.label[item.extra.matches[0].clone()], "FE");
        assert!(filter_entries(&rows, "fetch").is_empty());
        assert_eq!(labels(&filter_entries(&rows, ".")), ["origin/é.FEature"]);
    }

    #[test]
    fn a_hint_closes_a_menu_unselected() {
        // The run icon's menu: two rows with icons, then the hint, which
        // keyboard and pointer pass over.
        let row = |label: &str| {
            let mut entry = MenuEntry::custom(label.to_string(), |_, _| {});
            if let MenuEntry::Item(item) = &mut entry {
                item.icon = Some(MenuIcon {
                    path: "weep/run-gutter".into(),
                    color: gpui::black(),
                    glyph: "▶",
                });
            }
            entry
        };
        let entries = [
            row("Run 'debug fixture'"),
            row("Debug 'debug fixture'"),
            MenuEntry::Hint("⇧Click on icon to Run, ⌥Click to Debug".into()),
        ];
        let selectable: Vec<bool> = entries.iter().map(MenuEntry::selectable).collect();
        assert_eq!(selectable, [true, true, false]);
        let copy = entries[2].clone_entry();
        assert!(matches!(copy, MenuEntry::Hint(t) if t.starts_with("⇧Click")));
        let copy = entries[0].clone_entry();
        assert!(
            matches!(copy, MenuEntry::Item(i) if i.icon.as_ref().is_some_and(|i| i.glyph == "▶"))
        );
    }

    #[test]
    fn a_branch_row_keeps_its_extras_and_a_submenu_its_search() {
        // The branch menu's rows: detail, room, "⋮" rows and tooltip survive
        // the copies a filter and a child menu make.
        let mut row = MenuEntry::custom("feature", |_, _| {});
        if let Some(extra) = row.extra_mut() {
            extra.detail = Some("↑0 ↓0".into());
            extra.icon_room = true;
            extra.tooltip = Some("Checkout 'feature'".into());
            extra.more = Some(Rc::new(vec![
                MenuEntry::custom("Push", |_, _| {}),
                MenuEntry::Separator,
                MenuEntry::custom("Delete", |_, _| {}),
            ]));
        }
        let copy = row.clone_entry();
        let MenuEntry::Item(item) = &copy else {
            panic!("a row");
        };
        assert_eq!(item.extra.detail.as_deref(), Some("↑0 ↓0"));
        assert!(item.extra.icon_room && item.extra.dot.is_none());
        assert_eq!(item.extra.tooltip.as_deref(), Some("Checkout 'feature'"));
        assert_eq!(
            labels(item.extra.more.as_ref().unwrap()),
            ["Push", "-", "Delete"]
        );
        let remote = MenuEntry::filtered_submenu("Remote Branches", "Search", vec![row]);
        assert!(matches!(
            remote.clone_entry(),
            MenuEntry::Submenu { filter: Some(f), .. } if f == "Search"
        ));
        // The search row filters by the label, not the detail.
        let all = vec![copy, MenuEntry::custom("origin/main", |_, _| {})];
        assert_eq!(labels(&filter_entries(&all, "fea")), ["feature"]);
        assert!(filter_entries(&all, "↑0").is_empty());
    }
}

/// macOS: the rows of an in-window menu as the menu bar's items (a bar menu
/// per submenu of the main menu). A greyed row stays greyed; a row for an
/// action nothing in the focus path handles greys itself through the system.
/// Hints, headers and sections have no place in the bar.
pub fn native_items(entries: &[MenuEntry]) -> Vec<gpui::MenuItem> {
    let mut items: Vec<gpui::MenuItem> = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Item(row) => items.push(gpui::MenuItem::Action {
                name: row.label.clone(),
                action: row.action.boxed_clone(),
                os_action: None,
                checked: false,
                disabled: !row.enabled,
            }),
            MenuEntry::Separator => {
                if !matches!(items.last(), None | Some(gpui::MenuItem::Separator)) {
                    items.push(gpui::MenuItem::Separator);
                }
            }
            MenuEntry::Submenu { label, entries, .. } => items.push(gpui::MenuItem::submenu(
                gpui::Menu::new(label.clone()).items(native_items(entries)),
            )),
            MenuEntry::Hint(_) | MenuEntry::Header(_) | MenuEntry::Section(_) => {}
        }
    }
    if matches!(items.last(), Some(gpui::MenuItem::Separator)) {
        items.pop();
    }
    items
}
