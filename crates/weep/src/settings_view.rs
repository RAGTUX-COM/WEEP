//! The Settings tool (`open-settings`): Fleet's settings pages as a tab in
//! the editor island. A 720 px column centred in the island holds the
//! search field, the scope row (Global, the workspace, Plugins), a section
//! tree on the left and the cards of controls on the right, which scroll
//! under the fixed tree. Every control writes its key to WEEP's
//! `settings.json` at once (`settings::set_value`), as Fleet's do. Measured
//! in batch 8 (`docs/fleet-probe.md`, seventh pass; `theme.rs::metrics`
//! `SETTINGS_*`). The schema of pages, keys and defaults is
//! `settings_schema.rs`.

use crate::actions::{EditKeymapFile, EditSettingsFile, PopupPageDown, PopupPageUp};
use crate::assets::icon;
use crate::dialog::dropdown_box;
use crate::input::{InputEvent, TextInput};
use crate::scrollbar::scrollbar;
use crate::search_tool::frame;
use crate::settings::{self, AppSettings};
use crate::settings_schema::{
    global_sections, option_label, values_equal, Group, Item, Kind, Section,
};
use crate::skin::{self, Cell, Skin};
use crate::theme::metrics::SETTINGS_OPTIONS_ROWS;
use crate::theme::{Metrics, Theme};
use gpui::{
    deferred, div, point, prelude::*, px, App, Bounds, BoxShadow, Context, DispatchPhase,
    ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle, Hitbox,
    HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent,
    ScrollHandle, SharedString, StyledText, Window,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use weep_settings::reset;

/// A row of the section tree: a section, or one of its titled groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TreeRow {
    Section(usize),
    Group(usize, usize),
}

impl TreeRow {
    fn section(self) -> usize {
        match self {
            TreeRow::Section(s) | TreeRow::Group(s, _) => s,
        }
    }

    fn visible(self, collapsed: &HashSet<usize>) -> Self {
        match self {
            Self::Group(section, _) if collapsed.contains(&section) => Self::Section(section),
            _ => self,
        }
    }
}

/// What a page scrolled to `row`'s part does to the list, the page having
/// been in section `was`: the row to select, and whether its section's
/// groups are shown first. A collapsed section opens when the page comes
/// into it; collapsed while the page is in it, it stays so and is the row.
fn entered(row: TreeRow, was: Option<usize>, collapsed: bool) -> (TreeRow, bool) {
    let section = row.section();
    let open = collapsed && was != Some(section);
    if collapsed && !open {
        (TreeRow::Section(section), false)
    } else {
        (row, open)
    }
}

/// Fleet's Settings search on one text (Linux probe 2026-12-18, lane C):
/// the query's chars in order, case ignored; the first anywhere, each next
/// one right after the one before or at the start of a later word; one
/// after a space in the query, or an upper-case one after a lower-case one
/// (a camel hump, "fontSize"), only at a word's start. So "sh wh" finds
/// "Show whitespace", "git" finds "Show Gradle / Maven project
/// auto-import widget in the top-right corner", "tab" finds "Docker
/// executable" and the words' order counts. A match starting inside a word
/// holds three chars together first. The matched chars' byte
/// ranges, a run of them as one range, two runs with only spaces between
/// them as one (Fleet washes "Font size" whole for "font size"); None
/// without a match, Some(empty) for an empty query. Fleet's ranking was not seen and is not needed: the
/// page keeps its order.
fn search_match(query: &str, text: &str) -> Option<Vec<std::ops::Range<usize>>> {
    // Each query char, lower-cased, and whether it must start a word.
    let mut wanted: Vec<(char, bool)> = Vec::new();
    let mut after_space = false;
    let mut prev: Option<char> = None;
    for c in query.chars() {
        if c.is_whitespace() {
            after_space = true;
            continue;
        }
        let hump = c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase());
        wanted.push((
            c.to_lowercase().next().unwrap_or(c),
            !wanted.is_empty() && (after_space || hump),
        ));
        after_space = false;
        prev = Some(c);
    }
    if wanted.is_empty() {
        return Some(Vec::new());
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|(_, c)| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let starts: Vec<bool> = (0..chars.len())
        .map(|j| {
            let c = chars[j].1;
            j == 0 || {
                let p = chars[j - 1].1;
                (!p.is_alphanumeric() && c.is_alphanumeric())
                    || (p.is_lowercase() && c.is_uppercase())
            }
        })
        .collect();
    // A match starting inside a word holds its first three chars together
    // (the first word's, when shorter): Fleet's "tab" took "executable"
    // but neither "indenTAtion Based" nor "sTAtus Bar" (lane C: "tab" found
    // 5 rows, Code 1, Tabs 3, Docker 1).
    let first_word = wanted.iter().skip(1).take_while(|(_, word)| !word).count() + 1;
    let lead = first_word.min(3);
    // Depth first, a run's next char before a later word's start, so the
    // ranges come out as long as they can; dead ends remembered.
    struct Walk<'a> {
        wanted: &'a [(char, bool)],
        lower: &'a [char],
        starts: &'a [bool],
        lead: usize,
        dead: HashSet<(usize, usize, usize)>,
        out: Vec<usize>,
    }
    impl Walk<'_> {
        /// Matches `wanted[i..]` after a match at `prev`, the next `need`
        /// chars right after it.
        fn go(&mut self, i: usize, prev: Option<usize>, need: usize) -> bool {
            if i == self.wanted.len() {
                return true;
            }
            let key = (i, prev.unwrap_or(usize::MAX), need);
            if self.dead.contains(&key) {
                return false;
            }
            let (c, word) = self.wanted[i];
            let len = self.lower.len();
            let mut tries: Vec<usize> = Vec::new();
            match prev {
                None => {
                    // The first char: a word's start first, then anywhere.
                    tries.extend((0..len).filter(|&j| self.starts[j]));
                    tries.extend((0..len).filter(|&j| !self.starts[j]));
                }
                Some(p) if need > 0 => tries.extend((p + 1 < len).then_some(p + 1)),
                Some(p) => {
                    if !word && p + 1 < len {
                        tries.push(p + 1);
                    }
                    // Past the next char, which was tried as the run's own.
                    let after = if word { p + 1 } else { p + 2 };
                    tries.extend((after..len).filter(|&j| self.starts[j]));
                }
            }
            for j in tries {
                if self.lower[j] != c {
                    continue;
                }
                let next = match prev {
                    None if !self.starts[j] => self.lead - 1,
                    None => 0,
                    Some(_) => need.saturating_sub(1),
                };
                self.out.push(j);
                if self.go(i + 1, Some(j), next) {
                    return true;
                }
                self.out.pop();
            }
            self.dead.insert(key);
            false
        }
    }
    let mut walk = Walk {
        wanted: &wanted,
        lower: &lower,
        starts: &starts,
        lead,
        dead: HashSet::new(),
        out: Vec::new(),
    };
    if !walk.go(0, None, 0) {
        return None;
    }
    let at = walk.out;
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for j in at {
        let (start, c) = chars[j];
        let end = start + c.len_utf8();
        match ranges.last_mut() {
            Some(r) if text[r.end..start].chars().all(char::is_whitespace) => r.end = end,
            _ => ranges.push(start..end),
        }
    }
    Some(ranges)
}

#[derive(Default)]
struct SettingsQuery {
    text: String,
    alias: Option<String>,
    labels: std::cell::RefCell<HashMap<&'static str, bool>>,
}

impl SettingsQuery {
    fn new(input: &str) -> Self {
        let text = input
            .trim()
            .trim_end_matches(':')
            .trim_end()
            .trim_matches('"');
        let cursor = |word: &str| word.eq_ignore_ascii_case("cursor");
        let alias = text.split_whitespace().any(cursor).then(|| {
            text.split_whitespace()
                .map(|w| if cursor(w) { "caret" } else { w })
                .collect::<Vec<_>>()
                .join(" ")
        });
        Self {
            text: text.to_owned(),
            alias,
            ..Self::default()
        }
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn ranges(&self, label: &str) -> Option<Vec<std::ops::Range<usize>>> {
        search_match(&self.text, label).or_else(|| search_match(self.alias.as_ref()?, label))
    }

    fn matches(&self, section: &'static str, title: Option<&'static str>, item: &Item) -> bool {
        if self.text.is_empty() {
            return true;
        }
        let key = self.text.as_str();
        if item.key.eq_ignore_ascii_case(key)
            || (key.contains('.')
                && item
                    .key
                    .get(..key.len())
                    .is_some_and(|s| s.eq_ignore_ascii_case(key)))
        {
            return true;
        }
        let mut labels = self.labels.borrow_mut();
        let mut found = |text| {
            *labels
                .entry(text)
                .or_insert_with(|| self.ranges(text).is_some())
        };
        found(item.label) || title.is_some_and(&mut found) || found(section)
    }
}

fn selection_top(anchors: &HashMap<TreeRow, f32>, row: TreeRow, lead: f32, max: f32) -> f32 {
    let y = anchors.get(&row).copied().unwrap_or_default();
    match row {
        TreeRow::Section(_) => y,
        TreeRow::Group(..) => y - lead,
    }
    .clamp(0., max)
}

/// The page list's row for a page scrolled to `at`: the last of `starts`
/// (each listed row with where its part of the page begins, in the page's
/// order) at or above it, the first while the page is above them all.
fn row_at(starts: &[(TreeRow, f32)], at: f32) -> Option<TreeRow> {
    starts
        .iter()
        .take_while(|(_, start)| *start <= at)
        .last()
        .or(starts.first())
        .map(|(row, _)| *row)
}

/// Where on the page `row_at` reads, for a page scrolled to `y` of `max` in
/// a view `view` long: the view's top, moving down through the view over
/// the last view's length of the scroll, so the rows of the page's end,
/// which never reach the top, are selected in turn and the last at the end.
fn probe(y: f32, max: f32, view: f32) -> f32 {
    let span = view.min(max);
    if span <= 0. {
        return y;
    }
    y + view * ((y - (max - span)) / span).clamp(0., 1.)
}

/// Whether the page list shows in a pane `pane` wide: while the column,
/// the pane less `inset` at each side, is `least` wide or more; a pane not
/// laid out yet (0) counts as wide. Fleet keeps its 200 px list in a 504 px
/// column, the cards and controls narrowing beside it
/// (`SETTINGS_LIST_MIN_COLUMN`).
fn list_fits(pane: f32, inset: f32, least: f32) -> bool {
    pane <= 0. || pane - 2. * inset >= least - 0.5
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PageLayout {
    tree: bool,
    stacked: bool,
    short: bool,
}

impl PageLayout {
    fn fit(size: gpui::Size<Pixels>, m: &Metrics) -> Self {
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let tree = list_fits(width, m.settings_column_inset, m.settings_list_min_column);
        let column = (width - 2. * m.settings_column_inset).min(m.settings_column_width);
        let page = if tree {
            (column - m.settings_tree_width - m.settings_content_gap)
                .max(m.settings_page_min_width())
        } else {
            column
        };
        let row = m.settings_card_pad_x + 2. * m.settings_label_width - m.settings_label_gap
            + m.settings_card_pad_right;
        let header = m.settings_field_top
            + m.settings_field_height
            + m.settings_scope_gap
            + m.settings_scope_height
            + m.settings_separator_gap
            + m.control_border;
        Self {
            tree,
            stacked: width > 0. && page < row,
            short: height > 0. && height < header + 4. * m.settings_row,
        }
    }
}

/// A row of an open dropdown's list.
#[derive(Clone, Debug, PartialEq)]
enum Choice {
    /// What the row writes and its label; a shell's row also its path,
    /// shown after the name, and whether it is the system's ("System" at
    /// the row's end).
    Value {
        json: Value,
        label: SharedString,
        detail: Option<SharedString>,
        system: bool,
    },
    Separator,
    /// "Edit Terminal Profiles...": settings.json at `terminal.profiles`.
    EditProfiles,
}

impl Choice {
    fn plain(json: Value, label: impl Into<SharedString>) -> Choice {
        Choice::Value {
            json,
            label: label.into(),
            detail: None,
            system: false,
        }
    }

    fn selectable(&self) -> bool {
        !matches!(self, Choice::Separator)
    }
}

/// The machine's font families, as gpui's text system lists them (sorted,
/// each once; names gpui keeps to itself, starting with a dot, left out),
/// read once a run: Fleet's Font dropdown lists every installed family.
fn font_families(cx: &App) -> &'static [SharedString] {
    static FONTS: std::sync::OnceLock<Vec<SharedString>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let mut seen = HashSet::new();
        cx.text_system()
            .all_font_names()
            .into_iter()
            .filter(|n| !n.starts_with('.') && seen.insert(n.clone()))
            .map(SharedString::from)
            .collect()
    })
}

/// The terminal font's first row, written as this text (Fleet's
/// `terminal.fontFamily` default).
const SAME_AS_EDITOR: &str = "Same as in the editor";

/// `PATH`'s folders.
fn path_var() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

fn profile_choices(mut profiles: Vec<crate::terminal::profiles::Entry>) -> Vec<Choice> {
    profiles.sort_by_key(|row| !row.system);
    let mut out: Vec<_> = profiles
        .into_iter()
        .map(|entry| Choice::Value {
            json: Value::String(entry.key().to_owned()),
            label: entry.profile.name.into(),
            detail: Some(entry.profile.program.into()),
            system: entry.system,
        })
        .collect();
    if !out.is_empty() {
        out.push(Choice::Separator);
    }
    out.push(Choice::EditProfiles);
    out
}

fn initial_choice(choices: &[Choice], value: &Value) -> Option<usize> {
    choices
        .iter()
        .position(|c| matches!(c, Choice::Value { json, .. } if values_equal(json, value)))
        .or_else(|| step_choice(choices, None, true))
}

/// The row an Up or Down moves the highlight to among `choices` from `at`,
/// over separators, stopping at the ends; from none, the first or last.
fn step_choice(choices: &[Choice], at: Option<usize>, forward: bool) -> Option<usize> {
    let rows: Vec<usize> = (0..choices.len())
        .filter(|&i| choices[i].selectable())
        .collect();
    let here = at.and_then(|a| rows.iter().position(|&r| r == a));
    let to = crate::list::step(
        here,
        rows.len(),
        if forward {
            crate::list::Move::Down
        } else {
            crate::list::Move::Up
        },
        1,
    )?;
    Some(rows[to])
}

/// What a path field refuses, in Fleet's words: "Path to Prettier binary"
/// takes an absolute path to a file that exists ("Cargo.toml" in the
/// workspace was refused, lane C); Docker's executable also a bare name
/// found on `PATH` (its default is `docker`). Empty is taken (the key's
/// default then applies).
fn path_error(key: &str, text: &str, path_var: &[PathBuf]) -> Option<&'static str> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    match key {
        "prettier.specificBinary" => {
            let path = std::path::Path::new(text);
            (!(path.is_absolute() && path.is_file())).then_some("Incorrect path for Workspace")
        }
        "docker.executable.path" => {
            let path = std::path::Path::new(text);
            let bare = !text.contains(['/', '\\']);
            let ok = if bare {
                weep_terminal::profile::find_program(text, path_var, cfg!(windows)).is_some()
            } else {
                path.is_file()
            };
            (!ok).then_some("Path is invalid")
        }
        _ => None,
    }
}

/// The JSON a number field writes for `text`: an integer where the key's
/// default is one (`editor.tabSize`, `editor.tabLimit`,
/// `editor.hoverTooltipDelayMs`), else a float (`editor.fontSize` 14.0, as
/// Fleet wrote it); None when the text is no such number.
fn number_value(text: &str, default: &Value) -> Option<Value> {
    let n = text.trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
    if default.is_i64() || default.is_u64() {
        (n.fract() == 0.).then(|| Value::from(n as i64))
    } else {
        serde_json::Number::from_f64(n).map(Value::Number)
    }
}

/// M10: which settings the page shows and writes: the user's (WEEP's file
/// over Fleet's) or the workspace's own, `.weep/settings.json` (read over
/// Fleet's `.fleet/settings.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Global,
    Workspace,
}

impl Scope {
    fn sections(self) -> &'static [Section] {
        match self {
            Scope::Global => global_sections(),
            Scope::Workspace => crate::settings_schema::workspace_sections(),
        }
    }

    fn group(self, title: &str) -> Option<(Scope, TreeRow)> {
        for (s, section) in self.sections().iter().enumerate() {
            if let Some(g) = section.groups.iter().position(|g| g.title == Some(title)) {
                return Some((self, TreeRow::Group(s, g)));
            }
        }
        match self {
            Self::Global => None,
            Self::Workspace => Self::Global.group(title),
        }
    }
}

/// M10: what the page asks of its workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsViewEvent {
    /// "Edit in settings.json" in the workspace scope: the workspace's file,
    /// with the key in it (none: the link under the page list).
    EditWorkspaceFile(Option<&'static str>),
}

/// M10: a toolchain kind present in the workspace, and the name of the
/// toolchain in use ("Rust 1.95.0").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolchainRow {
    pub kind: &'static str,
    pub label: SharedString,
}

/// The workspace's toolchain rows, asked for at each frame.
pub type ToolchainRows = Rc<dyn Fn(&App) -> Vec<ToolchainRow>>;

/// The web pack's step 2: which formatter rows' "On reformat" rows show
/// (their ids), asked at each frame.
pub type FormattingPresent = Rc<dyn Fn(&App) -> Vec<&'static str>>;

/// The registry lookups' keys whose rows show (the build tools present),
/// asked at each frame.
pub type LookupsPresent = Rc<dyn Fn(&App) -> Vec<&'static str>>;

