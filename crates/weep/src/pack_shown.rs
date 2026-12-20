//! What a pack shows (`weep:pack@0.2.0`, `docs/plugins.md` step 5), between
//! the host's plain data (`weep_pack::shown`) and WEEP's own pieces, as
//! tested plain functions: which tools the `+` chooser offers (rule 4),
//! each tool's tab icon and each row's icon among WEEP's, a tool's tree as
//! the rows shown with what is folded, what Enter on a row does, the rows
//! typing finds, a toolbar button's icon, a settings page as the Settings
//! tool's rows, code vision entries and gutter marks as the rows they sit
//! on, a Goto group's items matching a query or shown before one.
//!
//! A pack never paints: every icon and colour here is one an existing tool
//! draws (the Problems tool's severities, the Tests tool's states, the file
//! tree's file and folder), so nothing new is measured.

// Without the host no pack shows anything: the logic is kept, tested, and unused.
#![cfg_attr(not(feature = "plugins"), allow(dead_code))]

use crate::pack_host::CodePack;
use crate::settings_schema::{Group, Item, Kind, Section};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Mutex;
use weep_pack::shown::{
    ButtonIcon, GotoGroup, Location, MarkKind, RowKind, Setting, SettingKind, ToolIcon, ToolRow,
};
use weep_pack::CodePart;

/// Whether `code`'s `part` shows in a workspace: the pack is on (it is
/// among the run's packs with code) and declares the part, and when its
/// rows add languages one of them is here (rule 4). A pack whose rows add
/// no language is not tied to one and shows wherever it is on.
pub fn shows(code: &CodePack, part: CodePart, has_language: impl Fn(&str) -> bool) -> bool {
    code.parts.contains(&part)
        && (code.languages.is_empty() || code.languages.iter().any(|l| has_language(l)))
}

/// The tab's icon (an `assets::icon` path): the icon of the WEEP tool it
/// names.
pub fn tool_icon(icon: ToolIcon) -> &'static str {
    match icon {
        ToolIcon::Rows => "expui/fileTypes/text",
        ToolIcon::Tree => "weep/hierarchy",
        ToolIcon::Build => "expui/toolwindows/build",
        ToolIcon::Run => "expui/run/run",
        ToolIcon::Debug => "expui/run/debug",
        ToolIcon::Tests => "weep/tests",
        ToolIcon::Problems => "expui/toolwindows/problems",
        ToolIcon::Todo => "expui/toolwindows/todo",
        ToolIcon::Search => "expui/toolwindows/find",
        ToolIcon::Folder => "expui/nodes/folder",
        ToolIcon::Database => "weep/database",
        ToolIcon::Terminal => "weep/terminal",
        ToolIcon::History => "expui/general/history",
        ToolIcon::Bookmark => "expui/gutter/bookmark",
        ToolIcon::Hierarchy => "weep/hierarchy",
        ToolIcon::Console => "weep/console",
        ToolIcon::Coverage => "weep/coverage",
        ToolIcon::Vcs => "expui/toolwindows/vcs",
    }
}

/// The tui skin's glyph for a tool's empty state: the empty states' own
/// glyphs (rule 3: only what the tui font has).
pub fn tool_glyph(icon: ToolIcon) -> &'static str {
    match icon {
        ToolIcon::Run | ToolIcon::Debug => "▶",
        ToolIcon::Tests | ToolIcon::Problems => "✓",
        ToolIcon::Todo => "□",
        ToolIcon::History => "◶",
        ToolIcon::Database => "◆",
        ToolIcon::Terminal | ToolIcon::Console => "▌",
        ToolIcon::Coverage => "▒",
        _ => "≡",
    }
}

/// A toolbar button's icon (an `assets::icon` path) and its tint when on:
/// the Tests and Debug tools' toolbar icons, the panels' general ones.
pub fn button_icon(icon: ButtonIcon) -> (&'static str, Tint) {
    match icon {
        ButtonIcon::Refresh => ("expui/general/refresh", Tint::Primary),
        ButtonIcon::Run => ("expui/run/run", Tint::Green),
        ButtonIcon::Rerun => ("expui/run/rerun", Tint::Primary),
        ButtonIcon::Stop => ("expui/run/stop", Tint::Red),
        ButtonIcon::Debug => ("expui/run/debug", Tint::Primary),
        ButtonIcon::Filter => ("expui/general/filter", Tint::Primary),
        ButtonIcon::Add => ("expui/general/add", Tint::Primary),
        ButtonIcon::Delete => ("expui/general/delete", Tint::Primary),
        ButtonIcon::Settings => ("expui/general/settings", Tint::Primary),
        ButtonIcon::Previous => ("weep/arrow-up", Tint::Primary),
        ButtonIcon::Next => ("weep/arrow-down", Tint::Primary),
    }
}

