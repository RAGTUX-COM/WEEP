//! The packages of a .NET project or solution that are vulnerable,
//! deprecated or outdated, as a list (the C# and F# pack's rung 6,
//! `docs/csharp.md`; WEEP's own tool "NuGet Packages", Fleet having none).
//! The library is `weep_run::dotnet::packages`; the workspace runs the
//! three checks and hands their rows here (`workspace/dotnet_tools.rs`).
//!
//! The view needs a project or solution file alone ([`PackagesTool::set_target`]),
//! so it can hang beside the .NET build tool's tree when the C# and F#
//! pack's rung 5 joins: a project or solution node's "Check Packages".
//!
//! - Before a check, while `weep.nuget.registryLookups` is off, while one
//!   runs and when one found nothing: Fleet's empty tool, its button the
//!   next step (Check Packages, Edit Settings File).
//! - Rows, worst first (`weep_run::dotnet::packages::rows`): a mark in the
//!   problem's colour (an error's for a high or critical vulnerability, a
//!   warning's for the rest and for a deprecated package, the secondary
//!   text's for an outdated one), the package and its version, its project
//!   at the right; under it what was found. A click opens the reference's
//!   line in the project file (or `Directory.Packages.props`).
//! - Over the rows: the target, the problems the command said (a project
//!   not restored) and Check Packages again.
//!
//! The tui skin: the same rows as `● Id 1.2.3 … Project` and their second
//! line, the header as a row with `[ Check Packages ]`.

use crate::empty_state::{EmptyButton, EmptyState};
use crate::git_tool::tui_list;
use crate::rust_tools::ToolShell;
use crate::skin::{self, Cell, RowScroll, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, EventEmitter, FocusHandle, Focusable,
    Hsla, Render, ScrollHandle, SharedString, Window,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use weep_run::dotnet::packages::{severity_rank, Problem, Row};

/// What the tool asks of the workspace.
#[derive(Clone, Debug)]
pub enum PackagesEvent {
    /// Run the three checks of the target.
    Check,
    /// Open a row's reference.
    Open(PathBuf, String),
    /// Open the user's settings file (to turn the lookups on).
    EditSettings,
}

/// Where the tool stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    Idle,
    /// `weep.nuget.registryLookups` is off: nothing is asked.
    Off,
    /// The target's package sources are not nuget.org alone (the package
    /// help's rule): nothing is asked (the workspace says why).
    Refused,
    /// The checks run; how many have ended.
    Running(usize),
    Done,
}

pub struct PackagesTool {
    shell: ToolShell,
    root: PathBuf,
    target: Option<PathBuf>,
    state: State,
    rows: Vec<Row>,
    problems: Vec<Problem>,
    selected: usize,
    scroll: ScrollHandle,
    tui_scroll: RowScroll,
}

impl EventEmitter<PackagesEvent> for PackagesTool {}

impl Focusable for PackagesTool {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.shell.focus_handle()
    }
}

/// The empty tool's words (estimates, WEEP's own).
fn empty(state: &State, cx: &mut Context<PackagesTool>) -> EmptyState {
    let this = cx.weak_entity();
    let check = move |label: &'static str| {
        let this = this.clone();
        Some(EmptyButton {
            id: "packages-check",
            label,
            chord: None,
            on_click: Rc::new(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(PackagesEvent::Check));
            }),
        })
    };
    match state {
        State::Off => {
            let this = cx.weak_entity();
            EmptyState {
                icon: "expui/nodes/package",
                glyph: "□",
                title: "Package lookups are off",
                description: "Checking packages asks nuget.org. Turn on weep.nuget.registryLookups in your own settings to allow it",
                button: Some(EmptyButton {
                    id: "packages-settings",
                    label: "Edit Settings File",
                    chord: None,
                    on_click: Rc::new(move |_, cx| {
                        let _ = this.update(cx, |_, cx| cx.emit(PackagesEvent::EditSettings));
                    }),
                }),
            }
        }
        State::Refused => EmptyState {
            icon: "expui/nodes/package",
            glyph: "□",
            title: "Another package source",
            description: "WEEP asks nuget.org alone, and dotnet list package would ask every source this project's NuGet.Config names. Run it in a terminal to check against them",
            button: check("Check Again"),
        },
        State::Running(_) => EmptyState {
            icon: "expui/nodes/package",
            glyph: "□",
            title: "Checking packages…",
            description: "dotnet list package asks the package sources for vulnerabilities, deprecations and newer versions",
            button: None,
        },
        State::Done => EmptyState {
            icon: "expui/nodes/package",
            glyph: "□",
            title: "Nothing found",
            description: "No package is vulnerable, deprecated or outdated, by what the package sources say now",
            button: check("Check Again"),
        },
        State::Idle => EmptyState {
            icon: "expui/nodes/package",
            glyph: "□",
            title: "Packages not checked",
            description: "Checks the packages of the solution or project for known vulnerabilities, deprecation and newer versions, asking the package sources",
            button: check("Check Packages"),
        },
    }
}