pub struct SettingsView {
    search: Entity<TextInput>,
    /// M10: the workspace's folder, and the scope shown.
    root: PathBuf,
    scope: Scope,
    toolchains: Option<ToolchainRows>,
    /// The kinds of `toolchains` as last asked (`matches` reads them).
    present_kinds: Vec<&'static str>,
    /// The web pack's step 2: whether the workspace holds a file a
    /// formatter row runs on, asked at each frame, and the last answer:
    /// the "On reformat" rows show only then.
    formatting: Option<FormattingPresent>,
    /// The formatter rows whose "On reformat" rows show (by id).
    formatting_present: Vec<&'static str>,
    /// The registry lookups' rows that show, asked at each frame, and the
    /// last answer; without it none does.
    lookups: Option<LookupsPresent>,
    lookups_present: Vec<&'static str>,
    query: SettingsQuery,
    root_name: SharedString,
    selected: TreeRow,
    /// The sections of the scope shown whose groups the page list hides
    /// (the chevron's click; the page itself keeps them).
    collapsed: HashSet<usize>,
    list_shown: bool,
    pane_size: Rc<std::cell::Cell<gpui::Size<Pixels>>>,
    /// The text fields, one per key, made when first shown, and the row
    /// each is for.
    fields: HashMap<&'static str, Entity<TextInput>>,
    field_items: HashMap<&'static str, &'static Item>,
    /// A field's text set a moment after the typing stops, as Fleet's
    /// fields apply while typed into (`SETTINGS_FIELD_APPLY_MS`).
    pending: HashMap<&'static str, gpui::Task<()>>,
    /// The field that had the focus in the last frame, and its text when
    /// the focus came: a field left with another text is set, as Enter
    /// sets it (`follow_field_focus`).
    focused_field: Option<(&'static str, String)>,
    /// The key of the open dropdown; its list hangs under the control.
    /// Up and Down move `highlight` over its rows, Enter, Space or a click
    /// writes one (Fleet's list writes nothing before).
    dropdown: Option<&'static str>,
    shells: std::cell::OnceCell<Vec<weep_terminal::Profile>>,
    highlight: Option<usize>,
    options_scroll: ScrollHandle,
    /// Where each listed row's part of the page began in the last frame,
    /// from the page's top (a section's block, a group's title): what the
    /// list scrolls to and follows, wrapped descriptions included.
    anchors: Rc<std::cell::RefCell<HashMap<TreeRow, f32>>>,
    content_scroll: ScrollHandle,
    tree_scroll: ScrollHandle,
    /// None while a link or tree selection awaits the page's measured positions.
    scroll_seen: Option<f32>,
    tui_seen: usize,
    /// The section the page was last in: scrolled into another, that one's
    /// groups show in the list again (`entered`).
    page_section: Option<usize>,
    focus_handle: FocusHandle,
    /// The page list as a stop (`list.rs` walks it), each check box's and
    /// drop-down's own, and the page's stops in the order the last frame
    /// drew them (`focus_cycle.rs`).
    tree_focus: FocusHandle,
    /// The Plugins link's stop and the one of the list's "Edit in
    /// settings.json" (Fleet's Tab order: the field, Plugins, the list,
    /// its link, the page).
    plugins_focus: FocusHandle,
    tree_link_focus: FocusHandle,
    control_focus: HashMap<&'static str, FocusHandle>,
    page_stops: Vec<FocusHandle>,
    focused_control: Option<&'static str>,
    /// "Reset to default": the key of the modified row under the pointer
    /// and of the reset button under it (the button sits outside the row,
    /// so each keeps its own), each button's stop, and the one focused.
    reset_row: Option<&'static str>,
    reset_hover: Option<&'static str>,
    reset_focus: HashMap<&'static str, FocusHandle>,
    focused_reset: Option<&'static str>,
    /// The text field with the focus, for its ring.
    focused_field_now: Option<&'static str>,
    /// One device pixel, a popup's border on Linux (`theme::popup_border`),
    /// as of the last frame.
    hairline: f32,
    /// The tui skin's grid as last laid out, columns by rows of cells.
    tui_grid: Rc<std::cell::Cell<(usize, usize)>>,
    /// The lists' scroll bars on the island's frame (the tui skin).
    tui_bars: crate::skin::FrameBars,
    /// The tui skin's page and page list, scrolled by whole rows (rule 6).
    tui_scroll: skin::RowScroll,
    tui_tree_scroll: skin::RowScroll,
    /// Rows of the page and of the list, and the rows each shows, as last
    /// laid out (indexed by `TuiBar`).
    tui_extent: [(usize, usize); 2],
    /// The scroll bar being dragged.
    tui_drag: Option<TuiBar>,
}

/// The tui skin's two scroll bars: the page's, on the frame's right edge,
/// and the page list's, on the rule beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TuiBar {
    Page = 0,
    List = 1,
}

impl EventEmitter<SettingsViewEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

/// The stop after `at` among `stops` in Tab's order, around the end: where
/// the focus goes from a reset button that goes with its reset. `None`
/// when `at` is not a stop or is the only one.
fn after_stop<'a, T: PartialEq>(stops: &'a [T], at: &T) -> Option<&'a T> {
    let ix = stops.iter().position(|s| s == at)?;
    let next = crate::focus_cycle::next(Some(ix), stops.len(), true)?;
    (next != ix).then(|| &stops[next])
}

/// Fleet's default of a row, as JSON (`null`: unknown).
fn default_of(item: &Item) -> Value {
    serde_json::from_str(item.default).unwrap_or(Value::Null)
}