/// A toolbar button in the tui skin: its glyph where the mono font has
/// one (rule 3, the Tests tool's), else its word in brackets, as the TODO
/// tool's `[Refresh]`.
pub fn button_tui(icon: ButtonIcon) -> &'static str {
    match icon {
        ButtonIcon::Refresh => "[Refresh]",
        ButtonIcon::Run | ButtonIcon::Rerun => "[ ▶ ]",
        ButtonIcon::Stop => "[ ■ ]",
        ButtonIcon::Debug => "[ ● ]",
        ButtonIcon::Filter => "[Filter]",
        ButtonIcon::Add => "[ + ]",
        ButtonIcon::Delete => "[ × ]",
        ButtonIcon::Settings => "[ ⋯ ]",
        ButtonIcon::Previous => "[ ↑ ]",
        ButtonIcon::Next => "[ ↓ ]",
    }
}

/// A pack's gutter mark as one of WEEP's marks (`annotate::mark_look`
/// draws it).
pub fn mark_kind(kind: MarkKind) -> crate::annotations::MarkKind {
    match kind {
        MarkKind::Implemented => crate::annotations::MarkKind::Implemented,
        MarkKind::Implementing => crate::annotations::MarkKind::Implementing,
        MarkKind::Recursive => crate::annotations::MarkKind::Recursive,
    }
}

/// The colour a row's icon takes, by the theme's icon keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Red,
    Yellow,
    Blue,
    Green,
    Secondary,
    /// `icon.primary` (a toolbar button's).
    Primary,
}

/// A row's icon and its colour: the Problems tool's outlined severities,
/// the Tests tool's states, the file tree's folder; a file's by its name;
/// none for a plain row.
pub fn row_icon(kind: RowKind, file_name: Option<&str>) -> Option<(&'static str, Tint)> {
    Some(match kind {
        RowKind::Plain => return None,
        RowKind::Error => ("expui/status/errorOutline", Tint::Red),
        RowKind::Warning => ("expui/status/warningOutline", Tint::Yellow),
        RowKind::Info => ("expui/status/infoOutline", Tint::Blue),
        RowKind::Passed => ("weep/check", Tint::Green),
        RowKind::Failed => ("expui/general/close", Tint::Red),
        RowKind::Ignored => ("expui/general/hide", Tint::Secondary),
        RowKind::Running => ("expui/general/refresh", Tint::Blue),
        RowKind::Folder => ("expui/nodes/folder", Tint::Secondary),
        RowKind::File => (
            file_name.map_or(crate::assets::TEXT_FILE_ICON, crate::assets::file_icon),
            Tint::Secondary,
        ),
    })
}

/// The tui skin's glyph for a row: the Problems tool's and the Tests
/// tool's; a file's is the file tree's (`skin::file_glyph`), and a folder,
/// as the file tree's tui rows, has its chevron alone.
pub fn row_glyph(kind: RowKind) -> Option<(&'static str, Tint)> {
    Some(match kind {
        RowKind::Plain | RowKind::File | RowKind::Folder => return None,
        RowKind::Error => ("✗", Tint::Red),
        RowKind::Warning => ("▲", Tint::Yellow),
        RowKind::Info => ("●", Tint::Blue),
        RowKind::Passed => ("✓", Tint::Green),
        RowKind::Failed => ("×", Tint::Red),
        RowKind::Ignored => ("○", Tint::Secondary),
        RowKind::Running => ("●", Tint::Blue),
    })
}

/// A row as shown: its place in the tree, its depth, and its chevron
/// (`Some(open)` on a row with children).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// Child indices from the top.
    pub path: Vec<usize>,
    pub depth: usize,
    pub chevron: Option<bool>,
}