/// A row's mark colour: a high or critical vulnerability an error's, any
/// other vulnerability and a deprecation a warning's, an outdated package
/// the secondary text's.
fn mark_color(row: &Row, theme: &Theme) -> Hsla {
    let worst = row
        .vulnerabilities
        .iter()
        .map(|(s, _)| severity_rank(s))
        .max();
    match worst {
        Some(r) if r >= 3 => theme.problem_error_mark,
        Some(_) => theme.problem_warning_mark,
        None if row.deprecated.is_some() => theme.problem_warning_mark,
        None => theme.text_secondary,
    }
}

/// What a row's second line says (estimates).
pub fn found_words(row: &Row) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (severity, advisory) in &row.vulnerabilities {
        let id = advisory.rsplit('/').next().unwrap_or(advisory);
        parts.push(format!("{severity}: {id}"));
    }
    if let Some((reasons, alternative)) = &row.deprecated {
        let mut text = "Deprecated".to_string();
        if !reasons.is_empty() {
            text.push_str(&format!(" ({})", reasons.join(", ")));
        }
        if let Some(alt) = alternative {
            text.push_str(&format!(", use {alt}"));
        }
        parts.push(text);
    }
    if let Some(latest) = &row.latest {
        if latest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            parts.push(format!("{latest} available"));
        } else {
            parts.push(latest.clone());
        }
    }
    if row.transitive {
        parts.push("transitive".into());
    }
    parts.join(" · ")
}

impl PackagesTool {
    pub fn new(root: PathBuf, cx: &mut Context<Self>) -> Self {
        PackagesTool {
            shell: ToolShell::new(cx),
            root,
            target: None,
            state: State::Idle,
            rows: Vec::new(),
            problems: Vec::new(),
            selected: 0,
            scroll: ScrollHandle::new(),
            tui_scroll: RowScroll::default(),
        }
    }

    pub fn shell(&self) -> &ToolShell {
        &self.shell
    }

    pub fn target(&self) -> Option<&Path> {
        self.target.as_deref()
    }

    /// The project or solution file checked; a new one forgets the last
    /// check's rows.
    pub fn set_target(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        if self.target.as_deref() != Some(target.as_path()) {
            self.rows.clear();
            self.problems.clear();
            self.state = State::Idle;
        }
        self.target = Some(target);
        cx.notify();
    }

    pub fn set_off(&mut self, cx: &mut Context<Self>) {
        self.state = State::Off;
        cx.notify();
    }

    pub fn set_refused(&mut self, cx: &mut Context<Self>) {
        self.state = State::Refused;
        cx.notify();
    }

    pub fn running(&self) -> bool {
        matches!(self.state, State::Running(_))
    }

    pub fn set_running(&mut self, done: usize, cx: &mut Context<Self>) {
        self.state = State::Running(done);
        cx.notify();
    }

    pub fn set_found(&mut self, rows: Vec<Row>, problems: Vec<Problem>, cx: &mut Context<Self>) {
        self.rows = rows;
        self.problems = problems;
        self.state = State::Done;
        self.selected = 0;
        cx.notify();
    }

    fn open(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        if let Some(row) = self.rows.get(ix) {
            cx.emit(PackagesEvent::Open(row.project.clone(), row.id.clone()));
        }
        cx.notify();
    }

    fn project_name(&self, path: &Path) -> String {
        path.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    }

    /// The header's words: the target, relative to the workspace.
    fn header(&self) -> String {
        match &self.target {
            Some(t) => weep_run::dotnet::relative(t, &self.root),
            None => String::new(),
        }
    }

    /// The problems' lines (a project not restored).
    fn notes(&self) -> Vec<(String, bool)> {
        self.problems
            .iter()
            .map(|p| (p.text.clone(), p.error))
            .collect()
    }
}