/// The current value of a key: the settings' merged value, else the schema's default.
fn current(item: &Item, cx: &App) -> Value {
    cx.global::<AppSettings>()
        .settings
        .get(item.key)
        .cloned()
        .unwrap_or_else(|| serde_json::from_str(item.default).unwrap_or(Value::Null))
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

impl SettingsView {
    pub fn new(
        root_name: impl Into<SharedString>,
        root: PathBuf,
        toolchains: Option<ToolchainRows>,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            let mut input = TextInput::new("Search", cx);
            input.pass_tab = true;
            input
        });
        cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Changed = event {
                this.query = SettingsQuery::new(this.search.read(cx).text());
                this.select_first_match(cx);
                cx.notify();
            }
        })
        .detach();
        SettingsView {
            search,
            root,
            scope: Scope::Global,
            toolchains,
            present_kinds: Vec::new(),
            formatting: None,
            formatting_present: Vec::new(),
            lookups: None,
            lookups_present: Vec::new(),
            query: SettingsQuery::default(),
            root_name: root_name.into(),
            selected: TreeRow::Section(0),
            collapsed: HashSet::new(),
            list_shown: true,
            pane_size: Default::default(),
            fields: HashMap::new(),
            field_items: HashMap::new(),
            pending: HashMap::new(),
            focused_field: None,
            dropdown: None,
            shells: Default::default(),
            highlight: None,
            options_scroll: ScrollHandle::new(),
            anchors: Default::default(),
            content_scroll: ScrollHandle::new(),
            tree_scroll: ScrollHandle::new(),
            scroll_seen: Some(0.),
            tui_seen: 0,
            page_section: Some(0),
            focus_handle: cx.focus_handle(),
            tree_focus: cx.focus_handle(),
            plugins_focus: cx.focus_handle(),
            tree_link_focus: cx.focus_handle(),
            control_focus: HashMap::new(),
            page_stops: Vec::new(),
            focused_control: None,
            reset_row: None,
            reset_hover: None,
            reset_focus: HashMap::new(),
            focused_reset: None,
            focused_field_now: None,
            hairline: 1.,
            tui_grid: Rc::new(std::cell::Cell::new((0, 0))),
            tui_bars: Default::default(),
            tui_scroll: skin::RowScroll::default(),
            tui_tree_scroll: skin::RowScroll::default(),
            tui_extent: [(0, 0); 2],
            tui_drag: None,
        }
    }

    /// M10: the scope's pages.
    fn sections(&self) -> &'static [Section] {
        self.scope.sections()
    }

    /// M10: shows `scope`'s pages from their top.
    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        // The fields hold the other scope's values.
        self.fields.clear();
        self.pending.clear();
        self.dropdown = None;
        self.anchors.borrow_mut().clear();
        self.reset_row = None;
        self.reset_hover = None;
        self.selected = TreeRow::Section(0);
        self.collapsed.clear();
        self.content_scroll.set_offset(point(px(0.), px(0.)));
        self.tree_scroll.set_offset(point(px(0.), px(0.)));
        self.scroll_seen = Some(0.);
        self.tui_seen = 0;
        self.page_section = Some(0);
        self.tui_scroll.reset();
        self.tui_tree_scroll.reset();
        // The query stays (lane C) and picks its first group there too.
        if !self.query.is_empty() {
            self.select_first_match(cx);
        }
        cx.notify();
    }

    /// A search changed: the page from its top and the first group found
    /// selected (Fleet selects "Font" for "font"), or the first section
    /// when it has no titled group found.
    fn select_first_match(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(false);
        let first = match rows.as_slice() {
            [TreeRow::Section(s), TreeRow::Group(t, g), ..] if s == t => TreeRow::Group(*t, *g),
            [row, ..] => *row,
            [] => TreeRow::Section(0),
        };
        if self.query.is_empty() {
            self.selected = TreeRow::Section(0);
        } else {
            self.selected = first;
        }
        self.dropdown = None;
        self.content_scroll.set_offset(point(px(0.), px(0.)));
        self.tree_scroll.set_offset(point(px(0.), px(0.)));
        self.scroll_seen = Some(0.);
        self.tui_seen = 0;
        self.page_section = Some(self.selected.section());
        self.tui_scroll.reset();
        self.tui_tree_scroll.reset();
        self.anchors.borrow_mut().clear();
        cx.notify();
    }

    /// The web pack's step 2: what says whether the "On reformat" rows
    /// show (rule 4 of admission); without it they never do.
    pub fn with_formatting(mut self, present: FormattingPresent) -> Self {
        self.formatting = Some(present);
        self
    }

    /// What says which registry lookups' rows show (rule 4 of admission);
    /// without it none does.
    pub fn with_lookups(mut self, present: LookupsPresent) -> Self {
        self.lookups = Some(present);
        self
    }

    fn toolchain_rows(&self, cx: &App) -> Vec<ToolchainRow> {
        self.toolchains.as_ref().map(|f| f(cx)).unwrap_or_default()
    }

    fn terminal_profiles(&self, cx: &App) -> Vec<crate::terminal::profiles::Entry> {
        let found = self.shells.get_or_init(weep_terminal::Profile::discover);
        crate::terminal::profiles::entries(&cx.global::<AppSettings>().settings, found)
    }

    /// A key's value in the scope shown: the workspace's own, else what
    /// applies there (the user's, else the default).
    fn value_of(&self, item: &Item, cx: &App) -> Value {
        if matches!(item.kind, Kind::TerminalProfile) {
            if let Some(selected) = self.terminal_profiles(cx).iter().find(|row| row.selected) {
                return Value::String(selected.key().into());
            }
        }
        match self.scope {
            Scope::Global => current(item, cx),
            Scope::Workspace => settings::workspace_value(cx, &self.root, item.key)
                .cloned()
                .unwrap_or_else(|| current(item, cx)),
        }
    }

    fn reset_scope(&self) -> reset::Scope {
        match self.scope {
            Scope::Global => reset::Scope::Global,
            Scope::Workspace => reset::Scope::Workspace,
        }
    }

    /// The modified mark and the reset button: the scope's value differs
    /// from Fleet's default (the user's settings, or the workspace's own
    /// file; Linux probe 2026-12-09, "Reset to default"); in the global
    /// scope, a key WEEP has no default to write for by WEEP's own file
    /// alone (`reset::marked_value`).
    fn modified(&self, item: &Item, cx: &App) -> bool {
        if matches!(item.kind, Kind::Toolchain(_)) {
            return false;
        }
        reset::marked(
            self.reset_scope(),
            &cx.global::<AppSettings>().settings,
            settings::workspace_keys(cx, &self.root),
            item.key,
            &default_of(item),
        )
    }

    /// "Reset to default": Fleet's default written into the scope's file,
    /// or the key taken out where WEEP has no default to write
    /// (`reset::apply_global`, `reset::apply_workspace`); a field shows
    /// the value now in force.
    fn reset(&mut self, item: &'static Item, cx: &mut Context<Self>) {
        let key = item.key;
        let default = default_of(item);
        match self.scope {
            Scope::Global => settings::reset_value(key, &default, cx),
            Scope::Workspace => settings::reset_workspace_value(&self.root, key, &default, cx),
        }
        cx.notify();
        if self.dropdown == Some(key) {
            self.dropdown = None;
        }
        // The button goes with the mark and hears no leave.
        self.reset_row = None;
        self.reset_hover = None;
        if let Some(input) = self.fields.get(key).cloned() {
            let text = value_text(&self.value_of(item, cx));
            input.update(cx, |i, cx| i.set_text_at_end(&text, cx));
            if let Some((k, was)) = &mut self.focused_field {
                if *k == key {
                    *was = text;
                }
            }
        }
    }

    /// Enter or Space on the reset button: the reset, then the stop after
    /// the button takes the focus, as the button is gone with the mark: the
    /// row's control, or on a row with none (a link's) the next row's stop.
    fn reset_by_key(&mut self, item: &'static Item, window: &mut Window, cx: &mut Context<Self>) {
        let after = self.stop_after_reset(item.key, cx);
        self.reset(item, cx);
        if let Some(handle) = after {
            window.focus(&handle, cx);
        }
    }

    /// The stop after `key`'s reset button in Tab's order, around the end
    /// (`after_stop`).
    fn stop_after_reset(
        &mut self,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<FocusHandle> {
        let button = self.reset_focus.get(key)?.clone();
        let tui = if Skin::current(cx) == Skin::Tui {
            self.tui_stops(cx)
        } else {
            Vec::new()
        };
        let stops = self.focus_stops(&tui, cx);
        after_stop(&stops, &button).cloned()
    }

    /// The reset button's tooltip: "Reset to default: " and the default as
    /// the row shows it (a drop-down's option, else its JSON); WEEP's own
    /// words where a global reset brings Fleet's file's value back
    /// (`reset::tooltip_in`).
    fn reset_tooltip(&self, item: &Item, cx: &App) -> String {
        let default = default_of(item);
        let named = match item.kind {
            Kind::Dropdown(options) => Some(option_label(options, &default)),
            _ if default.is_null() || reset::PLATFORM_DEFAULTS.contains(&item.key) => None,
            _ => Some(reset::value_text(&default)),
        };
        reset::tooltip_in(
            self.reset_scope(),
            &cx.global::<AppSettings>().settings,
            item.key,
            &default,
            named.as_deref(),
        )
    }

    /// Whether a modified row's reset button shows: under the pointer (the
    /// row's label and control, or the button), as Fleet's, which does not
    /// show it while the row's control has the focus (`docs/fleet-probe.md`,
    /// "Reset to default"); and, WEEP's own, while the button, a Tab stop,
    /// has the focus.
    fn reset_shown(&self, key: &'static str) -> bool {
        [self.reset_row, self.reset_hover, self.focused_reset].contains(&Some(key))
    }

    /// Follows the pointer into and out of a modified row (`button`
    /// false) or its reset button.
    fn hover_reset(
        &self,
        key: &'static str,
        button: bool,
        cx: &Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let entity = cx.entity();
        move |hovered, _, cx| {
            entity.update(cx, |this, cx| {
                let slot = if button {
                    &mut this.reset_hover
                } else {
                    &mut this.reset_row
                };
                if *hovered {
                    *slot = Some(key);
                } else if *slot == Some(key) {
                    *slot = None;
                }
                cx.notify();
            })
        }
    }

    /// Fleet's "Reset to default" (Linux probe 2026-12-09): a 16 px ghost
    /// button left of a modified row's card edge, its icon only while it
    /// shows (`reset_shown`). A Tab stop just before the row's control
    /// (WEEP's own: Fleet's button takes no focus); made before the
    /// control's stop. Centred on a line `line` tall (the row's, or its
    /// sub-heading's).
    fn reset_button(
        &mut self,
        item: &'static Item,
        modified: bool,
        line: f32,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !modified {
            return None;
        }
        let key = item.key;
        let handle = self
            .reset_focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle())
            .clone();
        self.page_stops.push(handle.clone());
        let focused = self.focused_reset == Some(key);
        let (click, press) = (cx.entity(), cx.entity());
        let button = div()
            .id(ElementId::Name(format!("settings-reset-{key}").into()))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.settings_reset_radius))
            .cursor_pointer()
            // `ghostButton.off.background.hovered` (#FFFFFF16 measured).
            .hover(|s| s.bg(theme.ghost_hovered))
            .active(|s| s.bg(theme.ghost_pressed))
            .on_hover(self.hover_reset(key, true, cx))
            .on_click(move |_, _, cx| click.update(cx, |this, cx| this.reset(item, cx)))
            .tooltip(crate::tooltip::Tooltip::text(self.reset_tooltip(item, cx)))
            .when(self.reset_shown(key), |d| {
                d.child(icon("weep/reset", m.icon_size, theme.icon_primary))
            });
        let button = crate::focus_cycle::stop_with_margin(
            button,
            &handle,
            px(m.focus_outline + m.settings_check_wrap_pad),
            move |window, cx| press.update(cx, |this, cx| this.reset_by_key(item, window, cx)),
        );
        // Placed by a wrapper: the ring makes the button itself relative.
        Some(
            div()
                .absolute()
                .left(px(if self.list_shown {
                    -(m.settings_reset_gap + m.settings_reset_box)
                } else {
                    (m.settings_card_pad_x - m.settings_reset_box) / 2.
                }))
                .top(px((line - m.settings_reset_box) / 2.))
                .size(px(m.settings_reset_box))
                .child(crate::focus_cycle::ring(
                    button,
                    focused,
                    m.settings_reset_radius,
                    theme,
                    m,
                ))
                .into_any_element(),
        )
    }

    /// "Edit in settings.json": WEEP's file (Global), else the workspace's.
    fn edit_link(
        &self,
        key: Option<&'static str>,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let scope = self.scope;
        let entity = cx.entity();
        move |_, window, cx| match scope {
            Scope::Global => window.dispatch_action(Box::new(EditSettingsFile), cx),
            Scope::Workspace => entity.update(cx, |_, cx| {
                cx.emit(SettingsViewEvent::EditWorkspaceFile(key))
            }),
        }
    }

    /// The scope's settings.json, opened at `key` in the workspace's (the
    /// link rows' "Edit in settings.json").
    fn open_file(
        &mut self,
        key: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.scope {
            Scope::Global => window.dispatch_action(Box::new(EditSettingsFile), cx),
            Scope::Workspace => cx.emit(SettingsViewEvent::EditWorkspaceFile(key)),
        }
    }

    fn matches(&self, section: &Section, group: &Group, item: &Item) -> bool {
        if let Kind::Toolchain(kind) = item.kind {
            // A kind's row only while a file of it is in the workspace.
            if !self.present_kinds.contains(&kind) {
                return false;
            }
        }
        if crate::settings_schema::formatting_row(item.key)
            .is_some_and(|row| !self.formatting_present.contains(&row))
        {
            return false;
        }
        if crate::pack::is_lookups_key(item.key) && !self.lookups_present.contains(&item.key) {
            return false;
        }
        self.query.matches(section.title, group.title, item)
    }

    fn count_in(&self, section: &Section, group: &Group) -> usize {
        group
            .items
            .iter()
            .filter(|i| self.matches(section, group, i))
            .count()
    }

    fn group_count(&self, section: usize, group: usize) -> usize {
        let s = &self.sections()[section];
        self.count_in(s, &s.groups[group])
    }

    fn section_count(&self, section: usize) -> usize {
        (0..self.sections()[section].groups.len())
            .map(|g| self.group_count(section, g))
            .sum()
    }

    /// The rows a scope shows for the query (the count on its chip).
    fn scope_count(&self, scope: Scope) -> usize {
        scope
            .sections()
            .iter()
            .flat_map(|s| s.groups.iter().map(move |g| (s, g)))
            .map(|(s, g)| self.count_in(s, g))
            .sum()
    }

    fn total_count(&self) -> usize {
        self.scope_count(self.scope)
    }

    /// The card's padding under its last row: less after a check box's
    /// description, which ends the card 11 under its line (Fleet's General
    /// card ending on Vim emulation's) where it leaves 8.5 before another
    /// row.
    fn card_end(&self, section: &Section, m: &Metrics) -> f32 {
        let last = section
            .groups
            .iter()
            .flat_map(|g| g.items.iter().filter(move |i| self.matches(section, g, i)))
            .last();
        let described_check =
            last.is_some_and(|i| i.description.is_some() && matches!(i.kind, Kind::Checkbox));
        m.settings_card_pad_bottom
            + if described_check {
                m.settings_check_description_end - m.settings_check_description_bottom
            } else {
                0.
            }
    }

    /// The gap under a card: less while searching (Fleet: 65 from a card's
    /// bottom to the next card's top, 55 in a search's results).
    fn card_gap(&self, m: &Metrics) -> f32 {
        if self.query.is_empty() {
            m.settings_card_gap
        } else {
            m.settings_card_gap_search
        }
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if !self.search.read(cx).text().is_empty() {
            self.search.update(cx, |input, cx| input.set_text("", cx));
            self.query = SettingsQuery::default();
            self.select_first_match(cx);
        }
    }

    pub fn show_group(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some((scope, row)) = self.scope.group(title) {
            self.set_scope(scope, cx);
            self.clear_search(cx);
            self.collapsed.remove(&row.section());
            self.select(row, cx);
            self.reveal_tree_cursor();
        }
    }

    pub fn select_terminal_profile(&mut self, cx: &mut Context<Self>) -> FocusHandle {
        let item = &crate::settings_schema::TERMINAL_PROFILE;
        self.set_scope(Scope::Global, cx);
        self.search
            .update(cx, |input, cx| input.set_text_at_end(item.label, cx));
        self.query = SettingsQuery::new(item.label);
        self.select_first_match(cx);
        self.collapsed.remove(&self.selected.section());
        let handle = self.control_stop(item.key, cx);
        crate::focus_cycle::request_reveal(&handle);
        self.toggle_dropdown(item, cx);
        handle
    }

    pub fn show_section(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(s) = self.sections().iter().position(|s| s.title == title) {
            self.clear_search(cx);
            self.collapsed.remove(&s);
            self.select(TreeRow::Section(s), cx);
            self.reveal_tree_cursor();
        }
    }

    /// The chevron's click: hides or shows a section's groups in the page
    /// list. As in Fleet it neither selects the section nor scrolls the page.
    fn toggle_section(&mut self, section: usize, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&section) {
            self.collapsed.insert(section);
        }
        cx.notify();
    }

    fn select(&mut self, row: TreeRow, cx: &mut Context<Self>) {
        self.selected = row;
        // A collapsed section clicked stays so until the page is scrolled:
        // the first scroll from here counts as coming into it.
        self.page_section = None;
        if Skin::current(cx) == Skin::Tui {
            // The page's top row becomes the section's title or the group's
            // heading (`render_tui_content` keeps it inside the page).
            let cell = Cell::current(cx);
            let width = self.tui_content_cols(cell);
            let lines = self.tui_lines(width);
            let top = lines
                .iter()
                .position(|l| match (l, row) {
                    (TuiLine::Section(a), TreeRow::Section(b)) => *a == b,
                    (TuiLine::Group(a, b, _), TreeRow::Group(c, d)) => (*a, *b) == (c, d),
                    _ => false,
                })
                .unwrap_or(0);
            // Where the page will stand, so the row clicked stays the
            // selected one until the page is scrolled (`tui_follow`).
            let top = top.min(lines.len().saturating_sub(self.tui_visible()));
            self.tui_scroll.top = top;
            self.tui_seen = top;
            cx.notify();
            return;
        }
        self.scroll_seen = None;
        cx.notify();
    }

    /// The rows the page list shows, in its order: each section with a
    /// match and, unless it is collapsed, its titled groups with one.
    fn tree_rows(&self) -> Vec<TreeRow> {
        self.rows(true)
    }

    fn tree_cursor(&self) -> Option<usize> {
        let selected = self.selected.visible(&self.collapsed);
        self.tree_rows().iter().position(|row| *row == selected)
    }

    fn reveal_tree_cursor(&self) {
        if let Some(ix) = self.tree_cursor() {
            self.tree_scroll.scroll_to_item(ix);
        }
    }

    /// The same with `folded` false: the collapsed sections' groups too.
    fn rows(&self, folded: bool) -> Vec<TreeRow> {
        let mut rows = Vec::new();
        for (s, section) in self.sections().iter().enumerate() {
            if self.section_count(s) == 0 {
                continue;
            }
            rows.push(TreeRow::Section(s));
            if folded && self.collapsed.contains(&s) {
                continue;
            }
            for (g, group) in section.groups.iter().enumerate() {
                if group.title.is_some() && self.group_count(s, g) > 0 {
                    rows.push(TreeRow::Group(s, g));
                }
            }
        }
        rows
    }

    /// The page has scrolled to `row`'s part: the row to select, its
    /// section's groups shown again when the page came into it (`entered`).
    fn enter(&mut self, row: TreeRow) -> TreeRow {
        let section = row.section();
        let (row, open) = entered(row, self.page_section, self.collapsed.contains(&section));
        self.page_section = Some(section);
        if open {
            self.collapsed.remove(&section);
        }
        row
    }

    /// Called each frame: once the page has been scrolled, selects the
    /// listed row whose part of the page is a third down the view (Fleet
    /// switched as the next group's title passed about 1/3 of the view, an
    /// estimate) and brings it into the list's view. A section whose first
    /// group starts in the view gives way to that group: Fleet selects
    /// "Font", never "Editor", scrolling into the Editor section.
    fn follow_scroll(&mut self, m: &Metrics) {
        let y = -f32::from(self.content_scroll.offset().y);
        let anchors = self.anchors.borrow();
        let Some(seen) = self.scroll_seen else {
            if anchors.is_empty() {
                return;
            }
            let max = f32::from(self.content_scroll.max_offset().y);
            let top = selection_top(&anchors, self.selected, m.settings_group_scroll_lead, max);
            self.content_scroll.set_offset(point(px(0.), px(-top)));
            self.scroll_seen = Some(top);
            return;
        };
        if (y - seen).abs() < 0.5 {
            return;
        }
        self.scroll_seen = Some(y);
        let starts: Vec<_> = self
            .rows(false)
            .into_iter()
            .filter_map(|row| Some((row, *anchors.get(&row)?)))
            .collect();
        drop(anchors);
        let view = f32::from(self.content_scroll.bounds().size.height);
        let max = f32::from(self.content_scroll.max_offset().y);
        let at = probe(y, max, view).max(y + view * crate::theme::metrics::SETTINGS_FOLLOW_AT);
        let Some(row) = row_at(&starts, at) else {
            return;
        };
        let row = match row {
            TreeRow::Section(s) => starts
                .iter()
                .skip_while(|(r, _)| *r != row)
                .nth(1)
                .filter(|(r, start)| r.section() == s && *start < y + view)
                .map_or(row, |(r, _)| *r),
            group => group,
        };
        let row = self.enter(row);
        if row != self.selected {
            self.selected = row;
            self.reveal_tree_cursor();
        }
    }

    fn set(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        match self.scope {
            Scope::Global => settings::set_value(key, value, cx),
            // M10: into the workspace's `.weep/settings.json`.
            Scope::Workspace => settings::set_workspace_value(&self.root, key, Some(value), cx),
        }
        cx.notify();
    }

    fn field(&mut self, item: &'static Item, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(f) = self.fields.get(item.key) {
            return f.clone();
        }
        let text = value_text(&self.value_of(item, cx));
        let key = item.key;
        let input = cx.new(|cx| {
            let mut i = TextInput::new("", cx);
            i.set_text_at_end(&text, cx);
            i.pass_tab = true;
            i
        });
        cx.subscribe(&input, move |this, _, event: &InputEvent, cx| match event {
            InputEvent::Submit { .. } => {
                this.pending.remove(key);
                this.commit_field(key, true, cx);
            }
            // Fleet writes while typed into (`editor.fontSize` 14.0 in the
            // file before Enter): each change a moment after the typing.
            InputEvent::Changed => this.commit_later(key, cx),
            _ => {}
        })
        .detach();
        self.fields.insert(item.key, input.clone());
        self.field_items.insert(item.key, item);
        input
    }

    /// The field's text set `SETTINGS_FIELD_APPLY_MS` after its last change.
    fn commit_later(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let wait = std::time::Duration::from_millis(crate::theme::metrics::SETTINGS_FIELD_APPLY_MS);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.pending.remove(key);
                this.commit_field(key, false, cx);
            });
        });
        // A pending one is dropped, and with it its write.
        self.pending.insert(key, task);
        cx.notify();
    }

    /// The text a field holds, for the error under it.
    fn field_text(&self, key: &str, cx: &App) -> Option<String> {
        self.fields.get(key).map(|f| f.read(cx).text().to_string())
    }

    /// A field's text into its key when it is a value the key takes: a
    /// number field's a number (`number_value`), a path field's a path
    /// that is there (`path_error`); nothing written when the value is the
    /// one in force. `tidy` (Enter, the focus leaving) shows the value as
    /// written ("14.0").
    fn commit_field(&mut self, key: &'static str, tidy: bool, cx: &mut Context<Self>) {
        let (Some(input), Some(item)) = (self.fields.get(key).cloned(), self.field_items.get(key))
        else {
            return;
        };
        let item: &'static Item = item;
        let text = input.read(cx).text().trim().to_string();
        let value = match item.kind {
            Kind::Number => match number_value(&text, &default_of(item)) {
                Some(v) => v,
                None => return,
            },
            _ => {
                if path_error(key, &text, &path_var()).is_some() {
                    return;
                }
                Value::String(text)
            }
        };
        let shown = value_text(&value);
        if let Some((k, was)) = &mut self.focused_field {
            if *k == key {
                *was = if tidy {
                    shown.clone()
                } else {
                    input.read(cx).text().to_string()
                };
            }
        }
        if tidy && input.read(cx).text() != shown {
            input.update(cx, |i, cx| i.set_text_at_end(&shown, cx));
        }
        if !values_equal(&value, &self.value_of(item, cx)) {
            self.set(key, value, cx);
        }
    }

    /// Called each frame: a field the focus has left since the last one is
    /// set if its text changed and shown as written.
    fn follow_field_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self
            .fields
            .iter()
            .find(|(_, f)| f.read(cx).is_focused(window))
            .map(|(k, f)| (*k, f.read(cx).text().to_string()));
        let before = self.focused_field.as_ref().map(|(k, _)| *k);
        if before == now.as_ref().map(|(k, _)| *k) {
            return;
        }
        let left = std::mem::replace(&mut self.focused_field, now);
        if let Some((key, _)) = left {
            if self.fields.contains_key(key) {
                self.pending.remove(key);
                let entity = cx.entity();
                window.defer(cx, move |_, cx| {
                    entity.update(cx, |this, cx| this.commit_field(key, true, cx));
                });
            }
        }
    }

    /// Whether `item` takes input: its `enabled` key's value (the scope's,
    /// else its default) as the row asks, else always (Fleet greys the
    /// Tooltip delay out while the hover tooltip is off).
    fn enabled(&self, item: &Item, cx: &App) -> bool {
        let Some(rule) = item.enabled else {
            return true;
        };
        let Some(want) = serde_json::from_str::<Value>(rule.value).ok() else {
            return true;
        };
        let have = self.key_value(rule.key, cx);
        values_equal(&have, &want) == rule.equal
    }

    /// A key's value in the scope shown, its schema default when unset.
    fn key_value(&self, key: &'static str, cx: &App) -> Value {
        let item = global_sections()
            .iter()
            .chain(crate::settings_schema::workspace_sections())
            .flat_map(|s| s.groups.iter())
            .flat_map(|g| g.items.iter())
            .find(|i| i.key == key);
        match item {
            Some(item) => self.value_of(item, cx),
            None => cx
                .global::<AppSettings>()
                .settings
                .get(key)
                .cloned()
                .unwrap_or(Value::Null),
        }
    }

    /// A dropdown's rows: the schema's options, the machine's fonts, the
    /// shells; None for a row with no list.
    fn choices(&self, item: &Item, cx: &App) -> Option<Vec<Choice>> {
        match item.kind {
            Kind::Dropdown(options) => Some(
                options
                    .iter()
                    .filter_map(|(json, label)| {
                        serde_json::from_str::<Value>(json)
                            .ok()
                            .map(|v| Choice::plain(v, *label))
                    })
                    .collect(),
            ),
            Kind::Font { same_as_editor } => {
                let mut out = Vec::new();
                if same_as_editor {
                    out.push(Choice::plain(
                        Value::String(SAME_AS_EDITOR.into()),
                        SAME_AS_EDITOR,
                    ));
                }
                out.extend(
                    font_families(cx)
                        .iter()
                        .map(|f| Choice::plain(Value::String(f.to_string()), f.clone())),
                );
                Some(out)
            }
            Kind::TerminalProfile => Some(profile_choices(self.terminal_profiles(cx))),
            _ => None,
        }
    }

    /// What a dropdown shows as text (the tui skin): its value's row's
    /// label, else the value.
    fn choice_label(&self, item: &Item, value: &Value, cx: &App) -> SharedString {
        if let Kind::Dropdown(options) = item.kind {
            return option_label(options, value).into();
        }
        self.choices(item, cx)
            .unwrap_or_default()
            .into_iter()
            .find_map(|c| match c {
                Choice::Value { json, label, .. } if values_equal(&json, value) => Some(label),
                _ => None,
            })
            .unwrap_or_else(|| value_text(value).into())
    }

    /// What a dropdown shows: its value's row as the list shows it (a
    /// shell's name bold, its path grey, "System" at the end, as Fleet's
    /// closed Default profile), else the value.
    fn choice_content(
        &self,
        item: &Item,
        value: &Value,
        theme: &Theme,
        m: &Metrics,
        cx: &App,
    ) -> gpui::AnyElement {
        if let Kind::Dropdown(options) = item.kind {
            return crate::label::fitted(option_label(options, value))
                .vanishing()
                .into_any_element();
        }
        let found = self
            .choices(item, cx)
            .unwrap_or_default()
            .into_iter()
            .find_map(|c| match c {
                Choice::Value {
                    json,
                    label,
                    detail,
                    system,
                } if values_equal(&json, value) => Some((label, detail, system)),
                _ => None,
            });
        match found {
            Some((label, None, false)) => {
                crate::label::fitted(label).vanishing().into_any_element()
            }
            Some((label, detail, system)) => choice_parts(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(m.popup_row_icon_gap)),
                label,
                detail,
                system,
                theme,
            )
            .into_any_element(),
            None => SharedString::from(value_text(value)).into_any_element(),
        }
    }

    /// Opens `item`'s list with its value's row highlighted, or shuts it.
    fn toggle_dropdown(&mut self, item: &'static Item, cx: &mut Context<Self>) {
        if self.dropdown == Some(item.key) {
            self.dropdown = None;
        } else {
            self.dropdown = Some(item.key);
            if matches!(item.kind, Kind::TerminalProfile) {
                self.shells.take();
            }
            let value = self.value_of(item, cx);
            let choices = self.choices(item, cx).unwrap_or_default();
            self.highlight = initial_choice(&choices, &value);
            self.options_scroll.set_offset(point(px(0.), px(0.)));
            self.reveal_highlight(cx);
        }
        cx.notify();
    }

    /// Up or Down on a focused dropdown: the highlight moves over the open
    /// list (a shut one opens first); nothing is written until Enter, Space
    /// or a click (Fleet's Theme list, lane D).
    fn step_option(&mut self, item: &'static Item, forward: bool, cx: &mut Context<Self>) {
        if self.dropdown != Some(item.key) {
            self.toggle_dropdown(item, cx);
            return;
        }
        let choices = self.choices(item, cx).unwrap_or_default();
        self.highlight = step_choice(&choices, self.highlight, forward).or(self.highlight);
        self.reveal_highlight(cx);
        cx.notify();
    }

    /// Home or End on an open list.
    fn end_option(&mut self, item: &'static Item, last: bool, cx: &mut Context<Self>) {
        if self.dropdown != Some(item.key) {
            return cx.propagate();
        }
        let choices = self.choices(item, cx).unwrap_or_default();
        self.highlight = step_choice(&choices, None, !last);
        self.reveal_highlight(cx);
        cx.notify();
    }

    /// Each choice, including a separator, is one child. Scroll after layout:
    /// a short window can leave room for fewer than seven rows.
    fn reveal_highlight(&self, cx: &App) {
        let Some(at) = self.highlight else {
            return;
        };
        if Skin::current(cx) != Skin::Tui {
            self.options_scroll.scroll_to_item(at);
        }
    }

    /// Enter, Space or a click on an open list's row: its value written,
    /// or the profiles' file opened; the list shuts, the control keeps
    /// the focus.
    fn choose(
        &mut self,
        item: &'static Item,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = self.choices(item, cx).unwrap_or_default();
        self.dropdown = None;
        match choices.get(at) {
            Some(Choice::Value { json, .. }) => self.set(item.key, json.clone(), cx),
            Some(Choice::EditProfiles) => self.open_file(Some("terminal.profiles"), window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Enter or Space on a dropdown: opens it, or writes the highlighted row.
    fn press_dropdown(&mut self, item: &'static Item, window: &mut Window, cx: &mut Context<Self>) {
        match (self.dropdown == Some(item.key), self.highlight) {
            (true, Some(at)) => self.choose(item, at, window, cx),
            _ => self.toggle_dropdown(item, cx),
        }
    }

    // ---- rendering --------------------------------------------------------------------

    fn render_tree(
        &self,
        tree_focused: bool,
        link_focused: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        for (s, section) in self.sections().iter().enumerate() {
            let count = self.section_count(s);
            if count == 0 {
                continue;
            }
            // M10: a titled group hidden (a toolchain kind not present)
            // leaves no chevron.
            let titled = (0..section.groups.len())
                .any(|g| section.groups[g].title.is_some() && self.group_count(s, g) > 0);
            let open = !self.collapsed.contains(&s);
            // A section's own count only while its groups do not show theirs.
            let groups_shown = titled && open;
            let searching = !self.query.is_empty();
            rows.push(self.tree_row(
                TreeRow::Section(s),
                section.title,
                titled.then_some(open),
                0,
                (searching && !groups_shown).then_some(count),
                tree_focused,
                theme,
                m,
                &entity,
            ));
            if titled && open {
                for (g, group) in section.groups.iter().enumerate() {
                    let n = self.group_count(s, g);
                    if n == 0 {
                        continue;
                    }
                    if let Some(title) = group.title {
                        rows.push(self.tree_row(
                            TreeRow::Group(s, g),
                            title,
                            None,
                            1,
                            searching.then_some(n),
                            tree_focused,
                            theme,
                            m,
                            &entity,
                        ));
                    }
                }
            }
        }
        // The list ends with the link to the scope's file, a Tab stop after
        // the list (Fleet's Global list too, lane C; WEEP's user file there).
        let press = entity.clone();
        let link = crate::focus_cycle::stop(
            div()
                .id("settings-tree-edit")
                .relative()
                .text_color(theme.link)
                .cursor_pointer()
                .on_click(self.edit_link(None, cx))
                .min_w_0()
                .truncate()
                .child("Edit in settings.json"),
            &self.tree_link_focus,
            move |window, cx| press.update(cx, |this, cx| this.open_file(None, window, cx)),
        );
        div()
            .id("settings-tree")
            .w_full()
            .h_full()
            .pt(px(m.settings_tree_top))
            .overflow_y_scroll()
            .track_scroll(&self.tree_scroll)
            .flex()
            .flex_col()
            .children(rows)
            .child(
                div()
                    .mt(px(m.settings_tree_link_gap))
                    .pl(px(m.settings_tree_link_pad))
                    .flex_shrink_0()
                    .flex()
                    .child(link_ring(link, link_focused, theme, m).min_w_0()),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_row(
        &self,
        row: TreeRow,
        label: &'static str,
        // A section with groups: whether they show.
        chevron: Option<bool>,
        depth: usize,
        count: Option<usize>,
        tree_focused: bool,
        theme: &Theme,
        m: &Metrics,
        entity: &Entity<SettingsView>,
    ) -> gpui::AnyElement {
        let selected = self.selected.visible(&self.collapsed) == row;
        let entity = entity.clone();
        let toggle = entity.clone();
        let id = match row {
            TreeRow::Section(s) => ElementId::NamedInteger("settings-section".into(), s as u64),
            TreeRow::Group(s, g) => {
                ElementId::NamedInteger("settings-group".into(), (s * 100 + g) as u64)
            }
        };
        div()
            .h(px(m.settings_tree_row))
            .flex_shrink_0()
            .pt(px((m.settings_tree_row - m.settings_tree_wash) / 2.))
            .child(
                div()
                    .id(id)
                    .h(px(m.settings_tree_wash))
                    .relative()
                    .pl(px(
                        m.settings_tree_pad_x + depth as f32 * m.settings_tree_indent
                    ))
                    .pr(px(m.popup_row_pad_x))
                    .flex()
                    .items_center()
                    .gap(px(m.popup_row_icon_gap))
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .text_color(theme.list_text)
                    // Fleet's list draws no ring: its selected row turns
                    // `listItem.background.focused` while it has the focus.
                    .when(selected, |d| {
                        if tree_focused {
                            d.bg(theme.list_bg_focused)
                                .text_color(theme.list_text_focused)
                        } else {
                            d.bg(theme.list_bg_selected)
                        }
                    })
                    .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.select(row, cx)))
                    .when_some(chevron, |d, open| {
                        let entity = toggle.clone();
                        let TreeRow::Section(section) = row else {
                            return d;
                        };
                        d.child(
                            div()
                                .id("settings-section-chevron")
                                .absolute()
                                .left(px(m.settings_tree_chevron_x))
                                .size(px(m.icon_size))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    entity.update(cx, |this, cx| this.toggle_section(section, cx))
                                })
                                .child(icon(
                                    if open {
                                        "expui/general/chevronDown"
                                    } else {
                                        "expui/general/chevronRight"
                                    },
                                    m.icon_size,
                                    theme.icon_primary,
                                )),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .child(crate::label::fitted(label)),
                    )
                    .children(count.map(|n| {
                        div()
                            .flex_shrink_0()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(n.to_string()))
                    })),
            )
            .into_any_element()
    }

    /// `text` with each run the search matched on `search.match.background`
    /// (the text keeps its colour, lane C).
    fn highlighted(&self, text: &str, theme: &Theme) -> StyledText {
        let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        if !self.query.is_empty() {
            for range in self.query.ranges(text).unwrap_or_default() {
                highlights.push((
                    range,
                    HighlightStyle {
                        background_color: Some(theme.search_match_bg),
                        ..Default::default()
                    },
                ));
            }
        }
        StyledText::new(SharedString::from(text.to_string())).with_highlights(highlights)
    }

    /// The modified bar on a line `line` tall.
    fn modified_mark(&self, line: f32, theme: &Theme, m: &Metrics) -> gpui::Div {
        div()
            .absolute()
            .left_0()
            .top(px((line - m.settings_modified_height) / 2.))
            .w(px(m.settings_modified_width))
            .h(px(m.settings_modified_height))
            .bg(theme.settings_modified)
    }

    fn render_item(
        &mut self,
        item: &'static Item,
        stacked: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let value = self.value_of(item, cx);
        let modified = self.modified(item, cx);
        let enabled = self.enabled(item, cx);
        if !enabled && self.dropdown == Some(item.key) {
            self.dropdown = None;
        }
        let indent = if item.indent && !stacked {
            m.settings_indent
        } else {
            0.
        };
        let end = if stacked && item.key != "keymap" {
            m.settings_card_pad_x
        } else {
            m.settings_card_pad_right
        };
        // The modified bar and the reset button: on the sub-heading's line
        // when the row has one (Fleet's "ESLint"), else on the row's.
        let mark_line = if item.heading.is_some() {
            m.settings_heading_height
        } else {
            m.settings_row
        };
        // Before the control's own stop: Tab reaches it first.
        let reset = self.reset_button(item, modified, mark_line, theme, m, cx);
        let mark = modified.then(|| self.modified_mark(mark_line, theme, m));
        let (mut mark, mut reset) = (mark, reset);
        let heading = item.heading.map(|title| {
            div()
                .relative()
                .h(px(m.settings_heading_height))
                .flex_shrink_0()
                .children(mark.take())
                .children(reset.take())
                .pl(px(m.settings_card_pad_x + indent))
                .pt(px(m.settings_heading_top))
                .child(
                    div()
                        .h(px(m.settings_heading_line))
                        .flex()
                        .items_center()
                        .text_size(px(m.settings_group_title_size))
                        .text_color(theme.text_primary)
                        .child(self.highlighted(title, theme)),
                )
        });
        let description = item.description.map(|d| {
            div()
                .line_height(px(m.settings_description_line))
                .text_color(theme.text_secondary)
                .child(d)
        });
        let label = self.highlighted(item.label, theme);
        let body: gpui::AnyElement = if let Kind::Checkbox = item.kind {
            self.render_checkbox(
                item,
                &value,
                enabled,
                modified,
                label,
                description,
                theme,
                m,
                cx,
            )
            .children(mark)
            .children(reset)
            .pl(px(m.settings_card_pad_x + indent))
            .pr(px(end))
            .into_any_element()
        } else {
            let control = self.render_control(item, &value, enabled, theme, m, cx);
            let key = item.key;
            let keymap = key == "keymap";
            let dropdown = matches!(
                item.kind,
                Kind::Dropdown(_) | Kind::Font { .. } | Kind::TerminalProfile | Kind::Toolchain(_)
            );
            let raise = if dropdown && !item.centred {
                m.settings_label_raise
            } else {
                0.
            };
            let row = div()
                .when(stacked, |d| d.py(px(m.settings_check_wrap_pad)))
                .when(!stacked, |d| d.h(px(m.settings_row)))
                .pl(px(m.settings_card_pad_x + indent))
                .pr(px(end))
                .flex_shrink_0()
                .relative()
                .children(mark)
                .children(reset)
                .flex()
                .items_center()
                .child(
                    div()
                        .id(ElementId::Name(format!("settings-zone-{key}").into()))
                        .when(modified, |d| d.on_hover(self.hover_reset(key, false, cx)))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .when(stacked, |d| d.flex_col().gap(px(m.settings_control_pad_x)))
                        .when(!stacked, |d| d.items_center())
                        .child(
                            div()
                                .when(!stacked, |d| {
                                    d.relative()
                                        .top(px(-raise))
                                        .min_w(px(m.settings_label_width - indent))
                                        .pr(px(m.settings_label_gap))
                                        .truncate()
                                })
                                .line_height(px(m.settings_label_line))
                                .text_color(theme.text_primary)
                                .child(label),
                        )
                        .child(
                            div()
                                .when(!stacked, |d| {
                                    d.flex_1().min_w(px(m.settings_control_min_width()))
                                })
                                .h(px(m.settings_control_height))
                                .flex()
                                .items_center()
                                .child(control),
                        ),
                )
                .when(keymap, |d| {
                    // Fleet's pencil after the keymap: `edit-keymap-file`.
                    d.child(
                        div()
                            .id("settings-edit-keymap")
                            .absolute()
                            .right(px(m.settings_label_gap))
                            .size(px(m.goto_icon_button))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m.button_radius))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.ghost_hovered))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(EditKeymapFile), cx)
                            })
                            .child(icon("expui/general/edit", m.icon_size, theme.icon_primary)),
                    )
                });
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .child(row)
                .children(description.map(|d| {
                    // Under the label, 2 into the row's foot (lane C).
                    d.mt(px(m.settings_row_description_top))
                        .mb(px(m.settings_row_description_bottom))
                        .pl(px(m.settings_card_pad_x + indent))
                        .pr(px(end))
                }))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .children(heading)
            .child(body)
            .into_any_element()
    }

    /// A check box row: the 14 px box and its label (wrapping in a narrow
    /// card) on an 18 px line centred in the 40 px row, a label of more
    /// lines with `SETTINGS_CHECK_WRAP_PAD` over and under it, the
    /// description under the label. No ring: Fleet's focused check box
    /// shows none (lane D); Enter and Space toggle it.
    #[allow(clippy::too_many_arguments)]
    fn render_checkbox(
        &mut self,
        item: &'static Item,
        value: &Value,
        enabled: bool,
        modified: bool,
        label: StyledText,
        description: Option<gpui::Div>,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let on = value.as_bool().unwrap_or(false);
        let key = item.key;
        let pad = (m.settings_row - m.settings_label_line) / 2.;
        let check = crate::focus_cycle::check_ring(
            crate::checkbox::square(on.into(), enabled, theme, m),
            enabled && self.focused_control == Some(key),
            on,
            theme,
            m,
        )
        .relative()
        .top(px(-m.settings_checkbox_lift));
        let line = div()
            .flex()
            .items_start()
            .gap(px(m.settings_checkbox_gap))
            .child(
                div()
                    .h(px(m.settings_label_line))
                    .flex()
                    .items_center()
                    .child(check),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_height(px(m.settings_label_line))
                    .text_color(if enabled {
                        theme.text_primary
                    } else {
                        theme.checkbox_text_disabled
                    })
                    .child(label),
            );
        let line: gpui::AnyElement = if enabled {
            let handle = self.control_stop(key, cx);
            let (toggle, press) = (cx.entity(), cx.entity());
            crate::focus_cycle::stop_with_margin(
                line.id(ElementId::Name(format!("settings-check-{key}").into()))
                    .when(modified, |d| d.on_hover(self.hover_reset(key, false, cx)))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        toggle.update(cx, |this, cx| this.set(key, Value::Bool(!on), cx))
                    }),
                &handle,
                px(m.focus_outline + m.settings_check_wrap_pad),
                move |_, cx| press.update(cx, |this, cx| this.set(key, Value::Bool(!on), cx)),
            )
            .into_any_element()
        } else {
            line.into_any_element()
        };
        let row = div().relative().flex_shrink_0().flex().flex_col();
        match description {
            Some(d) => row.pt(px(pad)).child(line).child(
                d.mt(px(m.settings_check_description_top))
                    .mb(px(m.settings_check_description_bottom))
                    .pl(px(m.checkbox + m.settings_checkbox_gap)),
            ),
            None => row
                .min_h(px(m.settings_row))
                .py(px(m.settings_check_wrap_pad))
                .justify_center()
                .child(line),
        }
    }

    /// A row's control beside its label: a dropdown (the schema's, the
    /// fonts, the shells, a toolchain), a field or a link; greyed out and
    /// no stop while `enabled` is false.
    fn render_control(
        &mut self,
        item: &'static Item,
        value: &Value,
        enabled: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = item.key;
        let margin = px(m.control_border + m.focus_outline + m.settings_control_pad_x);
        match item.kind {
            Kind::Dropdown(_) | Kind::Font { .. } | Kind::TerminalProfile => {
                let text = self.choice_content(item, value, theme, m, cx);
                if !enabled {
                    return dropdown_box(text, false, false, theme, m)
                        .border_color(theme.dropdown_border_disabled)
                        .bg(theme.dropdown_bg_disabled)
                        .text_color(theme.dropdown_text_disabled)
                        .into_any_element();
                }
                let open = self.dropdown == Some(key);
                let list = open.then(|| self.render_options(item, theme, m, cx));
                let handle = self.control_stop(key, cx);
                let focused = self.focused_control == Some(key);
                let e = cx.entity();
                let (click, press, up, down, home, end, escape) = (
                    e.clone(),
                    e.clone(),
                    e.clone(),
                    e.clone(),
                    e.clone(),
                    e.clone(),
                    e,
                );
                let page = self.focus_handle.clone();
                let hovered = theme.dropdown_border_hovered;
                let control = dropdown_box(text, open, focused, theme, m)
                    .when(!focused, |d| d.hover(move |s| s.border_color(hovered)))
                    .id(ElementId::Name(format!("settings-drop-{key}").into()))
                    .cursor_pointer()
                    .children(list)
                    // A click opens the list without giving the control the
                    // focus: Fleet shows no ring then, and Space does not
                    // open it again (the verification pass). The page takes
                    // the focus, so a key goes to no field.
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.prevent_default();
                        window.focus(&page, cx);
                    })
                    .on_click(move |_, _, cx| {
                        click.update(cx, |this, cx| this.toggle_dropdown(item, cx))
                    });
                // Enter and Space open the list and write its highlighted
                // row; Up and Down move the highlight; Escape shuts it and
                // the control keeps the focus (lane D).
                crate::focus_cycle::stop_with_margin(control, &handle, margin, move |window, cx| {
                    press.update(cx, |this, cx| this.press_dropdown(item, window, cx))
                })
                .key_context(crate::list::context(crate::focus_cycle::STOP))
                .on_action(move |_: &crate::list::Up, _, cx| {
                    up.update(cx, |this, cx| this.step_option(item, false, cx))
                })
                .on_action(move |_: &crate::list::Down, _, cx| {
                    down.update(cx, |this, cx| this.step_option(item, true, cx))
                })
                .on_action(move |_: &crate::list::Home, _, cx| {
                    home.update(cx, |this, cx| this.end_option(item, false, cx))
                })
                .on_action(move |_: &crate::list::End, _, cx| {
                    end.update(cx, |this, cx| this.end_option(item, true, cx))
                })
                // Escape is `focus-editor` here, which would take the
                // focus to the search field: an open list takes it first.
                .on_action(move |_: &crate::actions::FocusEditor, _, cx| {
                    escape.update(cx, |this, cx| {
                        if this.dropdown == Some(key) {
                            this.dropdown = None;
                            cx.notify();
                        } else {
                            cx.propagate();
                        }
                    })
                })
                .into_any_element()
            }
            Kind::Text | Kind::Number => {
                if !enabled {
                    return field_box(theme, m)
                        .border_color(theme.input_border_disabled)
                        .bg(theme.input_bg_disabled)
                        .text_color(theme.input_text_disabled)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(SharedString::from(value_text(value))),
                        )
                        .into_any_element();
                }
                let input = self.field(item, cx);
                let handle = input.read(cx).focus_handle(cx);
                self.page_stops.push(handle.clone());
                let focused = self.focused_field_now == Some(key);
                // Only typed text is judged: the value in force shows as it
                // is (Fleet shows its default `docker` unmarked on a machine
                // without Docker, the verification pass).
                let in_force = value_text(&self.value_of(item, cx));
                let error = self
                    .field_text(key, cx)
                    .filter(|t| t.trim() != in_force.trim())
                    .and_then(|t| path_error(key, &t, &path_var()));
                let (border, outline) = match (error.is_some(), focused) {
                    (true, true) => (
                        theme.input_focus_border_error,
                        theme.input_focus_outline_error,
                    ),
                    (true, false) => (theme.input_border_error, theme.input_focus_outline_error),
                    (false, true) => (theme.input_focus_border, theme.input_focus_outline),
                    (false, false) => (theme.input_border, theme.input_focus_outline),
                };
                let hovered = theme.input_border_hovered;
                field_box(theme, m)
                    .border_color(border)
                    .when(!focused && error.is_none(), |d| {
                        d.hover(move |s| s.border_color(hovered))
                    })
                    .child(crate::focus_cycle::reveal_with_margin(&handle, margin))
                    .child(div().flex_1().min_w_0().h_full().child(input))
                    .when(focused, |d| {
                        d.child(crate::dialog::focus_ring(
                            px(m.control_border),
                            m.focus_outline,
                            m.button_radius,
                            outline,
                        ))
                    })
                    .children(error.map(|words| {
                        // Fleet's red tag under the field (lane C).
                        deferred(
                            div()
                                .absolute()
                                .left(px(-m.control_border))
                                .top(px(m.settings_control_height - m.control_border
                                    + m.settings_error_tag_gap))
                                .h(px(m.settings_error_tag))
                                .px(px(m.tooltip_pad_x))
                                .flex()
                                .items_center()
                                .whitespace_nowrap()
                                .rounded(px(m.tooltip_radius))
                                .bg(theme.tooltip_error_bg)
                                .text_color(theme.tooltip_error_text)
                                .shadow(vec![BoxShadow {
                                    color: theme.shadow_medium,
                                    offset: point(px(0.), px(m.popup_shadow_offset_y)),
                                    blur_radius: px(m.popup_shadow_blur),
                                    spread_radius: px(0.),
                                    inset: false,
                                }])
                                .child(words),
                        )
                    }))
                    .into_any_element()
            }
            Kind::Link => div()
                .id(ElementId::Name(format!("settings-link-{key}").into()))
                .min_w_0()
                .truncate()
                .text_color(theme.link)
                .cursor_pointer()
                .on_click(self.edit_link(Some(key), cx))
                .child("Edit in settings.json")
                .into_any_element(),
            // M10: the toolchain in use; a click opens the selector.
            Kind::Toolchain(kind) => {
                let label = self
                    .toolchain_rows(cx)
                    .into_iter()
                    .find(|r| r.kind == kind)
                    .map(|r| r.label)
                    .unwrap_or_default();
                dropdown_box(label, false, false, theme, m)
                    .id(ElementId::Name(format!("settings-toolchain-{kind}").into()))
                    .cursor_pointer()
                    .on_click(|_, window, cx| {
                        window.dispatch_action(Box::new(crate::actions::SelectToolchain), cx)
                    })
                    .into_any_element()
            }
            Kind::Checkbox => div().into_any_element(),
        }
    }

    fn render_content(
        &mut self,
        stacked: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Where each listed row's part starts, from the page's top: its
        // place in the window less the page's, plus the scroll.
        let origin = Rc::new(std::cell::Cell::new(0f32));
        self.anchors.borrow_mut().clear();
        let (anchors, scroll) = (self.anchors.clone(), self.content_scroll.clone());
        let awaiting_layout = self.scroll_seen.is_none().then(|| cx.entity_id());
        let anchor = |row: TreeRow| {
            let (anchors, origin, scroll) = (anchors.clone(), origin.clone(), scroll.clone());
            gpui::canvas(
                move |b, _, _| {
                    let y = f32::from(b.top()) - origin.get() - f32::from(scroll.offset().y);
                    anchors.borrow_mut().insert(row, y);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_0()
        };
        let card_gap = self.card_gap(m);
        let mut blocks: Vec<gpui::AnyElement> = Vec::new();
        for (s, section) in self.sections().iter().enumerate() {
            if self.section_count(s) == 0 {
                continue;
            }
            let mut card: Vec<gpui::AnyElement> = Vec::new();
            // M10: the spacer goes between titled groups only; an untitled
            // first group (the workspace's "Add toolchain") has none after
            // it, as `start_of` counts (`toolchains-settings-workspace-full.png`).
            let mut titled_before = false;
            for (g, group) in section.groups.iter().enumerate() {
                if self.group_count(s, g) == 0 {
                    continue;
                }
                if let Some(title) = group.title {
                    if std::mem::replace(&mut titled_before, true) {
                        card.push(div().h(px(m.settings_group_spacer)).into_any_element());
                    }
                    card.push(
                        div()
                            .relative()
                            .child(anchor(TreeRow::Group(s, g)))
                            .h(px(m.settings_group_title_line))
                            .mt(px(m.settings_group_top))
                            .mb(px(m.settings_group_gap))
                            .pl(px(m.settings_card_pad_x))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .text_size(px(m.settings_group_title_size))
                            // A match's wash 18 tall, as a label's (Fleet's
                            // "Git", the polish pass).
                            .line_height(px(m.settings_label_line))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(self.highlighted(title, theme))
                            .into_any_element(),
                    );
                }
                for item in group.items.iter() {
                    if self.matches(section, group, item) {
                        card.push(self.render_item(item, stacked, theme, m, cx));
                    }
                }
            }
            blocks.push(
                div()
                    .relative()
                    .child(anchor(TreeRow::Section(s)))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(m.settings_title_top))
                            .h(px(m.settings_title_line))
                            .mb(px(m.settings_title_gap))
                            .pl(px(m.settings_title_pad_x))
                            .flex()
                            .items_center()
                            .text_size(px(m.settings_title_size))
                            // A match's wash 18 tall here too (Fleet's
                            // "Application", the polish pass).
                            .line_height(px(m.settings_label_line))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child(self.highlighted(section.title, theme)),
                    )
                    .child(
                        div()
                            .pt(px(m.settings_card_pad))
                            .pb(px(self.card_end(section, m)))
                            .rounded(px(m.settings_card_radius))
                            .bg(theme.background_secondary)
                            .flex()
                            .flex_col()
                            .children(card),
                    )
                    .child(div().h(px(card_gap)))
                    .into_any_element(),
            );
        }
        // The page reaches into the gap before it by the reset buttons'
        // room, so its scroll's clip leaves them drawn (left of the cards).
        let gutter = if self.list_shown {
            m.settings_reset_gap + m.settings_reset_box
        } else {
            0.
        };
        // The page starts at the top of the separator so a
        // card scrolled up shows through the translucent line, as Fleet's
        // (`#414245` over a card, `#363739` over the page, the polish pass);
        // the page's coordinates still start under the line.
        let page_top = {
            let origin = origin.clone();
            gpui::canvas(
                move |b, _, cx| {
                    origin.set(f32::from(b.top()));
                    if let Some(id) = awaiting_layout {
                        cx.notify(id);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top(px(m.control_border))
            .left_0()
            .size_0()
        };
        div()
            .flex_1()
            .min_w_0()
            .when(self.list_shown, |d| {
                d.min_w(px(m.settings_page_min_width() + gutter))
            })
            .h_full()
            .relative()
            .child(page_top)
            .child(crate::focus_cycle::scrolls(&self.content_scroll))
            .ml(px(-gutter))
            .mt(px(-m.control_border))
            .child(
                div()
                    .id("settings-content")
                    .size_full()
                    .pl(px(gutter))
                    .pt(px(m.settings_content_top + m.control_border))
                    .overflow_y_scroll()
                    .track_scroll(&self.content_scroll)
                    .flex()
                    .flex_col()
                    .children(blocks),
            )
            .child(crate::focus_cycle::scrolls_end())
            .child(scrollbar(
                "settings-scrollbar",
                &self.content_scroll,
                m.settings_scrollbar,
                theme,
                m,
            ))
    }

    /// Fleet's empty search (`f-24-noresult.png`): the list gone, "No
    /// settings found" over "Adjust your search or discover relevant
    /// plugins".
    fn render_empty(&self, theme: &Theme, m: &Metrics) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .pt(px(m.settings_empty_top))
            .pl(px(m.settings_empty_pad_x))
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(m.settings_empty_title_line))
                    .flex()
                    .items_center()
                    .text_size(px(m.settings_empty_title_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child("No settings found"),
            )
            .child(
                div()
                    .line_height(px(m.settings_label_line))
                    .text_color(theme.text_secondary)
                    .child("Adjust your search or discover relevant plugins"),
            )
    }

    /// M10: a scope's chip in the scope row: filled with a border while
    /// shown (Fleet's selected tab), else the label alone where the chip's
    /// text would be; a click shows the scope. While searching both carry
    /// their count, 0 too, in a round `search.counter.background` badge
    /// (lane D).
    fn scope_chip(
        &self,
        scope: Scope,
        label: SharedString,
        count: Option<usize>,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let shown = self.scope == scope;
        let entity = cx.entity();
        div()
            .id(match scope {
                Scope::Global => "settings-scope-global",
                Scope::Workspace => "settings-scope-workspace",
            })
            .h(px(m.settings_scope_height))
            .min_w_0()
            .when(scope == Scope::Global, |d| d.flex_shrink_0())
            .when(scope == Scope::Workspace, |d| {
                d.tooltip(crate::tooltip::Tooltip::text(label.clone()))
            })
            .pl(px(m.settings_scope_pad_x))
            .pr(px(m.settings_scope_pad_end))
            .flex()
            .items_center()
            .rounded(px(m.button_radius))
            .border(px(m.control_border))
            .whitespace_nowrap()
            .overflow_hidden()
            .cursor_pointer()
            .map(|d| {
                if shown {
                    d.border_color(theme.tab_border_selected_focused)
                        .bg(theme.tab_bg_selected_focused)
                        .text_color(theme.tab_text_selected)
                } else {
                    d.border_color(gpui::transparent_black())
                        .text_color(theme.text_primary)
                        .hover(|s| s.bg(theme.list_bg_hovered))
                }
            })
            // The focus stays where it is: Fleet's search field keeps its
            // ring and caret through a click on a chip.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.set_scope(scope, cx)))
            .child(crate::tool_tab::scope_label(label, shown, m))
            .children(count.map(|n| {
                div()
                    .ml(px(m.settings_badge_gap))
                    .mr(px(m.settings_badge_end))
                    .size(px(m.settings_badge))
                    .flex_shrink_0()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme.search_counter_bg)
                    .font_weight(FontWeight::NORMAL)
                    .text_size(px(m.ui_font_size - 2. * m.zoom))
                    .text_color(theme.text_primary)
                    .child(SharedString::from(n.to_string()))
            }))
    }

    fn page(&mut self, dir: f32, cx: &mut Context<Self>) {
        if Skin::current(cx) == Skin::Tui {
            // Whole rows: a page less one row.
            let (total, visible) = self.tui_extent[TuiBar::Page as usize];
            let step = visible.saturating_sub(1).max(1);
            let top = self.tui_scroll.top;
            let top = if dir > 0. {
                top + step
            } else {
                top.saturating_sub(step)
            };
            self.tui_scroll.top = top.min(total.saturating_sub(visible));
            cx.notify();
            return;
        }
        let m = cx.global::<Metrics>();
        let overlap = px(m.settings_page_overlap);
        let step = (self.content_scroll.bounds().size.height - overlap).max(overlap);
        let max = self.content_scroll.max_offset().y;
        let y = (self.content_scroll.offset().y - step * dir).clamp(-max, px(0.));
        self.content_scroll.set_offset(point(px(0.), y));
        cx.notify();
    }

    fn page_down(&mut self, _: &PopupPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.page(1., cx);
    }

    fn page_up(&mut self, _: &PopupPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.page(-1., cx);
    }

    /// Up to seven rows. A narrow field can open a wider list.
    fn render_options(
        &self,
        item: &'static Item,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let close = entity.clone();
        let choices = self.choices(item, cx).unwrap_or_default();
        let highlight = self.highlight;
        let mut height = 0.;
        let mut shown_rows = 0;
        let rows: Vec<gpui::AnyElement> = choices
            .iter()
            .enumerate()
            .map(|(ix, choice)| {
                let gap = if ix == 0 { 0. } else { m.settings_option_gap };
                if let Choice::Separator = choice {
                    if shown_rows < SETTINGS_OPTIONS_ROWS {
                        height += 1. + 2. * m.menu_separator_pad;
                    }
                    return div()
                        .my(px(m.menu_separator_pad - m.settings_option_gap / 2.))
                        .h(px(1.))
                        .flex_shrink_0()
                        .bg(theme.popup_separator)
                        .into_any_element();
                }
                if shown_rows < SETTINGS_OPTIONS_ROWS {
                    height += gap + m.settings_option_wash;
                    shown_rows += 1;
                }
                let entity = entity.clone();
                let lit = highlight == Some(ix);
                let row = div()
                    .id(ElementId::NamedInteger("settings-option".into(), ix as u64))
                    .h(px(m.settings_option_wash))
                    .px(px(m.popup_row_pad_x))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(m.popup_row_icon_gap))
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .text_color(theme.list_text)
                    .when(lit, |d| d.bg(theme.list_bg_focused))
                    .when(!lit, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, window, cx| {
                        entity.update(cx, |this, cx| this.choose(item, ix, window, cx))
                    });
                match choice {
                    Choice::Value {
                        label,
                        detail,
                        system,
                        ..
                    } => choice_parts(row, label.clone(), detail.clone(), *system, theme)
                        .into_any_element(),
                    _ => row.child("Edit Terminal Profiles...").into_any_element(),
                }
            })
            .collect();
        // The frame, its pads and the rows that show.
        let border = self.hairline;
        let height = 2. * border + 2. * m.settings_options_pad + height;
        let gap = px(m.settings_options_gap);
        let control_height = px(m.settings_control_height);
        let control_width = px(m.settings_control_width);
        let trigger = Rc::new(std::cell::Cell::new(Bounds::default()));
        let outside = trigger.clone();
        let list = crate::menu_placement::overlay(
            div()
                .id("settings-dropdown")
                .occlude()
                .size_full()
                .py(px(m.settings_options_pad))
                .px(px(m.settings_options_pad_x))
                .rounded(px(m.popup_radius))
                .map(|d| crate::theme::with_border(d, px(border)))
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .shadow(vec![BoxShadow {
                    color: theme.shadow_medium,
                    offset: point(px(0.), px(m.settings_options_shadow_y)),
                    blur_radius: px(m.settings_options_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .on_mouse_down_out(move |event, _, cx| {
                    // A press on the control is its own click, which closes it.
                    if outside.get().contains(&event.position) {
                        return;
                    }
                    close.update(cx, |this, cx| {
                        this.dropdown = None;
                        cx.notify();
                    })
                })
                .child(
                    div()
                        .id("settings-dropdown-rows")
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.options_scroll)
                        .flex()
                        .flex_col()
                        .gap(px(m.settings_option_gap))
                        .children(rows),
                ),
            // `slot` is where the list hangs when it opens downwards; the
            // control is the row above it. With no room under it for the
            // list, the list opens above the control.
            move |slot, viewport, natural_width| {
                let above = Bounds::new(
                    point(slot.left(), slot.top() - gap - control_height),
                    gpui::size(slot.size.width, control_height),
                );
                trigger.set(above);
                let mut width = slot.size.width;
                if width < control_width {
                    width = width.max(natural_width().min(control_width));
                }
                crate::menu_placement::dropdown(above, gpui::size(width, px(height)), viewport, gap)
            },
        );
        // The slot the list hangs from: as wide as the control and the
        // overhang on both sides, under the control and the gap; the
        // absolute positions start inside the control's border.
        div()
            .absolute()
            .left(px(-m.control_border - m.settings_options_overhang))
            .right(px(-m.control_border - m.settings_options_overhang))
            .top(px(
                m.settings_control_height - m.control_border + m.settings_options_gap
            ))
            .h(px(0.))
            .child(list)
    }
}

/// A choice's parts in a row of the list or in the closed control: its
/// label, bold when a shell's path follows in grey, and "System" at the
/// end for the system's shell (Fleet's form, lane A).
fn choice_parts<E: ParentElement + FluentBuilder>(
    row: E,
    label: SharedString,
    detail: Option<SharedString>,
    system: bool,
    theme: &Theme,
) -> E {
    row.child(
        div()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .when(detail.is_some(), |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(label),
    )
    .children(detail.map(|path| {
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .text_color(theme.text_secondary)
            .child(path)
    }))
    .when(system, |d| {
        d.child(
            div()
                .flex_shrink_0()
                .text_color(theme.text_secondary)
                .child("System"),
        )
    })
}

/// A text or number field's box, its colours set by the caller.
fn field_box(theme: &Theme, m: &Metrics) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .relative()
        .h(px(m.settings_control_height))
        .px(px(m.settings_control_pad_x))
        .flex()
        .items_center()
        .rounded(px(m.button_radius))
        .map(|d| crate::theme::with_border(d, px(m.control_border)))
        .bg(theme.input_bg)
}

/// A link that is a Tab stop: 1 px of `link.focusOutline` round it while
/// it has the focus (Fleet's Plugins link, lane D).
fn link_ring<E: IntoElement>(link: E, focused: bool, theme: &Theme, m: &Metrics) -> gpui::Div {
    div().relative().child(link).when(focused, |d| {
        d.child(
            div()
                .absolute()
                .top(px(-1.))
                .bottom(px(-1.))
                .left(px(-m.focus_outline))
                .right(px(-m.focus_outline))
                .rounded(px(m.popup_row_radius))
                .border_1()
                .border_color(theme.link_focus_outline),
        )
    })
}

impl SettingsView {
    /// A check box's, drop-down's or link's stop, made when first drawn,
    /// and put in the page's order.
    fn control_stop(&mut self, key: &'static str, cx: &mut Context<Self>) -> FocusHandle {
        let handle = self
            .control_focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle())
            .clone();
        self.page_stops.push(handle.clone());
        handle
    }

    /// Tab's stops (lane D's order on Linux: the search field, the Plugins
    /// link, the page list, the list's "Edit in settings.json", then the
    /// page's controls top to bottom; Fleet's invisible stop after the link
    /// has no WEEP counterpart). The tui skin draws only the page's rows in
    /// view, so its controls come from the page's rows (`tui_stops`), in
    /// the same order, after the field and the list.
    fn focus_stops(&self, tui: &[(FocusHandle, usize)], cx: &App) -> Vec<FocusHandle> {
        let mut out = vec![self.search.read(cx).focus_handle(cx)];
        let tui_skin = Skin::current(cx) == Skin::Tui;
        let empty = !self.query.is_empty() && self.total_count() == 0;
        if !tui_skin {
            out.push(self.plugins_focus.clone());
        }
        if self.list_shown && !empty {
            out.push(self.tree_focus.clone());
            if !tui_skin {
                out.push(self.tree_link_focus.clone());
            }
        }
        if tui_skin {
            out.extend(tui.iter().map(|(h, _)| h.clone()));
        } else {
            out.extend(self.page_stops.iter().cloned());
        }
        out
    }

    /// The tui page's stops with the page row each is on, every one and
    /// not only those in view: a modified row's mark (the reset button,
    /// `docs/tui-skin.md`) and then its check box, drop-down or field.
    fn tui_stops(&mut self, cx: &mut Context<Self>) -> Vec<(FocusHandle, usize)> {
        let width = self.tui_content_cols(Cell::current(cx));
        let lines = self.tui_lines(width);
        let mut out = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            let TuiLine::Item(item) = line else {
                continue;
            };
            if self.modified(item, cx) {
                let reset = self
                    .reset_focus
                    .entry(item.key)
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                out.push((reset, row));
            }
            if !self.enabled(item, cx) {
                continue;
            }
            let handle = match item.kind {
                Kind::Checkbox | Kind::Dropdown(_) | Kind::Font { .. } | Kind::TerminalProfile => {
                    self.control_focus
                        .entry(item.key)
                        .or_insert_with(|| cx.focus_handle())
                        .clone()
                }
                Kind::Text | Kind::Number => self.field(item, cx).read(cx).focus_handle(cx),
                _ => continue,
            };
            out.push((handle, row));
        }
        out
    }

    fn step_focus(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.dropdown = None;
        let tui = if Skin::current(cx) == Skin::Tui {
            self.tui_stops(cx)
        } else {
            Vec::new()
        };
        let stops = self.focus_stops(&tui, cx);
        crate::focus_cycle::step(&stops, forward, window, cx);
        if self.tree_focus.is_focused(window) {
            self.reveal_tree_cursor();
        } else if self.tree_link_focus.is_focused(window) {
            self.tree_scroll.scroll_to_bottom();
        }
        // The tui page is drawn by rows from its scroll: the control Tab
        // reached is brought into the page's view before it is drawn.
        let at = crate::focus_cycle::current(&stops, window, cx);
        if let Some((_, row)) = at.and_then(|at| tui.iter().find(|(h, _)| *h == stops[at])) {
            let (total, visible) = self.tui_extent[TuiBar::Page as usize];
            let top = crate::focus_cycle::reveal_row(self.tui_scroll.top, *row, visible);
            self.tui_scroll.top = top.min(total.saturating_sub(visible));
        }
        cx.notify();
    }

    fn focus_next(
        &mut self,
        _: &crate::focus_cycle::FocusNext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_focus(true, window, cx);
    }

    fn focus_prev(
        &mut self,
        _: &crate::focus_cycle::FocusPrev,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_focus(false, window, cx);
    }
}