/// The rows of `rows` shown with `collapsed` (keys) closed, in tree order.
pub fn shown(rows: &[ToolRow], collapsed: &HashSet<String>) -> Vec<Shown> {
    fn walk(
        rows: &[ToolRow],
        collapsed: &HashSet<String>,
        prefix: &mut Vec<usize>,
        out: &mut Vec<Shown>,
    ) {
        for (ix, row) in rows.iter().enumerate() {
            prefix.push(ix);
            let open = !collapsed.contains(&row.key);
            out.push(Shown {
                path: prefix.clone(),
                depth: prefix.len() - 1,
                chevron: (!row.children.is_empty()).then_some(open),
            });
            if open {
                walk(&row.children, collapsed, prefix, out);
            }
            prefix.pop();
        }
    }
    let mut out = Vec::new();
    walk(rows, collapsed, &mut Vec::new(), &mut out);
    out
}

/// The row at `path`.
pub fn row_at<'a>(rows: &'a [ToolRow], path: &[usize]) -> Option<&'a ToolRow> {
    let (first, rest) = path.split_first()?;
    let row = rows.get(*first)?;
    if rest.is_empty() {
        Some(row)
    } else {
        row_at(&row.children, rest)
    }
}

/// The shown rows (`rows` as [`shown`] gave them) whose text typing
/// `query` finds under Goto's matcher, as the file tree's search: each
/// with its index among the shown rows and the matched chars; none for an
/// empty query.
pub fn find(tree: &[ToolRow], rows: &[Shown], query: &str) -> Vec<(usize, Vec<usize>)> {
    if query.is_empty() {
        return Vec::new();
    }
    rows.iter()
        .enumerate()
        .filter_map(|(ix, s)| {
            let row = row_at(tree, &s.path)?;
            weep_search::fuzzy::fuzzy_match(query, &row.text).map(|m| (ix, m.positions))
        })
        .collect()
}

/// The match after (`forward`) or before the row `from` among the
/// matching rows (in row order); none past either end.
pub fn step_match(matches: &[usize], from: usize, forward: bool) -> Option<usize> {
    if forward {
        matches.iter().copied().find(|&m| m > from)
    } else {
        matches.iter().copied().rev().find(|&m| m < from)
    }
}

/// What Enter or a double click on a row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Run the pack's action (`<pack>:<action>`), the row's key chosen.
    Run(String, String),
    Open(Location),
    /// Open or close the row's children.
    Toggle,
    Nothing,
}

/// Its action first, then its location, then its children.
pub fn activation(row: &ToolRow) -> Activation {
    if let Some(action) = &row.action {
        return Activation::Run(action.clone(), row.key.clone());
    }
    if let Some(at) = &row.location {
        return Activation::Open(at.clone());
    }
    if row.children.is_empty() {
        Activation::Nothing
    } else {
        Activation::Toggle
    }
}