impl crate::list::ListKeys for PackagesTool {
    fn list_page(&self, _: &Window, cx: &App) -> usize {
        crate::list::scroll_page(&self.scroll, cx)
    }
    fn list_len(&mut self, _: &mut Context<Self>) -> usize {
        self.rows.len()
    }
    fn list_cursor(&mut self, _: &mut Context<Self>) -> Option<usize> {
        Some(self.selected)
    }
    fn list_set_cursor(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = ix;
        self.scroll.scroll_to_item(ix + 1);
        cx.notify();
    }
    fn list_confirm(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let ix = self.selected;
        self.open(ix, cx);
    }
    fn list_context_menu(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

impl Render for PackagesTool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = crate::list::keys(self.shell.list_root("PackagesTool", cx), cx);
        if self.rows.is_empty() || self.state != State::Done {
            let state = empty(&self.state, cx);
            return self
                .shell
                .empty_actions(root, state, Vec::new(), window, cx);
        }
        self.selected = self.selected.min(self.rows.len() - 1);
        let body = if Skin::current(cx) == Skin::Tui {
            self.render_tui(window, cx)
        } else {
            self.render_fleet(window, cx)
        };
        root.child(body)
    }
}

impl PackagesTool {
    fn render_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        let selected = self.selected;
        let check = entity.clone();
        // The header: the target, the Check button at its right.
        let header = div()
            .h(px(m.git_commit_row))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(px(m.git_commit_text_x))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_color(theme.text_secondary)
                    .child(SharedString::from(self.header())),
            )
            .child(
                crate::dialog::button(
                    "packages-check-again",
                    "Check Packages".into(),
                    crate::dialog::ButtonKind::Secondary,
                    false,
                    &theme,
                    &m,
                )
                .flex_shrink_0()
                .on_click(move |_, _, cx| {
                    check.update(cx, |_, cx| cx.emit(PackagesEvent::Check));
                }),
            );
        let notes: Vec<AnyElement> = self
            .notes()
            .into_iter()
            .map(|(text, error)| {
                div()
                    .px(px(m.git_commit_text_x))
                    .py(px(2.))
                    .text_color(if error {
                        theme.text_dangerous
                    } else {
                        theme.text_secondary
                    })
                    .child(SharedString::from(text))
                    .into_any_element()
            })
            .collect();
        let rows: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(ix, row)| {
                let is_selected = ix == selected;
                let click = entity.clone();
                let version = row.version.clone().unwrap_or_default();
                div()
                    .id(ElementId::NamedInteger("package".into(), ix as u64))
                    .h(px(m.git_commit_row))
                    .flex_shrink_0()
                    .relative()
                    .pl(px(m.git_commit_text_x))
                    .pr(px(m.debug_row_pad))
                    .flex()
                    .items_center()
                    .rounded(px(m.tree_row_radius))
                    .cursor_pointer()
                    .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                    .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                    .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .on_click(move |_, _, cx| click.update(cx, |this, cx| this.open(ix, cx)))
                    .when(is_selected, |d| d.child(anchor.child()))
                    .child(
                        div()
                            .absolute()
                            .left(px(m.git_commit_dot_x))
                            .top(px((m.git_commit_row - m.git_commit_dot) / 2.))
                            .size(px(m.git_commit_dot))
                            .rounded_full()
                            .bg(mark_color(row, &theme)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .h(px(m.git_commit_line))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .gap(px(m.git_commit_dot))
                                    .child(
                                        div()
                                            .text_color(theme.text_primary)
                                            .child(SharedString::from(row.id.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme.text_secondary)
                                            .child(SharedString::from(version)),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(m.git_commit_line))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_color(theme.text_secondary)
                                    .child(SharedString::from(found_words(row))),
                            ),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .pl(px(m.debug_row_pad))
                            .text_color(theme.text_tertiary)
                            .child(SharedString::from(self.project_name(&row.project))),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .id("packages")
            .size_full()
            .pt(px(m.git_field_top))
            .px(px(m.panel_pad_x))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .map(|d| theme.ui_text(d))
            .child(header)
            .children(notes)
            .children(rows)
            .child(crate::scrollbar::top_fade(&self.scroll, &theme, &m))
            .into_any_element()
    }

    fn render_tui(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.global::<Theme>().clone();
        let cell = Cell::current(cx);
        let (cols, rows) = self.shell.tui_grid();
        let focused = self.shell.focus_handle().is_focused(window);
        let entity = cx.entity();
        let anchor = self.shell.anchor.clone();
        let selected = self.selected;
        // Each package two rows; the header and the notes before them.
        enum Line {
            Header,
            Note(String, bool),
            First(usize),
            Second(usize),
        }
        let mut lines: Vec<Line> = vec![Line::Header];
        lines.extend(self.notes().into_iter().map(|(t, e)| Line::Note(t, e)));
        for ix in 0..self.rows.len() {
            lines.push(Line::First(ix));
            lines.push(Line::Second(ix));
        }
        let total = lines.len();
        self.tui_scroll.top = self.tui_scroll.top.min(total.saturating_sub(rows));
        let top = self.tui_scroll.top;
        let children: Vec<AnyElement> = lines
            .iter()
            .enumerate()
            .skip(top)
            .take(rows)
            .map(|(at, line)| {
                let base = div()
                    .id(ElementId::NamedInteger("package-row".into(), at as u64))
                    .h(px(cell.h))
                    .w(cell.cols(cols))
                    .flex_shrink_0()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden();
                match line {
                    Line::Header => {
                        let check = entity.clone();
                        let label = "Check Packages";
                        let room = cols.saturating_sub(Cell::text_cols(label) + 6);
                        base.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pl(px(cell.w))
                                .text_color(theme.text_secondary)
                                .child(SharedString::from(skin::fit_text(&self.header(), room))),
                        )
                        .child(
                            skin::button("packages-check-again", label, false, &theme, cell)
                                .on_click(move |_, _, cx| {
                                    check.update(cx, |_, cx| cx.emit(PackagesEvent::Check));
                                }),
                        )
                        .child(div().w(px(cell.w)).flex_shrink_0())
                        .into_any_element()
                    }
                    Line::Note(text, error) => base
                        .pl(px(cell.w))
                        .text_color(if *error {
                            theme.text_dangerous
                        } else {
                            theme.text_secondary
                        })
                        .child(SharedString::from(skin::fit_text(
                            text,
                            cols.saturating_sub(2),
                        )))
                        .into_any_element(),
                    Line::First(ix) | Line::Second(ix) => {
                        let ix = *ix;
                        let row = &self.rows[ix];
                        let is_selected = ix == selected;
                        let click = entity.clone();
                        let first = matches!(line, Line::First(_));
                        let base = base
                            .cursor_pointer()
                            .when(is_selected && focused, |d| d.bg(theme.list_bg_focused))
                            .when(is_selected && !focused, |d| d.bg(theme.list_bg_selected))
                            .when(!is_selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                            .on_click(move |_, _, cx| {
                                click.update(cx, |this, cx| this.open(ix, cx))
                            });
                        if !first {
                            let words = found_words(row);
                            return base
                                .child(div().w(cell.cols(3)).flex_shrink_0())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_color(theme.list_text_secondary)
                                        .child(SharedString::from(skin::fit_text(
                                            &words,
                                            cols.saturating_sub(4),
                                        ))),
                                )
                                .into_any_element();
                        }
                        let project = self.project_name(&row.project);
                        let version = row.version.clone().unwrap_or_default();
                        let tail = Cell::text_cols(&project) + 1;
                        let room = cols.saturating_sub(3 + 1 + tail);
                        let name = skin::fit_text(&format!("{} {version}", row.id), room);
                        base.when(is_selected, |d| d.child(anchor.child()))
                            .child(
                                div()
                                    .w(cell.cols(3))
                                    .flex_shrink_0()
                                    .text_color(mark_color(row, &theme))
                                    .child(" ● "),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(theme.list_text)
                                    .child(SharedString::from(name)),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_color(theme.list_text_secondary)
                                    .child(SharedString::from(project)),
                            )
                            .child(div().w(px(cell.w)).flex_shrink_0())
                            .into_any_element()
                    }
                }
            })
            .collect();
        tui_list(
            "packages",
            &entity,
            |this: &mut PackagesTool| &mut this.tui_scroll,
            top,
            total,
            cols,
            rows,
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

    fn row() -> Row {
        Row {
            project: PathBuf::from("/w/App/App.csproj"),
            id: "Newtonsoft.Json".into(),
            version: Some("12.0.1".into()),
            transitive: false,
            frameworks: vec!["net10.0".into()],
            vulnerabilities: vec![(
                "High".into(),
                "https://github.com/advisories/GHSA-5crp-9r3c-p9vr".into(),
            )],
            deprecated: None,
            latest: Some("13.0.4".into()),
        }
    }

    #[test]
    fn a_rows_second_line_says_what_was_found() {
        assert_eq!(
            found_words(&row()),
            "High: GHSA-5crp-9r3c-p9vr · 13.0.4 available"
        );
        let mut r = row();
        r.vulnerabilities.clear();
        r.deprecated = Some((vec!["Legacy".into()], Some("Azure.Storage.Common".into())));
        r.latest = Some("Not found at the sources".into());
        r.transitive = true;
        assert_eq!(
            found_words(&r),
            "Deprecated (Legacy), use Azure.Storage.Common · Not found at the sources · transitive"
        );
    }
}