/// The page list walks with the keys while it holds the focus: Up and
/// Down select a section or group and bring its part of the page up, Left
/// and Right hide and show a section's groups.
impl crate::list::ListKeys for SettingsView {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.tree_scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.tree_rows().len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        self.tree_cursor()
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.tree_rows().get(ix).copied() {
            self.select(row, cx);
            self.tree_scroll.scroll_to_item(ix);
        }
    }
    fn list_focus(&self) -> Option<FocusHandle> {
        Some(self.tree_focus.clone())
    }
    /// Left on a group selects its section and leaves the page where it
    /// is (Fleet, lane D); on an open section it hides its groups.
    fn list_left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        match self.selected.visible(&self.collapsed) {
            TreeRow::Section(s) if !self.collapsed.contains(&s) => self.toggle_section(s, cx),
            TreeRow::Group(s, _) => {
                self.selected = TreeRow::Section(s);
                self.reveal_tree_cursor();
                cx.notify();
            }
            _ => {}
        }
    }
    fn list_right(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let TreeRow::Section(s) = self.selected.visible(&self.collapsed) {
            if self.collapsed.contains(&s) {
                self.toggle_section(s, cx);
                self.reveal_tree_cursor();
            }
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_window(window, cx);
        let focused = self.search.read(cx).is_focused(window);
        self.follow_field_focus(window, cx);
        self.focused_control = self
            .control_focus
            .iter()
            .find(|(_, h)| h.is_focused(window))
            .map(|(k, _)| *k);
        self.page_stops.clear();
        self.focused_field_now = self
            .fields
            .iter()
            .find(|(_, f)| f.read(cx).is_focused(window))
            .map(|(k, _)| *k);
        self.focused_reset = self
            .reset_focus
            .iter()
            .find(|(_, h)| h.is_focused(window))
            .map(|(k, _)| *k);
        // M10: the toolchain kinds in the workspace, for `matches`.
        self.present_kinds = self.toolchain_rows(cx).iter().map(|r| r.kind).collect();
        self.formatting_present = self.formatting.as_ref().map(|f| f(cx)).unwrap_or_default();
        self.lookups_present = self.lookups.as_ref().map(|f| f(cx)).unwrap_or_default();
        let count = (!self.query.is_empty()).then(|| self.total_count());
        self.hairline = f32::from(crate::theme::popup_border(window));
        if Skin::current(cx) == Skin::Tui {
            return self
                .render_tui(count, &theme, &m, window, cx)
                .into_any_element();
        }
        let empty = count == Some(0);
        let layout = PageLayout::fit(self.pane_size.get(), &m);
        if self.list_shown != layout.tree {
            self.anchors.borrow_mut().clear();
            self.list_shown = layout.tree;
        }
        self.follow_scroll(&m);
        let measure = {
            let seen = self.pane_size.clone();
            let id = cx.entity_id();
            gpui::canvas(
                move |bounds, _, cx| {
                    seen.set(bounds.size);
                    if PageLayout::fit(bounds.size, &m) != layout {
                        cx.notify(id);
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        let mut m = m;
        if layout.short {
            m.settings_field_top = m.settings_separator_gap;
            m.settings_scope_gap = m.settings_separator_gap;
            m.settings_empty_top = m.settings_separator_gap;
            m.settings_content_top = 0.;
            m.settings_tree_top = m.settings_separator_gap;
            m.settings_title_top = m.settings_separator_gap;
            m.settings_group_top = 0.;
            m.settings_group_title_line = m.settings_control_height;
        }
        div()
            .relative()
            .child(measure)
            .key_context("SettingsTool")
            .track_focus(&self.focus_handle)
            // Escape with a list opened by a click (the page has the focus):
            // the list shuts, as Fleet's.
            .on_action(cx.listener(|this, _: &crate::actions::FocusEditor, _, cx| {
                if this.dropdown.take().is_some() {
                    cx.notify();
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .size_full()
            .flex()
            .justify_center()
            // M10: in a pane narrower than the column, the column takes the
            // pane less this inset at each side (`fixes/f01.png`, 528 px).
            .px(px(m.settings_column_inset))
            .map(|d| theme.ui_text(d))
            .text_color(theme.text_primary)
            // Fleet puts the odd pixel on the left. The spacer shrinks to zero
            // before the column gives up any of its width.
            .when(cfg!(windows) && window.scale_factor() == 1., |d| {
                d.child(div().w(px(1.)).min_w_0())
            })
            .child(
                div()
                    .w_full()
                    .max_w(px(m.settings_column_width))
                    .min_w_0()
                    .flex_shrink_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .mt(px(m.settings_field_top))
                            .flex_shrink_0()
                            .flex()
                            .child(
                                frame(focused, window, &theme, &m)
                                    .h(px(m.settings_field_height))
                                    .pl(px(m.settings_control_pad_x))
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
                                            .child(self.search.clone()),
                                    ),
                            ),
                    )
                    // The scope row: Global, the workspace, Plugins.
                    .child(
                        div()
                            .mt(px(m.settings_scope_gap))
                            .h(px(m.settings_scope_height))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            // M10: either scope is a chip; the one shown
                            // is filled (`f-ws-0.png`, `f-ws-1.png`).
                            .child(self.scope_chip(
                                Scope::Global,
                                SharedString::from("Global"),
                                count.map(|_| self.scope_count(Scope::Global)),
                                &theme,
                                &m,
                                cx,
                            ))
                            .child(div().w(px(m.settings_scope_chip_gap)).flex_shrink_0())
                            .child(self.scope_chip(
                                Scope::Workspace,
                                self.root_name.clone(),
                                count.map(|_| self.scope_count(Scope::Workspace)),
                                &theme,
                                &m,
                                cx,
                            ))
                            .child(div().flex_1().min_w(px(m.settings_scope_chip_gap)))
                            .child(link_ring(
                                crate::focus_cycle::stop(
                                    div()
                                        .id("settings-plugins")
                                        .flex_shrink_0()
                                        .text_color(theme.link)
                                        .cursor_pointer()
                                        .on_click(|_, window, cx| open_plugins(window, cx))
                                        .map(|d| {
                                            if layout.tree || !layout.stacked {
                                                return d.child("Plugins");
                                            }
                                            d.size(px(m.goto_icon_button))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(m.button_radius))
                                                .hover(|s| s.bg(theme.ghost_hovered))
                                                .tooltip(crate::tooltip::Tooltip::text("Plugins"))
                                                .child(icon(
                                                    "expui/nodes/plugin",
                                                    m.icon_size,
                                                    theme.link,
                                                ))
                                        }),
                                    &self.plugins_focus,
                                    open_plugins,
                                ),
                                self.plugins_focus.is_focused(window),
                                &theme,
                                &m,
                            )),
                    )
                    .child(
                        div()
                            // The separator's place; it is painted below,
                            // over the page.
                            .mt(px(m.settings_separator_gap))
                            .h(px(m.control_border))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .flex()
                            .gap(px(m.settings_content_gap))
                            .when(self.list_shown && !empty, |d| {
                                let tree_focused = self.tree_focus.is_focused(window);
                                let link_focused = self.tree_link_focus.is_focused(window);
                                let tree = crate::list::keys(
                                    div()
                                        .key_context(crate::list::context("SettingsTree"))
                                        .track_focus(&self.tree_focus)
                                        .h_full()
                                        .w(px(m.settings_tree_width))
                                        .min_w_0()
                                        .child(self.render_tree(
                                            tree_focused,
                                            link_focused,
                                            &theme,
                                            &m,
                                            cx,
                                        )),
                                    cx,
                                );
                                d.child(tree)
                            })
                            .map(|d| {
                                if empty {
                                    d.child(self.render_empty(&theme, &m).into_any_element())
                                } else {
                                    d.child(
                                        self.render_content(layout.stacked, &theme, &m, cx)
                                            .into_any_element(),
                                    )
                                }
                            })
                            // The separator, after the page: at a zoom that
                            // puts its edge between device pixels, a card
                            // scrolled under it painted over the line.
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(-m.control_border))
                                    .h(px(m.control_border))
                                    .bg(theme.separator),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// The Plugins link: Fleet's `open-plugins` (its Plugins tab), when the
/// keymap's table has the id; nothing else in WEEP yet.
fn open_plugins(window: &mut Window, cx: &mut App) {
    if let Some(action) = crate::keymap::action_for("open-plugins") {
        window.dispatch_action(action, cx);
    }
}

// ---- the tui skin -----------------------------------------------------------------------

/// One row of the page in the tui skin.
#[derive(Clone, Debug)]
enum TuiLine {
    /// A section's title, bold.
    Section(usize),
    /// A group's heading: a rule with the title set in.
    Group(usize, usize, &'static str),
    Item(&'static Item),
    /// A line of an item's description, under its label.
    Description(String, bool),
    /// A row's sub-heading over it (On reformat's "ESLint"), bold.
    Heading(&'static str),
    Blank,
}

/// The page list's width in cells.
const TUI_TREE_COLS: usize = 24;
/// A dropdown's or a field's width in cells.
const TUI_VALUE_COLS: usize = 24;
/// The search field's least width in cells, the prompt's two in it (M10,
/// estimate).
const TUI_MIN_FIELD_COLS: usize = 13;
/// Below this the field's prompt has no blank cell after it (estimate).
const TUI_BLANK_FIELD_COLS: usize = 8;

/// The workspace chip's name in cells on row 0 of a view `cols` wide, the
/// rest of the row taking `others` (the other chips, the name's padding and
/// count): at most 20, giving way to the field down to 4.
fn tui_name_cols(cols: usize, others: usize) -> usize {
    cols.saturating_sub(3 + others + TUI_MIN_FIELD_COLS)
        .clamp(4, 20)
}

/// `text` wrapped on words into lines of at most `width` chars.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// `text` cut to `width` chars, the last one an ellipsis when cut.
fn fit(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push('…');
    out
}

impl SettingsView {
    /// The page list's columns for a view `cols` wide.
    fn tui_tree_cols(&self) -> usize {
        if self.list_shown {
            TUI_TREE_COLS
        } else {
            0
        }
    }

    /// The page's columns: right of the list, its rule and a blank column,
    /// and one cell in from the frame.
    fn tui_content_cols(&self, _cell: Cell) -> usize {
        let cols = self.tui_grid.get().0;
        if !self.list_shown {
            // One cell in from the frame at each side.
            return cols.saturating_sub(2);
        }
        cols.saturating_sub(self.tui_tree_cols() + 3)
    }

    /// The rows the page and the list show: under the search row and its
    /// rule.
    fn tui_visible(&self) -> usize {
        self.tui_grid.get().1.saturating_sub(2)
    }

    /// The page as rows: each section's title, its groups' headings, the
    /// items and their descriptions wrapped to `width`.
    fn tui_lines(&self, width: usize) -> Vec<TuiLine> {
        let mut lines = Vec::new();
        for (s, section) in self.sections().iter().enumerate() {
            if self.section_count(s) == 0 {
                continue;
            }
            if !lines.is_empty() {
                lines.push(TuiLine::Blank);
            }
            lines.push(TuiLine::Section(s));
            for (g, group) in section.groups.iter().enumerate() {
                if self.group_count(s, g) == 0 {
                    continue;
                }
                if let Some(title) = group.title {
                    lines.push(TuiLine::Blank);
                    lines.push(TuiLine::Group(s, g, title));
                }
                for item in group
                    .items
                    .iter()
                    .filter(|i| self.matches(section, group, i))
                {
                    if let Some(heading) = item.heading {
                        lines.push(TuiLine::Heading(heading));
                    }
                    lines.push(TuiLine::Item(item));
                    if let Some(d) = item.description {
                        let indent = 2 + if item.indent { 2 } else { 0 };
                        for line in wrap(d, width.saturating_sub(indent + 1).max(8)) {
                            lines.push(TuiLine::Description(line, item.indent));
                        }
                    }
                }
            }
        }
        lines
    }

    /// The scroll of the page (`TuiBar::Page`) or of the list.
    fn tui_rows_mut(&mut self, bar: TuiBar) -> &mut skin::RowScroll {
        match bar {
            TuiBar::Page => &mut self.tui_scroll,
            TuiBar::List => &mut self.tui_tree_scroll,
        }
    }

    /// A click or a drag at window `y` on a scroll bar (`bounds`): the
    /// thumb centres there, on a whole row.
    fn tui_bar_to(
        &mut self,
        bar: TuiBar,
        y: Pixels,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if bounds.size.height <= px(0.) {
            return;
        }
        let (total, visible) = self.tui_extent[bar as usize];
        let frac = ((y - bounds.origin.y) / bounds.size.height).clamp(0., 1.);
        let top = (frac * total as f32 - visible as f32 / 2.).round().max(0.) as usize;
        self.tui_rows_mut(bar).top = top.min(total.saturating_sub(visible));
        cx.notify();
    }

    /// What the tab sets on its island's frame in the tui skin: the rule
    /// under the search row (`├──┤`), the rule between the page list and
    /// the page from it to the bottom edge (`┬ │ ┴`), and the page's
    /// scroll bar on the right edge.
    pub fn tui_edges(&self, cell: Cell, theme: &Theme, m: Metrics) -> skin::Edges {
        skin::Edges {
            rules_from_top: vec![2],
            vrules: if self.list_shown {
                vec![(self.tui_tree_cols() + 1, 2)]
            } else {
                Vec::new()
            },
            right: Some(self.tui_bars.edge(cell, theme.scrollbar_thumb, m)),
            ..Default::default()
        }
    }

    fn render_tui(
        &mut self,
        count: Option<usize>,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.tui_bars.clear();
        let cell = Cell::current(cx);
        let cols = self.tui_grid.get().0;
        // The list only while the view is three lists wide (it took a third
        // of a narrower one before).
        self.list_shown = cols == 0 || cols >= 3 * TUI_TREE_COLS;
        let visible = self.tui_visible();
        let tree_cols = self.tui_tree_cols();
        let list_shown = self.list_shown;
        let width = self.tui_content_cols(cell);
        let measure = skin::measure(cell, &self.tui_grid);
        // The page first: its scroll picks the list's selected row.
        let content = self.render_tui_content(width, visible, cell, theme, m, cx);
        let tree_focused = self.tree_focus.is_focused(window);
        let tree = self.render_tui_tree(tree_cols, visible, tree_focused, cell, theme, cx);
        // Row 0: one cell in, the search field (its first cell the mark:
        // a painted lens, or the input's `›` while focused), then the scope: `Global`
        // filled, the workspace, Plugins, ending one cell in.
        let global = match count.filter(|_| self.scope == Scope::Global) {
            Some(n) => format!(" Global {n} "),
            None => " Global ".to_string(),
        };
        let plugins = " Plugins";
        // M10: in a narrow pane the workspace's name gives way, so the field
        // keeps `TUI_MIN_FIELD_COLS` (it went to nothing under the chips).
        let root_count = count
            .filter(|_| self.scope == Scope::Workspace)
            .map(|n| format!("{n} "))
            .unwrap_or_default();
        let name_cols = tui_name_cols(
            cols,
            Cell::text_cols(&global) + Cell::text_cols(plugins) + 2 + root_count.chars().count(),
        );
        let root = format!(" {} {root_count}", fit(&self.root_name, name_cols));
        let scope_cols =
            Cell::text_cols(&global) + Cell::text_cols(&root) + Cell::text_cols(plugins);
        let field_cols = cols.saturating_sub(scope_cols + 3);
        // A field of a few cells gives the query the prompt's blank one.
        self.search.update(cx, |input, _| {
            input.tui_blank = field_cols >= TUI_BLANK_FIELD_COLS
        });
        let searching = self.search.read(cx).is_focused(window);
        let search = div()
            .h(px(cell.h))
            .w(cell.cols(cols))
            .flex()
            .whitespace_nowrap()
            .child(div().w(cell.cols(1)).flex_shrink_0())
            .child(
                div()
                    .relative()
                    .w(cell.cols(field_cols))
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .child(self.search.clone())
                    .when(!searching, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(cell.cols(1))
                                // The toolbar's painted lens: the font has
                                // no `⌕` (rule 3).
                                .child(crate::toolbar::paint_search(cell, theme.text_tertiary)),
                        )
                    }),
            )
            .child(div().w(cell.cols(1)).flex_shrink_0())
            // M10: the scope shown is filled, the other is a click away.
            .child(self.tui_scope(Scope::Global, global, theme, cx))
            .child(self.tui_scope(Scope::Workspace, root, theme, cx))
            .child(div().flex_shrink_0().text_color(theme.link).child(plugins));
        // The page's scroll bar is the frame's right edge (`tui_edges`).
        let page_bar = {
            let (total, page_rows) = self.tui_extent[TuiBar::Page as usize];
            let entity = cx.entity();
            div()
                .absolute()
                .left_0()
                .top(cell.rows(2))
                .w(cell.cols(1))
                .h(cell.rows(visible))
                .child(
                    self.tui_bars
                        .add(self.tui_scroll.top, page_rows, total, move |to, cx| {
                            entity.update(cx, |this, cx| {
                                this.tui_scroll.top = to;
                                cx.notify();
                            })
                        }),
                )
        };
        let list_bar = self
            .tui_bar(TuiBar::List, cell, cx)
            .absolute()
            .left(cell.cols(tree_cols))
            .top(cell.rows(2))
            .w(cell.cols(1))
            .h(cell.rows(visible));
        div()
            .key_context("SettingsTool")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .size_full()
            .relative()
            .font_family(theme.mono_font.clone())
            .text_size(px(cell.font_size))
            .line_height(px(cell.h))
            .text_color(theme.text_primary)
            .child(measure)
            .child(div().absolute().top_0().left_0().child(search))
            .when(list_shown, |d| {
                d.child(
                    crate::list::keys(
                        div()
                            .id("settings-tree-tui")
                            .key_context(crate::list::context("SettingsTree"))
                            .track_focus(&self.tree_focus),
                        cx,
                    )
                    .absolute()
                    .left_0()
                    .top(cell.rows(2))
                    .w(cell.cols(tree_cols))
                    .h(cell.rows(visible))
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                        let (total, visible) = this.tui_extent[TuiBar::List as usize];
                        if this.tui_tree_scroll.wheel(ev, cell, total, visible) {
                            cx.notify();
                        }
                    }))
                    .child(tree),
                )
                .child(list_bar)
            })
            .child(
                div()
                    .id("settings-page-tui")
                    .absolute()
                    .left(cell.cols(if list_shown { tree_cols + 2 } else { 1 }))
                    .top(cell.rows(2))
                    .w(cell.cols(width))
                    .h(cell.rows(visible))
                    .on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
                        let (total, visible) = this.tui_extent[TuiBar::Page as usize];
                        if this.tui_scroll.wheel(ev, cell, total, visible) {
                            cx.notify();
                        }
                    }))
                    .child(content),
            )
            .child(page_bar)
    }

    /// M10: a scope in the tui scope row: filled while shown.
    fn tui_scope(
        &self,
        scope: Scope,
        text: String,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let shown = self.scope == scope;
        let entity = cx.entity();
        div()
            .id(match scope {
                Scope::Global => "settings-scope-global",
                Scope::Workspace => "settings-scope-workspace",
            })
            .flex_shrink_0()
            .cursor_pointer()
            .map(|d| {
                if shown {
                    d.bg(theme.tab_bg_selected_focused)
                        .text_color(theme.tab_text_selected)
                        .font_weight(FontWeight::BOLD)
                } else {
                    d.text_color(theme.text_primary)
                        .hover(|s| s.bg(theme.list_bg_hovered))
                }
            })
            .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.set_scope(scope, cx)))
            .child(SharedString::from(text))
    }

    /// A scroll bar in a one-cell column: the thumb in whole rows on the
    /// line the column carries (the frame's right edge for the page, the
    /// list's rule for the list); a click or a drag scrolls.
    fn tui_bar(&self, bar: TuiBar, cell: Cell, cx: &Context<Self>) -> gpui::Canvas<Hitbox> {
        let entity = cx.entity();
        gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let m = *cx.global::<Metrics>();
                let theme = cx.global::<Theme>().clone();
                let (top, (total, visible), dragging) = {
                    let this = entity.read(cx);
                    let top = match bar {
                        TuiBar::Page => this.tui_scroll.top,
                        TuiBar::List => this.tui_tree_scroll.top,
                    };
                    (
                        top,
                        this.tui_extent[bar as usize],
                        this.tui_drag == Some(bar),
                    )
                };
                if total <= visible {
                    return;
                }
                let thumb = if dragging {
                    theme.scrollbar_thumb_pressed
                } else if hitbox.is_hovered(window) {
                    theme.scrollbar_thumb_hovered
                } else {
                    theme.scrollbar_thumb
                };
                skin::paint_scrollbar(
                    window,
                    bounds,
                    cell,
                    top as f32,
                    visible as f32,
                    total as f32,
                    None,
                    thumb,
                    &m,
                );
                let (down, moved, up) = (entity.clone(), entity.clone(), entity.clone());
                window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        down.update(cx, |this, cx| {
                            this.tui_drag = Some(bar);
                            this.tui_bar_to(bar, ev.position.y, bounds, cx);
                        });
                    }
                });
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.pressed_button == Some(MouseButton::Left)
                        && moved.read(cx).tui_drag == Some(bar)
                    {
                        moved.update(cx, |this, cx| {
                            this.tui_bar_to(bar, ev.position.y, bounds, cx)
                        });
                    }
                });
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && ev.button == MouseButton::Left
                        && up.read(cx).tui_drag == Some(bar)
                    {
                        up.update(cx, |this, cx| {
                            this.tui_drag = None;
                            cx.notify();
                        });
                    }
                });
            },
        )
    }

    /// The page list: a row per section and titled group, the selected one
    /// filled; `visible` rows from the list's scroll.
    fn render_tui_tree(
        &mut self,
        cols: usize,
        visible: usize,
        focused: bool,
        cell: Cell,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // `mark`: a section with groups and whether they show; its three
        // cells take the click that hides or shows them.
        let mut selected_at = None;
        let mut push = |row: TreeRow, mark: Option<bool>, text: String, count: Option<usize>| {
            let selected = self.selected == row;
            if selected {
                selected_at = Some(rows.len());
            }
            let entity = entity.clone();
            let toggle = entity.clone();
            let id = match row {
                TreeRow::Section(s) => ElementId::NamedInteger("settings-section".into(), s as u64),
                TreeRow::Group(s, g) => {
                    ElementId::NamedInteger("settings-group".into(), (s * 100 + g) as u64)
                }
            };
            let count = count.map(|n| format!(" {n}")).unwrap_or_default();
            let lead = if mark.is_some() { 3 } else { 0 };
            let room = cols.saturating_sub(count.chars().count() + 1 + lead);
            rows.push(
                div()
                    .id(id)
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(theme.list_text)
                    .when(selected, |d| {
                        d.font_weight(FontWeight::BOLD).map(|d| {
                            if focused {
                                d.bg(theme.list_bg_focused)
                                    .text_color(theme.list_text_focused)
                            } else {
                                d.bg(theme.list_bg_selected)
                            }
                        })
                    })
                    .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.select(row, cx)))
                    .when_some(mark, |d, open| {
                        let TreeRow::Section(section) = row else {
                            return d;
                        };
                        d.child(
                            div()
                                .id("settings-section-mark")
                                .flex_shrink_0()
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    toggle.update(cx, |this, cx| this.toggle_section(section, cx))
                                })
                                .child(if open { " ▾ " } else { " ▸ " }),
                        )
                    })
                    .child(SharedString::from(fit(&text, room)))
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(count)),
                    )
                    .into_any_element(),
            );
        };
        for (s, section) in self.sections().iter().enumerate() {
            let count = self.section_count(s);
            if count == 0 {
                continue;
            }
            let titled = (0..section.groups.len())
                .any(|g| section.groups[g].title.is_some() && self.group_count(s, g) > 0);
            let open = !self.collapsed.contains(&s);
            // A section's own count only while its groups do not show theirs.
            let groups_shown = titled && open;
            let searching = !self.query.is_empty();
            let lead = if titled { "" } else { "   " };
            push(
                TreeRow::Section(s),
                titled.then_some(open),
                format!("{lead}{}", section.title),
                (searching && !groups_shown).then_some(count),
            );
            if titled && open {
                for (g, group) in section.groups.iter().enumerate() {
                    let n = self.group_count(s, g);
                    if let (Some(title), true) = (group.title, n > 0) {
                        push(
                            TreeRow::Group(s, g),
                            None,
                            format!("     {title}"),
                            (!self.query.is_empty()).then_some(n),
                        );
                    }
                }
            }
        }
        let total = rows.len();
        self.tui_extent[TuiBar::List as usize] = (total, visible);
        let scroll = &mut self.tui_tree_scroll;
        // The selected row into view when it changed (the page scrolled).
        if let Some(at) = selected_at {
            scroll.follow(at, total, visible);
        }
        scroll.top = scroll.top.min(total.saturating_sub(visible));
        let top = scroll.top;
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(rows.into_iter().skip(top).take(visible))
    }

    /// The page: the rows of `tui_lines`, `width` cells wide, `visible` of
    /// them from the page's scroll.
    fn render_tui_content(
        &mut self,
        width: usize,
        visible: usize,
        cell: Cell,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lines = self.tui_lines(width);
        let total = lines.len();
        self.tui_extent[TuiBar::Page as usize] = (total, visible);
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(visible));
        let top = self.tui_scroll.top;
        // The page scrolled: the listed row whose part is at its top.
        if top != self.tui_seen {
            self.tui_seen = top;
            let starts: Vec<(TreeRow, f32)> = lines
                .iter()
                .enumerate()
                .filter_map(|(i, line)| match line {
                    TuiLine::Section(s) => Some((TreeRow::Section(*s), i as f32)),
                    TuiLine::Group(s, g, _) => Some((TreeRow::Group(*s, *g), i as f32)),
                    _ => None,
                })
                .collect();
            let max = total.saturating_sub(visible);
            if let Some(row) = row_at(&starts, probe(top as f32, max as f32, visible as f32)) {
                self.selected = self.enter(row);
            }
        }
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        let row = || {
            div()
                .h(px(cell.h))
                .w(cell.cols(width))
                .flex()
                .flex_shrink_0()
                .whitespace_nowrap()
        };
        for (i, line) in lines.into_iter().enumerate().skip(top).take(visible) {
            rows.push(match line {
                TuiLine::Blank => row().into_any_element(),
                TuiLine::Section(s) => row()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(self.sections()[s].title)
                    .into_any_element(),
                TuiLine::Group(_, _, title) => skin::section(
                    cell,
                    width,
                    vec![div()
                        .flex_shrink_0()
                        .text_color(theme.text_primary)
                        .font_weight(FontWeight::BOLD)
                        .child(self.highlighted(&format!(" {title} "), theme))
                        .into_any_element()],
                    theme.border,
                    theme.island_background,
                    *m,
                )
                .into_any_element(),
                TuiLine::Heading(title) => row()
                    .pl(cell.cols(2))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme.text_primary)
                    .child(self.highlighted(title, theme))
                    .into_any_element(),
                TuiLine::Description(text, indent) => row()
                    .pl(cell.cols(2 + if indent { 2 } else { 0 }))
                    .text_color(theme.text_secondary)
                    .child(text)
                    .into_any_element(),
                TuiLine::Item(item) => {
                    // The rows a dropdown's box has under and over its row.
                    let at = i - top;
                    let room = (visible.saturating_sub(at + 1), at + 2);
                    self.render_tui_item(item, width, room, cell, theme, m, cx)
                }
            });
        }
        if rows.is_empty() {
            rows.push(
                row()
                    .text_color(theme.text_tertiary)
                    .child("Nothing matches")
                    .into_any_element(),
            );
        }
        div()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(rows)
    }

    /// A setting as a row: `● Label ........ value`, the mark when the key is
    /// set in WEEP's file, the leader dots in `text_tertiary`, the value
    /// right-aligned (`[x]`, `[ dark      ▾ ]`, a field). `room` is the rows
    /// under and over the row, for a dropdown's box.
    #[allow(clippy::too_many_arguments)]
    fn render_tui_item(
        &mut self,
        item: &'static Item,
        width: usize,
        room: (usize, usize),
        cell: Cell,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let entity = cx.entity();
        let value = self.value_of(item, cx);
        let modified = self.modified(item, cx);
        let indent = if item.indent { 2 } else { 0 };
        let key = item.key;
        let value_cols = TUI_VALUE_COLS.min(width / 2).max(8);
        let keymap = key == "keymap";
        // A check box or drop-down holding the focus (Tab) is filled as a
        // focused row; Enter and Space press it as in the Fleet skin.
        let focused = self.focused_control == Some(key);
        // A row greyed out: its control in the disabled text, no stop.
        let enabled = self.enabled(item, cx);
        if !enabled && self.dropdown == Some(key) {
            self.dropdown = None;
        }
        let (control, control_cols): (gpui::AnyElement, usize) = match item.kind {
            Kind::Checkbox if !enabled => (
                div()
                    .text_color(theme.checkbox_text_disabled)
                    .child(skin::checkbox(value.as_bool().unwrap_or(false)))
                    .into_any_element(),
                3,
            ),
            Kind::Checkbox => {
                let on = value.as_bool().unwrap_or(false);
                let handle = self.control_stop(key, cx);
                let press = entity.clone();
                (
                    crate::focus_cycle::tui_fill(
                        crate::focus_cycle::stop(
                            div()
                                .text_color(if on {
                                    theme.text_primary
                                } else {
                                    theme.text_secondary
                                })
                                .child(skin::checkbox(on)),
                            &handle,
                            move |_, cx| {
                                press.update(cx, |this, cx| this.set(key, Value::Bool(!on), cx))
                            },
                        ),
                        focused,
                        theme,
                    )
                    .into_any_element(),
                    3,
                )
            }
            Kind::Dropdown(_) | Kind::Font { .. } | Kind::TerminalProfile => {
                let cols = if keymap {
                    value_cols.saturating_sub(9).max(8)
                } else {
                    value_cols
                };
                let text = fit(&self.choice_label(item, &value, cx), cols - 6);
                let pad = cols - 6 - text.chars().count();
                let face = SharedString::from(format!("[ {text}{} ▾ ]", " ".repeat(pad)));
                if !enabled {
                    (
                        div()
                            .w(cell.cols(cols))
                            .flex_shrink_0()
                            .text_color(theme.dropdown_text_disabled)
                            .child(face)
                            .into_any_element(),
                        cols,
                    )
                } else {
                    let open = entity.clone();
                    let list = (self.dropdown == Some(key))
                        .then(|| self.render_tui_options(item, cols, room, cell, theme, m, cx));
                    let handle = self.control_stop(key, cx);
                    let (press, up, down, escape) = (
                        entity.clone(),
                        entity.clone(),
                        entity.clone(),
                        entity.clone(),
                    );
                    let drop = div()
                        .id(ElementId::Name(format!("settings-drop-{key}").into()))
                        .relative()
                        .w(cell.cols(cols))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(theme.dropdown_text)
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            open.update(cx, |this, cx| this.toggle_dropdown(item, cx))
                        })
                        .child(face)
                        .children(list);
                    // As in the Fleet skin: Enter and Space open the list and
                    // write its highlighted row, Up and Down move the
                    // highlight, Escape shuts it.
                    let drop = crate::focus_cycle::stop(drop, &handle, move |window, cx| {
                        press.update(cx, |this, cx| this.press_dropdown(item, window, cx))
                    })
                    .key_context(crate::list::context(crate::focus_cycle::STOP))
                    .on_action(move |_: &crate::list::Up, _, cx| {
                        up.update(cx, |this, cx| this.step_option(item, false, cx))
                    })
                    .on_action(move |_: &crate::list::Down, _, cx| {
                        down.update(cx, |this, cx| this.step_option(item, true, cx))
                    })
                    .on_action(
                        move |_: &crate::actions::FocusEditor, _, cx| {
                            escape.update(cx, |this, cx| {
                                if this.dropdown == Some(key) {
                                    this.dropdown = None;
                                    cx.notify();
                                } else {
                                    cx.propagate();
                                }
                            })
                        },
                    );
                    (
                        crate::focus_cycle::tui_fill(drop, focused, theme).into_any_element(),
                        cols,
                    )
                }
            }
            Kind::Text | Kind::Number if !enabled => (
                div()
                    .w(cell.cols(value_cols))
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .text_color(theme.input_text_disabled)
                    .child(SharedString::from(format!(
                        "[{}]",
                        fit(&value_text(&value), value_cols.saturating_sub(2))
                    )))
                    .into_any_element(),
                value_cols,
            ),
            Kind::Text | Kind::Number => {
                let input = self.field(item, cx);
                // `[›value       ]`: the field between brackets, on
                // `input_bg`; its first cell is the input's `›` mark.
                (
                    div()
                        .w(cell.cols(value_cols))
                        .h(px(cell.h))
                        .flex()
                        .flex_shrink_0()
                        .text_color(theme.text_secondary)
                        .child(div().w(cell.cols(1)).flex_shrink_0().child("["))
                        .child(
                            div()
                                .w(cell.cols(value_cols - 2))
                                .h(px(cell.h))
                                .flex_shrink_0()
                                .child(input),
                        )
                        .child(div().w(cell.cols(1)).flex_shrink_0().child("]"))
                        .into_any_element(),
                    value_cols,
                )
            }
            Kind::Link => (
                div()
                    .id(ElementId::Name(format!("settings-link-{key}").into()))
                    .text_color(theme.link)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .on_click(self.edit_link(Some(key), cx))
                    .child("Edit in settings.json")
                    .into_any_element(),
                21,
            ),
            // M10: `[ Rust 1.95.0 ▾ ]`, a click opens the selector.
            Kind::Toolchain(kind) => {
                let label = self
                    .toolchain_rows(cx)
                    .into_iter()
                    .find(|r| r.kind == kind)
                    .map(|r| r.label.to_string())
                    .unwrap_or_default();
                let text = fit(&label, value_cols - 6);
                let pad = value_cols - 6 - text.chars().count();
                (
                    div()
                        .id(ElementId::Name(format!("settings-toolchain-{kind}").into()))
                        .w(cell.cols(value_cols))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(theme.dropdown_text)
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::actions::SelectToolchain), cx)
                        })
                        .child(SharedString::from(format!(
                            "[ {text}{} ▾ ]",
                            " ".repeat(pad)
                        )))
                        .into_any_element(),
                    value_cols,
                )
            }
        };
        let extra = if keymap { 9 } else { 0 };
        let label_cols = Cell::text_cols(item.label);
        let room = width.saturating_sub(2 + indent + 2 + control_cols + extra);
        let label_cols = label_cols.min(room);
        let dots = room - label_cols;
        let label: gpui::AnyElement = if label_cols < Cell::text_cols(item.label) {
            SharedString::from(fit(item.label, label_cols)).into_any_element()
        } else {
            self.highlighted(item.label, theme).into_any_element()
        };
        let toggle = entity.clone();
        let checkbox = matches!(item.kind, Kind::Checkbox) && enabled;
        let on = value.as_bool().unwrap_or(false);
        let mark = self.tui_mark(item, modified, 2 + indent, cell, theme, cx);
        div()
            .id(ElementId::Name(format!("settings-row-{key}").into()))
            .when(modified, |d| d.on_hover(self.hover_reset(key, false, cx)))
            .h(px(cell.h))
            .w(cell.cols(width))
            .flex()
            .flex_shrink_0()
            .whitespace_nowrap()
            .when(checkbox, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme.list_bg_hovered))
                    .on_click(move |_, _, cx| {
                        toggle.update(cx, |this, cx| this.set(key, Value::Bool(!on), cx))
                    })
            })
            .child(mark)
            .child(
                div()
                    .w(cell.cols(label_cols))
                    .flex_shrink_0()
                    .overflow_hidden()
                    .text_color(theme.text_primary)
                    .child(label),
            )
            .child(
                div()
                    .w(cell.cols(dots + 2))
                    .flex_shrink_0()
                    .text_color(theme.text_tertiary)
                    .child(SharedString::from(if dots > 0 {
                        format!(" {} ", ".".repeat(dots))
                    } else {
                        String::new()
                    })),
            )
            .child(control)
            .when(keymap, |d| {
                d.child(div().w(cell.cols(1)).flex_shrink_0()).child(
                    skin::button("settings-edit-keymap", "Edit", false, theme, cell).on_click(
                        |_, window, cx| window.dispatch_action(Box::new(EditKeymapFile), cx),
                    ),
                )
            })
            .into_any_element()
    }

    /// A row's first cells in the tui skin: `●` in `settings_modified` on a
    /// modified row, which turns into the reset button `↩` in
    /// `text_primary` while the row is under the pointer or the button has
    /// the focus (filled then, as a focused stop); a click or Enter resets.
    fn tui_mark(
        &mut self,
        item: &'static Item,
        modified: bool,
        cols: usize,
        cell: Cell,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let place = div().w(cell.cols(cols)).flex_shrink_0();
        if !modified {
            return place.into_any_element();
        }
        let key = item.key;
        let handle = self
            .reset_focus
            .entry(key)
            .or_insert_with(|| cx.focus_handle())
            .clone();
        self.page_stops.push(handle.clone());
        let shown = self.reset_shown(key);
        let focused = self.focused_reset == Some(key);
        let (click, press) = (cx.entity(), cx.entity());
        let mark = place
            .id(ElementId::Name(format!("settings-reset-{key}").into()))
            .on_hover(self.hover_reset(key, true, cx))
            .map(|d| {
                if shown {
                    d.text_color(theme.text_primary)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.list_bg_hovered))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            click.update(cx, |this, cx| this.reset(item, cx))
                        })
                        .tooltip(crate::tooltip::Tooltip::text(self.reset_tooltip(item, cx)))
                        .child("↩")
                } else {
                    d.text_color(theme.settings_modified).child("●")
                }
            });
        let mark = crate::focus_cycle::stop(mark, &handle, move |window, cx| {
            press.update(cx, |this, cx| this.reset_by_key(item, window, cx))
        });
        crate::focus_cycle::tui_fill(mark, focused, theme).into_any_element()
    }

    /// The open dropdown's rows as a box under its control (over it when
    /// the page has no room below and more above), the highlighted one
    /// filled; a long list (the fonts) shows `SETTINGS_OPTIONS_ROWS` rows
    /// round the highlight.
    #[allow(clippy::too_many_arguments)]
    fn render_tui_options(
        &self,
        item: &'static Item,
        cols: usize,
        room: (usize, usize),
        cell: Cell,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.entity();
        let close = entity.clone();
        let choices = self.choices(item, cx).unwrap_or_default();
        let shown = choices.len().min(SETTINGS_OPTIONS_ROWS);
        let at = self.highlight.unwrap_or(0);
        let first = (at + 1).saturating_sub(shown).min(choices.len() - shown);
        let rows = choices
            .iter()
            .enumerate()
            .skip(first)
            .take(shown)
            .map(|(ix, choice)| {
                let lit = self.highlight == Some(ix);
                let entity = entity.clone();
                let text = match choice {
                    Choice::Value { label, .. } => label.to_string(),
                    Choice::Separator => "─".repeat(cols.saturating_sub(2)),
                    Choice::EditProfiles => "Edit Terminal Profiles...".to_string(),
                };
                div()
                    .id(ElementId::NamedInteger("settings-option".into(), ix as u64))
                    .h(px(cell.h))
                    .flex_shrink_0()
                    .pl(cell.cols(1))
                    .whitespace_nowrap()
                    .text_color(if choice.selectable() {
                        theme.popup_text
                    } else {
                        theme.popup_border
                    })
                    .when(choice.selectable(), |d| {
                        d.cursor_pointer()
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                entity.update(cx, |this, cx| this.choose(item, ix, window, cx))
                            })
                            .map(|d| {
                                if lit {
                                    d.bg(theme.list_bg_focused)
                                        .text_color(theme.list_text_focused)
                                } else {
                                    d.hover(|s| s.bg(theme.list_bg_hovered))
                                }
                            })
                    })
                    .child(SharedString::from(fit(&text, cols.saturating_sub(4))))
            });
        let body = div().flex().flex_col().children(rows).into_any_element();
        let height = shown + 2;
        let (below, above) = room;
        let top = if height > below && above > below {
            -cell.rows(height)
        } else {
            px(cell.h)
        };
        deferred(
            div()
                .id("settings-dropdown")
                .occlude()
                .absolute()
                .top(top)
                .left_0()
                .on_mouse_down_out(move |_, _, cx| {
                    close.update(cx, |this, cx| {
                        this.dropdown = None;
                        cx.notify();
                    })
                })
                .child(skin::boxed(
                    cell,
                    cols,
                    height,
                    Vec::new(),
                    Vec::new(),
                    body,
                    theme.popup_bg,
                    theme.popup_border,
                    theme,
                    *m,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_reset_hands_the_focus_to_the_stop_after_the_button() {
        // search, list, [reset, field], [reset of a link row], check box
        let stops = [
            "search",
            "list",
            "reset-a",
            "field-a",
            "reset-link",
            "box-c",
        ];
        // A row with a control: its control.
        assert_eq!(after_stop(&stops, &"reset-a"), Some(&"field-a"));
        // A link row (no stop of its own): the next row's stop.
        assert_eq!(after_stop(&stops, &"reset-link"), Some(&"box-c"));
        // The last stop goes around to the first.
        assert_eq!(after_stop(&stops, &"box-c"), Some(&"search"));
        assert_eq!(after_stop(&stops, &"gone"), None);
        assert_eq!(after_stop(&["reset"], &"reset"), None);
    }

    #[test]
    fn settings_links_still_find_global_groups_from_the_workspace() {
        for title in ["Terminal", "Pack Index"] {
            let Some((scope, TreeRow::Group(s, g))) = Scope::Workspace.group(title) else {
                panic!("missing settings group {title}");
            };
            assert_eq!(scope, Scope::Global);
            assert_eq!(scope.sections()[s].groups[g].title, Some(title));
        }
    }

    fn matching_settings(input: &str) -> Vec<&'static str> {
        let query = SettingsQuery::new(input);
        let mut keys = Vec::new();
        for section in global_sections() {
            for group in section.groups {
                for item in group.items {
                    if query.matches(section.title, group.title, item) {
                        keys.push(item.key);
                    }
                }
            }
        }
        keys
    }

    #[test]
    fn select_default_profile_leaves_only_the_terminal_picker_in_settings() {
        let profile = crate::settings_schema::TERMINAL_PROFILE;
        assert_eq!(matching_settings(profile.label), [profile.key]);
    }

    #[test]
    fn search_accepts_setting_keys_and_the_word_cursor() {
        let smooth = ["editor.caretSmoothAnimation"];
        assert_eq!(matching_settings("smooth caret"), smooth);
        assert_eq!(matching_settings("smooth cursor"), smooth);
        assert_eq!(matching_settings("Cursor"), matching_settings("caret"));
        assert_eq!(matching_settings("editor.caretSmoothAnimation"), smooth);
        assert_eq!(
            matching_settings(r#"  "editor.caretsmoothanimation":  "#),
            smooth
        );
        assert_eq!(matching_settings("editor.caret").len(), 3);
        assert!(matching_settings("editor.cursorzz").is_empty());
    }

    #[test]
    fn a_search_finds_a_label_or_its_groups_or_sections_title() {
        let found = |query, section, title, label| {
            let item = Item {
                label,
                ..crate::settings_schema::TERMINAL_PROFILE
            };
            SettingsQuery::new(query).matches(section, title, &item)
        };
        assert!(found("", "General", None, "Anything"));
        assert!(found(
            "SAVE",
            "Editor",
            Some("Code"),
            "Reformat code on save"
        ));
        assert!(found("reformat", "Tools", Some("On reformat"), "Prettier"));
        assert!(found(
            "applic",
            "Application",
            Some("Window"),
            "Warn before quitting"
        ));
        assert!(!found("reformat", "Editor", Some("Font"), "Font size"));
        assert!(!found("reformat", "Editor", None, "Font size"));
    }

    /// The matched texts as Fleet showed them (lane C).
    fn runs(query: &str, text: &str) -> Option<Vec<&'static str>> {
        let text: &'static str = Box::leak(text.to_string().into_boxed_str());
        search_match(query, text).map(|r| r.into_iter().map(|r| &text[r]).collect())
    }

    #[test]
    fn the_search_takes_words_and_humps_in_order() {
        assert_eq!(runs("sh wh", "Show whitespace"), Some(vec!["Sh", "wh"]));
        assert_eq!(
            runs("sh wh", "Show key combinations when using shortcuts"),
            Some(vec!["Sh", "wh"])
        );
        assert!(runs("wh sh", "Show whitespace").is_none());
        assert_eq!(
            runs(
                "git",
                "Show Gradle / Maven project auto-import widget in the top-right corner"
            ),
            Some(vec!["G", "i", "t"])
        );
        assert_eq!(runs("tab", "Docker executable"), Some(vec!["tab"]));
        assert_eq!(runs("fontSize", "Font size"), Some(vec!["Font size"]));
        assert_eq!(runs("font size", "Font size"), Some(vec!["Font size"]));
        assert_eq!(runs("font", "Font"), Some(vec!["Font"]));
        assert!(runs("fontSize", "Font").is_none());
        assert!(runs("zzqx", "Font size").is_none());
        assert_eq!(runs("", "Font"), Some(vec![]));
        // A char inside a word only right after the one before it.
        assert!(runs("fs", "Refs").is_some());
        assert!(runs("fx", "Refs").is_none());
        assert!(runs("ot", "Font").is_none());
        // Inside a word, three together first.
        assert!(runs(
            "tab",
            "Automatically detect indentation based on file content"
        )
        .is_none());
        assert!(runs("tab", "Status Bar").is_none());
        assert!(runs("git", "Show coverage in the gutter").is_none());
        assert_eq!(runs("ont", "Font"), Some(vec!["ont"]));
    }

    #[test]
    fn opening_and_stepping_target_the_same_child_past_a_separator() {
        let rows = [
            Choice::plain(Value::from("a"), "A"),
            Choice::plain(Value::from("b"), "B"),
            Choice::plain(Value::from("c"), "C"),
            Choice::Separator,
            Choice::plain(Value::from("d"), "D"),
        ];
        let selected = initial_choice(&rows, &Value::from("d"));
        assert_eq!(selected, Some(4));
        assert_eq!(step_choice(&rows, Some(2), true), selected);
        assert_eq!(initial_choice(&rows, &Value::Null), Some(0));
    }

    #[test]
    fn the_highlight_skips_separators_and_stops_at_the_ends() {
        let v = |s: &str| Choice::plain(Value::String(s.into()), s.to_string());
        let rows = [v("zsh"), v("bash"), Choice::Separator, Choice::EditProfiles];
        assert_eq!(step_choice(&rows, Some(0), true), Some(1));
        assert_eq!(step_choice(&rows, Some(1), true), Some(3));
        assert_eq!(step_choice(&rows, Some(3), true), Some(3));
        assert_eq!(step_choice(&rows, Some(3), false), Some(1));
        assert_eq!(step_choice(&rows, Some(0), false), Some(0));
        assert_eq!(step_choice(&rows, None, true), Some(0));
        assert_eq!(step_choice(&[], None, true), None);
    }

    #[test]
    fn a_number_is_written_as_its_default_is() {
        let int = Value::from(4);
        let float: Value = serde_json::from_str("13.0").unwrap();
        assert_eq!(number_value("8", &int), Some(Value::from(8)));
        assert_eq!(number_value(" 8.0 ", &int), Some(Value::from(8)));
        assert_eq!(number_value("8.5", &int), None);
        assert_eq!(
            number_value("14", &float).map(|v| v.to_string()),
            Some("14.0".into())
        );
        assert_eq!(
            number_value("14.5", &float).map(|v| v.to_string()),
            Some("14.5".into())
        );
        assert_eq!(number_value("abc", &float), None);
        assert_eq!(number_value("", &float), None);
        assert_eq!(number_value("NaN", &float), None);
    }

    #[test]
    fn a_path_field_refuses_what_is_not_there() {
        let dir = std::env::temp_dir().join(format!("weep-settings-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("tool");
        std::fs::write(&tool, "").unwrap();
        let tool = tool.display().to_string();
        let path = [dir.clone()];
        let prettier = "prettier.specificBinary";
        let docker = "docker.executable.path";
        assert_eq!(path_error(prettier, "", &path), None);
        assert_eq!(path_error(prettier, &tool, &path), None);
        assert_eq!(
            path_error(prettier, "tool", &path),
            Some("Incorrect path for Workspace")
        );
        assert_eq!(
            path_error(prettier, &format!("{tool}-gone"), &path),
            Some("Incorrect path for Workspace")
        );
        assert_eq!(path_error(docker, "tool", &path), None);
        assert_eq!(path_error(docker, &tool, &path), None);
        assert_eq!(path_error(docker, "gone", &path), Some("Path is invalid"));
        assert_eq!(path_error("editor.fontFamily", "anything", &path), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn settings_links_use_the_laid_out_heading_and_stop_at_either_end() {
        let section = TreeRow::Section(2);
        let group = TreeRow::Group(2, 1);
        let mut anchors = HashMap::from([(section, 812.), (group, 1237.)]);
        assert_eq!(selection_top(&anchors, section, 16., 1300.), 812.);
        assert_eq!(selection_top(&anchors, group, 16., 1300.), 1221.);
        anchors.insert(group, 1900.);
        assert_eq!(selection_top(&anchors, group, 16., 1300.), 1300.);
        anchors.insert(group, 9.);
        assert_eq!(selection_top(&anchors, group, 16., 1300.), 0.);
    }

    #[test]
    fn the_selected_row_follows_the_page() {
        let starts = [
            (TreeRow::Section(0), 0.),
            (TreeRow::Group(0, 1), 120.),
            (TreeRow::Section(1), 300.),
        ];
        assert_eq!(row_at(&starts, 0.), Some(TreeRow::Section(0)));
        assert_eq!(row_at(&starts, 119.), Some(TreeRow::Section(0)));
        assert_eq!(row_at(&starts, 120.), Some(TreeRow::Group(0, 1)));
        assert_eq!(row_at(&starts, 900.), Some(TreeRow::Section(1)));
        // Above the first (a search hid the page's start): the first.
        assert_eq!(row_at(&starts[1..], 0.), Some(TreeRow::Group(0, 1)));
        assert_eq!(row_at(&[], 0.), None);
    }

    #[test]
    fn narrow_settings_put_controls_below_labels_without_losing_the_section_list() {
        for zoom in [0.8, 1., 1.2, 1.55, 2.] {
            let m = Metrics::at(zoom);
            let layout =
                |w: f32, h: f32| PageLayout::fit(gpui::size(px(w * zoom), px(h * zoom)), &m);
            let mut windows = m;
            windows.settings_list_min_column =
                m.settings_label_width + m.settings_content_gap + m.settings_page_min_width();
            let pane = PageLayout::fit(gpui::size(px(360. * zoom), px(555. * zoom)), &windows);
            assert!(pane.tree && pane.stacked && !pane.short);
            let narrow = layout(210., 191.);
            assert!(!narrow.tree && narrow.stacked && narrow.short);
            let full = layout(516., 410.);
            assert!(full.tree && !full.stacked && !full.short);
        }
    }

    #[test]
    fn the_list_shows_down_to_a_504_column() {
        assert!(list_fits(0., 6., 504.));
        assert!(list_fits(1200., 6., 504.));
        assert!(list_fits(516., 6., 504.));
        assert!(!list_fits(515., 6., 504.));
        assert!(!list_fits(400., 6., 504.));
    }

    #[test]
    fn closing_a_section_keeps_the_cursor_on_its_heading_until_reopened() {
        let font = TreeRow::Group(2, 1);
        let mut closed = HashSet::from([1]);
        assert_eq!(font.visible(&closed), font);
        closed.insert(2);
        assert_eq!(font.visible(&closed), TreeRow::Section(2));
        closed.remove(&2);
        assert_eq!(font.visible(&closed), font);
    }

    #[test]
    fn a_collapsed_section_opens_when_the_page_comes_into_it() {
        let group = TreeRow::Group(2, 1);
        // Open already: the row as it is.
        assert_eq!(entered(group, Some(1), false), (group, false));
        assert_eq!(entered(group, Some(2), false), (group, false));
        // Collapsed, the page coming from another section: opened.
        assert_eq!(entered(group, Some(1), true), (group, true));
        assert_eq!(entered(group, None, true), (group, true));
        // Collapsed while the page is in it: it stays, and is the row.
        assert_eq!(entered(group, Some(2), true), (TreeRow::Section(2), false));
    }

    #[test]
    fn the_page_end_is_read_down_the_view() {
        // A page 1000 long in a view of 400: the top until the last 400.
        assert_eq!(probe(0., 600., 400.), 0.);
        assert_eq!(probe(200., 600., 400.), 200.);
        assert_eq!(probe(400., 600., 400.), 600.);
        // At the end, the page's end: past every row's start.
        assert_eq!(probe(600., 600., 400.), 1000.);
        // A page scrolling less than a view: over all of its scroll.
        assert_eq!(probe(0., 100., 400.), 0.);
        assert_eq!(probe(100., 100., 400.), 500.);
        // Not laid out yet, or nothing to scroll.
        assert_eq!(probe(0., 0., 0.), 0.);
    }

    #[test]
    fn the_workspace_name_gives_way_to_the_field() {
        // " Global " and " Plugins" (16) and the name's padding (2).
        assert_eq!(tui_name_cols(120, 18), 20);
        // A 50-cell pane: 50 - 3 - 18 - 13 = 16 for the name.
        assert_eq!(tui_name_cols(50, 18), 16);
        assert_eq!(tui_name_cols(20, 18), 4);
    }
}