/// One row of the Settings tool, as owned data before it is kept for the
/// run (`settings_schema`'s rows are `'static`).
#[derive(Clone, Debug, PartialEq)]
pub struct SettingRow {
    pub label: String,
    /// `<pack-id>.<key>`.
    pub key: String,
    pub kind: RowControl,
    /// The default as a JSON literal.
    pub default: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowControl {
    Checkbox,
    Text,
    Number,
    /// (JSON value, label) pairs.
    Dropdown(Vec<(String, String)>),
    /// A list or a map: "Edit in settings.json", as Fleet's own list rows
    /// (`files.exclude`, `terminal.profiles`).
    Link,
}

/// A pack's page as the Settings tool's rows: a boolean a checkbox with
/// its description under it, a string a text field, a choice a dropdown
/// of its values, a number a number field, a list or a map Fleet's link
/// to settings.json (Fleet has no form for a list's items or a map's
/// pairs: its own list keys are each that link); each key
/// `<pack-id>.<key>`.
pub fn setting_rows(id: &str, page: &[Setting]) -> Vec<SettingRow> {
    page.iter()
        .map(|s| SettingRow {
            label: s.title.clone(),
            key: format!("{id}.{}", s.key),
            kind: match &s.kind {
                SettingKind::Bool => RowControl::Checkbox,
                SettingKind::Text => RowControl::Text,
                SettingKind::Number { .. } => RowControl::Number,
                SettingKind::List(_) | SettingKind::Map(_) => RowControl::Link,
                SettingKind::Choice(values) => RowControl::Dropdown(
                    values
                        .iter()
                        .map(|v| (Value::String(v.clone()).to_string(), v.clone()))
                        .collect(),
                ),
            },
            default: s.default.to_string(),
            description: s.description.clone(),
        })
        .collect()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// The Settings tool's section for a pack: titled with its name, one
/// untitled group of its rows. Kept for the run (made once per pack).
pub fn section(name: &str, rows: Vec<SettingRow>) -> Section {
    let items: Vec<Item> = rows
        .into_iter()
        .map(|r| {
            let kind = match r.kind {
                RowControl::Checkbox => Kind::Checkbox,
                RowControl::Text => Kind::Text,
                RowControl::Number => Kind::Number,
                RowControl::Link => Kind::Link,
                RowControl::Dropdown(options) => Kind::Dropdown(Box::leak(
                    options
                        .into_iter()
                        .map(|(json, label)| (leak(json), leak(label)))
                        .collect::<Vec<_>>()
                        .into_boxed_slice(),
                )),
            };
            let mut item = crate::settings_schema::item(leak(r.label), leak(r.key), kind, "null");
            item.default = leak(r.default);
            item.description = r.description.map(leak);
            // A choice's label sits as a dropdown's does on Fleet's pages.
            item.centred = false;
            item
        })
        .collect();
    Section {
        title: leak(name.to_string()),
        groups: Box::leak(Box::new([Group {
            title: None,
            items: Box::leak(items.into_boxed_slice()),
        }])),
    }
}

/// The run's packs' pages: each pack's section, its page for the values
/// its calls read; made once a run per pack (the page is asked when the
/// pack starts).
static PAGES: Mutex<Vec<(String, Vec<Setting>, Section)>> = Mutex::new(Vec::new());

/// Keeps `id`'s page, once; whether it was new.
pub fn keep_page(id: &str, name: &str, page: Vec<Setting>) -> bool {
    let mut pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    if pages.iter().any(|(p, _, _)| p == id) {
        return false;
    }
    let section = section(name, setting_rows(id, &page));
    pages.push((id.to_string(), page, section));
    true
}

/// `id`'s page forgotten: its pack went while WEEP runs (`pack_live.rs`);
/// a new version's page is asked for when it starts.
pub fn forget_page(id: &str) {
    let mut pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    pages.retain(|(p, _, _)| p != id);
}

/// `id`'s page, if it was kept.
pub fn page(id: &str) -> Option<Vec<Setting>> {
    let pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    pages
        .iter()
        .find(|(p, _, _)| p == id)
        .map(|(_, page, _)| page.clone())
}

/// The default of a pack's setting by its full key (`<pack-id>.<key>`),
/// for "Edit in settings.json" to write into a workspace's file.
pub fn default_of(full: &str) -> Option<Value> {
    let pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    pages.iter().find_map(|(id, page, _)| {
        let key = full.strip_prefix(id.as_str())?.strip_prefix('.')?;
        page.iter()
            .find(|s| s.key == key)
            .map(|s| s.default.clone())
    })
}

/// The sections of the pages kept so far, in the order they came.
pub fn sections() -> Vec<Section> {
    let pages = PAGES.lock().unwrap_or_else(|e| e.into_inner());
    pages.iter().map(|(_, _, s)| *s).collect()
}

/// How many distinct texts [`kept`] keeps for the run.
const MAX_KEPT: usize = 4096;

/// A pack's word for a piece that keeps `&'static str` (the empty tool's
/// title, text and button): kept once per distinct text for the run, as
/// `cargo_tool::fixed` keeps a build tool's. Past [`MAX_KEPT`] texts a new
/// one is not kept and shows as nothing, so a pack that words its empty
/// state anew on every answer cannot grow the process.
pub fn kept(text: &str) -> &'static str {
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashSet::new);
    if let Some(text) = kept.get(text) {
        return text;
    }
    if kept.len() >= MAX_KEPT {
        return "";
    }
    let text: &'static str = Box::leak(text.to_string().into_boxed_str());
    kept.insert(text);
    text
}

/// The pack tools of the run, by index: `Tool::Pack(ix)` names the tool
/// `(pack, tool)` in every workspace. Only grows, at most a few per pack.
static TOOLS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// The index of `pack`'s tool `tool`, given on first ask.
pub fn tool_index(pack: &str, tool: &str) -> u16 {
    let mut tools = TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    match tools.iter().position(|(p, t)| p == pack && t == tool) {
        Some(ix) => ix as u16,
        None => {
            tools.push((pack.to_string(), tool.to_string()));
            (tools.len() - 1) as u16
        }
    }
}

/// The `(pack, tool)` of an index.
pub fn tool_at(ix: u16) -> Option<(String, String)> {
    TOOLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(ix as usize)
        .cloned()
}

/// Code vision entries as the rows (from 0) they sit on, in a text of
/// `lines` lines: a line past the end is dropped, entries of a row kept in
/// order.
pub fn vision_rows(
    entries: &[weep_pack::shown::VisionEntry],
    lines: usize,
) -> Vec<(usize, &weep_pack::shown::VisionEntry)> {
    let mut out: Vec<(usize, &weep_pack::shown::VisionEntry)> = entries
        .iter()
        .filter(|e| (e.line as usize) <= lines && e.line >= 1)
        .map(|e| (e.line as usize - 1, e))
        .collect();
    out.sort_by_key(|(row, _)| *row);
    out
}

/// Gutter marks as the rows (from 0) they sit on, in a text of `lines`
/// lines: a line past the end is dropped.
pub fn mark_rows(
    marks: &[weep_pack::shown::Mark],
    lines: usize,
) -> Vec<(usize, &weep_pack::shown::Mark)> {
    marks
        .iter()
        .filter(|m| (m.line as usize) <= lines && m.line >= 1)
        .map(|m| (m.line as usize - 1, m))
        .collect()
}

/// The items of a group Goto shows before a query is typed: its first
/// [`weep_pack::shown::GOTO_BEFORE_QUERY`], in its order, when it asks.
pub fn goto_before_query(group: &GotoGroup) -> std::ops::Range<usize> {
    if group.before_query {
        0..group.items.len().min(weep_pack::shown::GOTO_BEFORE_QUERY)
    } else {
        0..0
    }
}

/// The items of a pack's Goto group the query matches, best first, at most
/// `limit`: by their text, else by their secondary text, as the snapshots'
/// group matches (`weep_search::everywhere::name_or_detail`). Each with its
/// match (for the highlight) and its index in the group.
pub fn goto_matches(
    group: &GotoGroup,
    q: &str,
    limit: usize,
) -> Vec<(usize, weep_search::fuzzy::FuzzyMatch)> {
    let rows: Vec<(i32, (usize, weep_search::fuzzy::FuzzyMatch))> = group
        .items
        .iter()
        .enumerate()
        .filter_map(|(ix, item)| {
            let detail = item.secondary.as_deref().unwrap_or("");
            let (m, _) = weep_search::everywhere::name_or_detail(q, &item.text, detail)?;
            Some((m.score, (ix, m)))
        })
        .collect();
    weep_search::everywhere::best(rows, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use weep_pack::shown::{GotoItem, VisionEntry};

    fn row(key: &str, children: Vec<ToolRow>) -> ToolRow {
        ToolRow {
            key: key.into(),
            text: key.into(),
            secondary: None,
            kind: RowKind::Plain,
            location: None,
            action: None,
            children,
        }
    }

    fn code(languages: &[&str], parts: &[CodePart]) -> CodePack {
        CodePack {
            id: "p".into(),
            name: "P".into(),
            component: PathBuf::from("/p/pack.wasm"),
            capabilities: Default::default(),
            parts: parts.to_vec(),
            data_dir: None,
            languages: languages.iter().map(|l| l.to_string()).collect(),
            build_tools: Vec::new(),
            rows: Default::default(),
        }
    }

    /// Rule 4: a pack's tool waits for a file of its languages; a pack of
    /// no language shows wherever it is on; a part it lacks never.
    #[test]
    fn what_shows_when() {
        let none = |_: &str| false;
        let tap = |l: &str| l == "tap";
        assert!(shows(&code(&[], &[CodePart::Tool]), CodePart::Tool, none));
        assert!(!shows(
            &code(&["tap"], &[CodePart::Tool]),
            CodePart::Tool,
            none
        ));
        assert!(shows(
            &code(&["tap"], &[CodePart::Tool]),
            CodePart::Tool,
            tap
        ));
        assert!(!shows(
            &code(&[], &[CodePart::Actions]),
            CodePart::Tool,
            tap
        ));
        assert!(shows(
            &code(&["x", "tap"], &[CodePart::Status]),
            CodePart::Status,
            tap
        ));
    }

    #[test]
    fn a_model_as_the_rows_shown() {
        let rows = vec![
            row(
                "a",
                vec![row("a/1", vec![row("a/1/x", vec![])]), row("a/2", vec![])],
            ),
            row("b", vec![]),
        ];
        let all = shown(&rows, &HashSet::new());
        let paths: Vec<(Vec<usize>, usize, Option<bool>)> = all
            .iter()
            .map(|s| (s.path.clone(), s.depth, s.chevron))
            .collect();
        assert_eq!(
            paths,
            [
                (vec![0], 0, Some(true)),
                (vec![0, 0], 1, Some(true)),
                (vec![0, 0, 0], 2, None),
                (vec![0, 1], 1, None),
                (vec![1], 0, None),
            ]
        );
        let closed: HashSet<String> = ["a/1".to_string()].into();
        let some = shown(&rows, &closed);
        assert_eq!(some.len(), 4);
        assert_eq!(some[1].chevron, Some(false));
        assert_eq!(row_at(&rows, &[0, 0, 0]).unwrap().key, "a/1/x");
        assert!(row_at(&rows, &[3]).is_none());
    }

    #[test]
    fn enter_runs_then_opens_then_folds() {
        let mut r = row("k", vec![row("c", vec![])]);
        assert_eq!(activation(&r), Activation::Toggle);
        r.location = Some(Location {
            path: "/w/a".into(),
            line: 2,
            column: 1,
        });
        assert!(matches!(activation(&r), Activation::Open(_)));
        r.action = Some("p:go".into());
        assert_eq!(activation(&r), Activation::Run("p:go".into(), "k".into()));
        assert_eq!(activation(&row("leaf", vec![])), Activation::Nothing);
    }

    #[test]
    fn icons_are_weeps_own() {
        assert_eq!(tool_icon(ToolIcon::Tests), "weep/tests");
        assert_eq!(
            row_icon(RowKind::Error, None),
            Some(("expui/status/errorOutline", Tint::Red))
        );
        assert_eq!(row_icon(RowKind::Plain, None), None);
        assert_eq!(
            row_icon(RowKind::File, Some("main.rs")).map(|i| i.0),
            Some("expui/language/rust")
        );
        assert_eq!(row_glyph(RowKind::Passed), Some(("✓", Tint::Green)));
        assert_eq!(row_glyph(RowKind::Folder), None, "its chevron says it");
    }

    #[test]
    fn a_page_as_settings_rows() {
        let page = weep_pack::shown::parse_schema(
            r#"{"properties": {
                "on": {"type": "boolean", "title": "On", "description": "Turns it on", "default": true},
                "mode": {"type": "string", "title": "Mode", "enum": ["a", "b"], "default": "b"},
                "n": {"type": "number", "title": "N", "default": 2.5},
                "globs": {"type": "array", "title": "Globs", "items": {"type": "string"}, "default": ["*.md"]}
            }}"#,
        )
        .unwrap();
        let rows = setting_rows("sample", &page);
        assert_eq!(rows[0].key, "sample.on");
        assert_eq!(rows[0].kind, RowControl::Checkbox);
        assert_eq!(rows[0].default, "true");
        assert_eq!(rows[0].description.as_deref(), Some("Turns it on"));
        assert_eq!(
            rows[1].kind,
            RowControl::Dropdown(vec![
                ("\"a\"".into(), "a".into()),
                ("\"b\"".into(), "b".into())
            ])
        );
        assert_eq!(rows[1].default, "\"b\"");
        assert_eq!(rows[2].kind, RowControl::Number);
        assert_eq!(rows[3].kind, RowControl::Link, "Fleet's list rows' form");
        assert_eq!(rows[3].default, "[\"*.md\"]");
        let s = section("Sample", rows);
        assert_eq!(s.title, "Sample");
        assert_eq!(s.groups[0].items[1].key, "sample.mode");
        assert_eq!(s.groups[0].items[1].default, "\"b\"");
        assert_eq!(s.groups[0].items[3].kind, Kind::Link);
        keep_page("pagetest", "Page Test", page);
        assert_eq!(
            default_of("pagetest.globs"),
            Some(serde_json::json!(["*.md"]))
        );
        assert_eq!(default_of("pagetest.nope"), None);
        assert_eq!(default_of("pagetes.globs"), None);
    }

    #[test]
    fn tools_keep_their_index() {
        let a = tool_index("pack-a", "t");
        let b = tool_index("pack-b", "t");
        assert_ne!(a, b);
        assert_eq!(tool_index("pack-a", "t"), a);
        assert_eq!(tool_at(b), Some(("pack-b".into(), "t".into())));
    }

    #[test]
    fn vision_and_goto() {
        let e = |line| VisionEntry {
            key: String::new(),
            line,
            label: "x".into(),
            action: None,
        };
        let entries = [e(3), e(1), e(9)];
        let rows: Vec<usize> = vision_rows(&entries, 4).iter().map(|(r, _)| *r).collect();
        assert_eq!(rows, [0, 2]);
        let item = |text: &str, secondary: Option<&str>| GotoItem {
            key: text.into(),
            text: text.into(),
            secondary: secondary.map(Into::into),
            location: None,
            action: Some("p:a".into()),
        };
        let mut group = GotoGroup {
            before_query: false,
            title: "G".into(),
            items: vec![
                item("alpha", None),
                item("beta", Some("alpha's friend")),
                item("gamma", None),
            ],
        };
        let found: Vec<usize> = goto_matches(&group, "alpha", 10)
            .into_iter()
            .map(|(ix, _)| ix)
            .collect();
        assert_eq!(found, [0, 1]);
        assert_eq!(goto_matches(&group, "alpha", 1).len(), 1);
        assert_eq!(goto_before_query(&group), 0..0, "not asked for");
        group.before_query = true;
        assert_eq!(goto_before_query(&group), 0..3);
        group.items = (0..9).map(|i| item(&i.to_string(), None)).collect();
        assert_eq!(goto_before_query(&group), 0..5);
    }

    #[test]
    fn typing_finds_shown_rows() {
        let mut rows = vec![
            row("alpha", vec![row("beta", vec![]), row("alps", vec![])]),
            row("gamma", vec![]),
        ];
        rows[0].text = "alpha".into();
        let all = shown(&rows, &HashSet::new());
        let found: Vec<usize> = find(&rows, &all, "al")
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(found, [0, 2]);
        assert_eq!(find(&rows, &all, "al")[1].1, [0, 1]);
        assert!(find(&rows, &all, "").is_empty());
        // A folded row's children are not found: they are not shown.
        let closed: HashSet<String> = ["alpha".to_string()].into();
        let some = shown(&rows, &closed);
        assert_eq!(find(&rows, &some, "al").len(), 1);
        assert_eq!(step_match(&[0, 2], 0, true), Some(2));
        assert_eq!(step_match(&[0, 2], 2, true), None);
        assert_eq!(step_match(&[0, 2], 2, false), Some(0));
    }

    #[test]
    fn buttons_and_marks_are_weeps_own() {
        assert_eq!(
            button_icon(ButtonIcon::Refresh),
            ("expui/general/refresh", Tint::Primary)
        );
        assert_eq!(button_icon(ButtonIcon::Stop).1, Tint::Red);
        assert_eq!(button_tui(ButtonIcon::Refresh), "[Refresh]");
        assert_eq!(button_tui(ButtonIcon::Next), "[ ↓ ]");
        assert_eq!(
            mark_kind(MarkKind::Recursive),
            crate::annotations::MarkKind::Recursive
        );
        let m = |line| weep_pack::shown::Mark {
            key: String::new(),
            line,
            kind: MarkKind::Implemented,
            tooltip: String::new(),
            action: None,
        };
        let marks = [m(2), m(0), m(7)];
        let rows: Vec<usize> = mark_rows(&marks, 5).iter().map(|(r, _)| *r).collect();
        assert_eq!(rows, [1]);
    }
}
