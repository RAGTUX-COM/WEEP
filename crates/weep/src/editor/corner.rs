//! `weep.editor.corner` "ide": the editor's top right in the JetBrains IDEs'
//! form, as a live probe of RustRover 2026.3 showed it
//! (`rust-rover-probe/reports/live-corner.md`; behaviour only, the sizes and
//! colours are Fleet's tokens and WEEP's estimates, the icons WEEP's own or
//! the expui set). In place of Fleet's one status badge: a counter for each
//! kind of problem the file has, worst first, the kinds at nought left out,
//! then a button to the previous and the next problem. A click on the
//! counters shows the Problems tool; the pointer on them says the counts in
//! words. With nothing to count, the badge's check alone.
//!
//! What is counted and said is plain data here, tested; the drawing is in
//! `render_problems` (`editor.rs`).

use super::EditorView;
use crate::document::{Problem, Severity};
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, Context, EntityId, Global, InteractiveElement, IntoElement,
    ParentElement, Pixels, StatefulInteractiveElement, Styled,
};
use std::collections::HashMap;

/// What the popup over the counters has open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Menu {
    /// Its ⋮: Compact View.
    More,
    /// The file's highlighting levels.
    Levels,
}

/// Whether the editor's corner is the IDEs' form (`weep.editor.corner`).
pub(crate) fn is_ide(cx: &App) -> bool {
    cx.global::<crate::settings::AppSettings>()
        .settings
        .weep_editor_corner()
        == "ide"
}

/// Whether the "ide" corner shows only its worst kind's icon
/// (`weep.editor.cornerCompact`, the popup's "Compact View").
pub(crate) fn is_compact(cx: &App) -> bool {
    cx.global::<crate::settings::AppSettings>()
        .settings
        .weep_editor_corner_compact()
}

/// What a file shows of its problems, the IDEs' "highlighting level",
/// chosen in the popup over the counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Level {
    /// Nothing: no underline, no count, no typo.
    None,
    /// The syntax errors alone.
    Syntax,
    /// Everything (the default).
    #[default]
    All,
}

impl Level {
    pub(crate) const ALL: [Level; 3] = [Level::None, Level::Syntax, Level::All];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Level::None => "None",
            Level::Syntax => "Syntax",
            Level::All => "All Problems",
        }
    }

    /// Whether the spellchecker's typos show.
    pub(crate) fn typos(self) -> bool {
        self == Level::All
    }
}

/// Each document's level while WEEP runs (by its entity, so every view of
/// a file shares it); one not here is `All`.
#[derive(Default)]
struct Levels(HashMap<EntityId, Level>);

impl Global for Levels {}

pub(crate) fn level(cx: &App, document: EntityId) -> Level {
    cx.try_global::<Levels>()
        .and_then(|l| l.0.get(&document).copied())
        .unwrap_or_default()
}

pub(crate) fn set_level(cx: &mut App, document: EntityId, level: Level) {
    let levels = &mut cx.default_global::<Levels>().0;
    match level {
        Level::All => levels.remove(&document),
        other => levels.insert(document, other),
    };
    cx.refresh_windows();
}

/// A syntax error: the parser's, or a server's that says so in its code
/// (rust-analyzer's `syntax-error`).
fn is_syntax(p: &Problem) -> bool {
    match &p.diagnostic {
        None => p.severity == Severity::Error,
        Some(d) => match &d.code {
            Some(weep_lsp::lsp_types::NumberOrString::String(code)) => {
                code.to_ascii_lowercase().contains("syntax")
            }
            _ => false,
        },
    }
}

/// The problems a file shows at `level`.
pub(crate) fn by_level(problems: Vec<Problem>, level: Level) -> Vec<Problem> {
    match level {
        Level::All => problems,
        Level::Syntax => problems.into_iter().filter(is_syntax).collect(),
        Level::None => Vec::new(),
    }
}

/// The workspaces (by root) whose projects' manifests changed on disk by
/// another program's hand since they were read (`workspace/cargo.rs`,
/// `check_manifests`): their editors show Reload Projects under the
/// counters, as the IDEs' floating "sync" button.
#[derive(Default)]
struct StaleProjects(Vec<std::path::PathBuf>);

impl Global for StaleProjects {}

pub(crate) fn is_stale(cx: &App, root: &std::path::Path) -> bool {
    cx.try_global::<StaleProjects>()
        .is_some_and(|s| s.0.iter().any(|r| r == root))
}

pub(crate) fn set_stale(cx: &mut App, root: &std::path::Path, stale: bool) {
    if is_stale(cx, root) == stale {
        return;
    }
    let roots = &mut cx.default_global::<StaleProjects>().0;
    roots.retain(|r| r != root);
    if stale {
        roots.push(root.to_path_buf());
    }
    cx.refresh_windows();
}

/// The stale root a file at `path` is under, if any.
fn stale_root(cx: &App, path: &std::path::Path) -> Option<std::path::PathBuf> {
    cx.try_global::<StaleProjects>()?
        .0
        .iter()
        .find(|r| path.starts_with(r))
        .cloned()
}

/// A kind of problem the corner counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Problem(Severity),
    /// A proofreader's grammar error (Harper's, `PROOFREADER`).
    Grammar,
    /// The spellchecker's misspelt words (`spellchecker.*`), and a
    /// proofreader's typos.
    Typo,
    /// A proofreader's style suggestion.
    Style,
}

/// The proofreading server whose diagnostics the corner counts as grammar,
/// typos and style (`packs/markdown`'s `harper-ls` row): its `source`.
pub(crate) const PROOFREADER: &str = "Harper";

/// Harper's rules of the kinds Style, Readability, Redundancy, Formatting,
/// Regionalism and Usage: style suggestions. Harper's server sends no kind
/// beside a rule's name (its `code`), so the kinds were read from
/// `harper-cli lint --format json` (Harper 2.3.0) over WEEP's own documents;
/// a rule not listed here or in `HARPER_TYPOS` is a grammar error.
const HARPER_STYLE: &[&str] = &[
    "AvoidAndAlso",
    "CondenseAllThe",
    "Dashes",
    "EllipsisLength",
    "ExpandAlloc",
    "ExpandArgument",
    "ExpandControl",
    "ExpandDependencies",
    "ExpandDeref",
    "ExpandMinimum",
    "ExpandParameter",
    "ExpandPointer",
    "ExpandPrevious",
    "ExpandStandardInputAndOutput",
    "LongSentences",
    "MoreAdjective",
    "MultipleFrequencyAdverbs",
    "NumericRangeEnDash",
    "OxfordComma",
    "Regionalisms",
    "Spaces",
    "UnclosedQuotes",
    "UseEllipsisCharacter",
];

/// Harper's rules of the kinds Typo and Spelling (`SpellCheck` is off in
/// WEEP's row: WEEP's own spellchecker owns misspelt words).
const HARPER_TYPOS: &[&str] = &[
    "DisjointPrefixes",
    "OkToOkay",
    "SpellCheck",
    "SplitWords",
    "The",
];

/// The kind a problem counts as: a proofreader's by its rule, any other by
/// its severity.
pub(crate) fn kind_of(p: &Problem) -> Kind {
    let source = p.diagnostic.as_ref().and_then(|d| d.source.as_deref());
    let rule = match p.diagnostic.as_ref().and_then(|d| d.code.as_ref()) {
        Some(weep_lsp::lsp_types::NumberOrString::String(rule)) => Some(rule.as_str()),
        _ => None,
    };
    kind_of_parts(source.unwrap_or(""), rule, p.severity)
}

/// The same from a problem's parts, as the Problems tool's rows hold them
/// (`problem_store.rs`): who says so, the rule, the severity.
pub(crate) fn kind_of_parts(source: &str, rule: Option<&str>, severity: Severity) -> Kind {
    if source != PROOFREADER {
        return Kind::Problem(severity);
    }
    let rule = rule.unwrap_or("");
    if HARPER_TYPOS.contains(&rule) {
        Kind::Typo
    } else if HARPER_STYLE.contains(&rule) {
        Kind::Style
    } else {
        Kind::Grammar
    }
}

/// A kind's icon, in the counters and in the Problems tool's rows: a
/// severity's outline, or for a proofreader's kinds the IDEs' own icons
/// (Apache 2.0), in their colours.
pub(crate) fn kind_icon(kind: Kind, theme: &Theme, m: &Metrics) -> AnyElement {
    let (path, color) = match kind {
        Kind::Problem(s) => return crate::editor::problems::severity_icon(s, false, theme, m),
        Kind::Typo => (
            "expui/general/inspections/inspectionsTypos",
            theme.icon_secondary,
        ),
        Kind::Grammar => (
            "expui/general/inspections/inspectionsGrammar",
            theme.icon_red,
        ),
        Kind::Style => ("expui/grazie/styleSuggestion", theme.icon_blue),
    };
    crate::assets::icon(path, m.icon_size, color).into_any_element()
}

/// Harper's rule for a sentence too long: its range is the whole sentence.
const LONG_SENTENCE: &str = "LongSentences";

/// Whether a problem is the proofreader's long sentence, which the IDEs'
/// form underlines under its last word alone.
pub(crate) fn is_long_sentence(p: &Problem) -> bool {
    p.diagnostic.as_ref().is_some_and(|d| {
        d.source.as_deref() == Some(PROOFREADER)
            && matches!(&d.code, Some(weep_lsp::lsp_types::NumberOrString::String(rule)) if rule == LONG_SENTENCE)
    })
}

/// The last word of `text` as a range of its chars (letters, digits, `'`
/// and `-` inside it); the whole text when it has none.
pub(crate) fn last_word(text: &str) -> std::ops::Range<usize> {
    let chars: Vec<char> = text.chars().collect();
    let Some(last) = chars.iter().rposition(|c| c.is_alphanumeric()) else {
        return 0..chars.len();
    };
    let mut start = last;
    while start > 0
        && (chars[start - 1].is_alphanumeric()
            || (matches!(chars[start - 1], '\'' | '’' | '-')
                && start > 1
                && chars[start - 2].is_alphanumeric()))
    {
        start -= 1;
    }
    start..last + 1
}

impl Kind {
    /// The kind's word, singular and plural.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            Kind::Problem(Severity::Error) => ("error", "errors"),
            Kind::Problem(Severity::Warning) => ("warning", "warnings"),
            Kind::Problem(Severity::Weak) => ("weak warning", "weak warnings"),
            Kind::Problem(Severity::Info) => ("info", "infos"),
            Kind::Grammar => ("grammar error", "grammar errors"),
            Kind::Typo => ("typo", "typos"),
            Kind::Style => ("style suggestion", "style suggestions"),
        }
    }
}

/// The counters in the order they show, worst first, each kind at nought
/// left out.
/// `typos` are the spellchecker's: a proofreader's typo on the same word
/// counts once.
pub(crate) fn counters(
    problems: &[Problem],
    typos: &[std::ops::Range<usize>],
) -> Vec<(Kind, usize)> {
    let order = [
        Kind::Problem(Severity::Error),
        Kind::Problem(Severity::Warning),
        Kind::Problem(Severity::Weak),
        Kind::Problem(Severity::Info),
        Kind::Grammar,
        Kind::Typo,
        Kind::Style,
    ];
    order
        .into_iter()
        .map(|kind| {
            let mut n = problems
                .iter()
                .filter(|p| kind_of(p) == kind)
                .filter(|p| {
                    kind != Kind::Typo
                        || !typos
                            .iter()
                            .any(|t| t.start < p.range.end && p.range.start < t.end)
                })
                .count();
            if kind == Kind::Typo {
                n += typos.len();
            }
            (kind, n)
        })
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// The counters in words, for the pointer on them: "2 errors, 1 typo";
/// with none, "No problems found" (the badge's own words).
pub(crate) fn summary(counters: &[(Kind, usize)]) -> String {
    if counters.is_empty() {
        return "No problems found".into();
    }
    counters
        .iter()
        .map(|(kind, n)| {
            let (one, many) = kind.words();
            format!("{n} {}", if *n == 1 { one } else { many })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Where previous or next goes from the caret at `head` among `starts`
/// (sorted, each a problem's or a typo's start): the first after it, or the
/// last before it, wrapping round the file; none with nothing to go to.
pub(crate) fn step(starts: &[usize], head: usize, forward: bool) -> Option<usize> {
    if forward {
        starts
            .iter()
            .find(|s| **s > head)
            .or(starts.first())
            .copied()
    } else {
        starts
            .iter()
            .rev()
            .find(|s| **s < head)
            .or(starts.last())
            .copied()
    }
}

/// How far in from the view's right edge the counters' row ends: as far as
/// puts its last button (Next, `button` wide) centred over the scroll bar's
/// column (`column` wide at the edge), as RustRover's chevron sits over its
/// error stripe, and never past the edge. With WEEP's bar narrower than the
/// button that is 0: the button's right edge on the island's.
pub(crate) fn row_right(column: f32, button: f32) -> f32 {
    ((column - button) / 2.).max(0.)
}

/// How far in from the view's right edge what hangs under the counters
/// (their popup, Reload Projects) ends: under the counters' own end, the
/// previous and next buttons (`button` wide, `gap` apart and from the
/// counters) left over the bar, as RustRover's popup keeps off its stripe.
/// Compact View has no buttons.
pub(crate) fn under_right(row_right: f32, buttons: bool, button: f32, gap: f32) -> f32 {
    match buttons {
        true => row_right + 2. * (button + gap),
        false => row_right,
    }
}

/// Where the scroll bar's track starts below the view's top while the
/// counters' row lies over its column: under the row (`row_bottom`), as
/// RustRover's error stripe starts under its inspection widget, so the
/// thumb, its marks and the bar's pointer zone never lie under the row.
/// Never more than the view's `height`, nothing with no row.
pub(crate) fn track_top(row_bottom: Option<f32>, height: f32) -> f32 {
    row_bottom.map_or(0., |b| b.clamp(0., height.max(0.)))
}

/// How long the popup waits, once the pointer has left the counters and
/// it, before it goes (WEEP's estimate: long enough to cross the gap
/// between them).
const CLOSE_AFTER_MS: u64 = 300;

/// The tui skin's button that dismisses Reload Projects.
const TUI_DISMISS: &str = " × ";

/// The tui skin's Reload Projects in an editor `cols` cells wide (an
/// estimate: in a narrow one the tabs keep the room).
fn tui_reload_words(cols: f32) -> &'static str {
    if cols < 60. {
        " Reload "
    } else {
        " Reload Projects "
    }
}

impl EditorView {
    /// Reload Projects under the counters while the projects of this file's
    /// workspace are stale: a button that reads them again
    /// (`weep/build/refresh`) and a ✕ that takes the change as seen.
    pub(super) fn render_reload_projects(
        &self,
        top: Pixels,
        right: Pixels,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let path = self.path(cx)?;
        let root = stale_root(cx, &path)?;
        let hover = theme.problems_weak_tag_bg;
        let chord = crate::keymap::hint_for(cx, "weep/build/refresh");
        let button = |id: &'static str| {
            div()
                .id(id)
                .size(px(m.file_status_size))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.file_status_radius))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
        };
        Some(
            div()
                .id("reload-projects")
                .absolute()
                .top(top)
                .right(right)
                .occlude()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .p(px(m.corner_count_gap))
                .flex()
                .items_center()
                .gap(px(m.corner_gap))
                .rounded(px(m.file_status_radius * 1.5))
                .bg(theme.popup_bg)
                .border_1()
                .border_color(theme.popup_border)
                .shadow(super::problems::shadow(theme, m))
                .child(
                    button("reload-projects-run")
                        .map(|d| match chord {
                            Some(chord) => d.tooltip(Tooltip::with_shortcut(
                                "Reload Projects: the manifests changed on disk",
                                chord,
                            )),
                            None => d.tooltip(Tooltip::text(
                                "Reload Projects: the manifests changed on disk",
                            )),
                        })
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::actions::CargoRefresh), cx)
                        })
                        .child(crate::assets::icon(
                            "expui/general/refresh",
                            m.icon_size,
                            theme.icon_blue,
                        )),
                )
                .child(
                    button("reload-projects-close")
                        .tooltip(Tooltip::text("Dismiss"))
                        .on_click(move |_, _, cx| set_stale(cx, &root, false))
                        .child(crate::assets::icon(
                            "expui/general/closeSmall",
                            m.icon_size,
                            theme.text_tertiary,
                        )),
                )
                .into_any_element(),
        )
    }

    /// The tui skin's Reload Projects, in the frame's top edge left of the
    /// problems badge, and its width in cells: the words (the font has no
    /// glyph for it), then a `×` that takes the change as seen.
    pub(super) fn tui_reload_projects(
        &self,
        cell: crate::skin::Cell,
        theme: &Theme,
        cx: &App,
    ) -> Option<(AnyElement, usize)> {
        let root = stale_root(cx, &self.path(cx)?)?;
        let words = tui_reload_words(f32::from(self.last_bounds.size.width) / cell.w);
        let hover = theme.list_bg_hovered;
        let part = |id: &'static str, text: &'static str, title: &'static str| {
            div()
                .id(id)
                .flex_shrink_0()
                .h(px(cell.h))
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .tooltip(Tooltip::text(title))
                .child(text)
        };
        let run = part(
            "tui-reload-projects",
            words,
            "Reload Projects: the manifests changed on disk",
        )
        .text_color(theme.icon_blue)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(crate::actions::CargoRefresh), cx)
        });
        let close = part("tui-reload-projects-close", TUI_DISMISS, "Dismiss")
            .text_color(theme.text_tertiary)
            .on_click(move |_, _, cx| set_stale(cx, &root, false));
        let cols = crate::skin::Cell::text_cols(words) + crate::skin::Cell::text_cols(TUI_DISMISS);
        let both = div().flex().flex_shrink_0().child(run).child(close);
        Some((both.into_any_element(), cols))
    }

    /// Shuts the popup a moment after the pointer has left the counters and
    /// the popup, unless it has come back by then.
    pub(super) fn corner_close_later(&mut self, cx: &mut Context<Self>) {
        if self.corner_hover.0 || self.corner_hover.1 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(CLOSE_AFTER_MS))
                .await;
            let _ = this.update(cx, |this, cx| {
                if !this.corner_hover.0 && !this.corner_hover.1 {
                    this.corner_open = false;
                    this.corner_menu = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The popup under the counters while the pointer is on them or on it
    /// (the IDEs' form): the counts in words and a ⋮ (Compact View), then
    /// the file's language with its highlighting level, which opens the
    /// three levels. WEEP's words; sizes on the problems widget's card.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_corner_popup(
        &self,
        summary: &str,
        compact: bool,
        top: Pixels,
        right: Pixels,
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let document = self.document.entity_id();
        let level = level(cx, document);
        let language = self.language(cx).map_or("Text", |l| l.display_name());
        let hover = theme.problems_weak_tag_bg;
        let row = |id: &'static str| {
            div()
                .id(id)
                .px(px(m.file_status_margin))
                .h(px(m.file_status_size + 4.))
                .flex()
                .items_center()
                .gap(px(m.corner_gap))
                .rounded(px(m.file_status_radius))
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
        };
        let check = |on: bool| {
            div().w(px(m.icon_size)).flex_shrink_0().children(
                on.then(|| crate::assets::icon("weep/check", m.icon_size, theme.popup_text)),
            )
        };
        let more = self.corner_menu == Some(Menu::More);
        let levels = self.corner_menu == Some(Menu::Levels);
        div()
            .id("corner-popup")
            .absolute()
            .top(top)
            .right(right)
            .min_w(px(m.problems_card_width * 0.75))
            .occlude()
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.corner_hover.1 = *over;
                if *over {
                    this.problem_hovered = None;
                    this.typo_hovered = None;
                    this.problem_tooltip_shown = false;
                }
                this.corner_close_later(cx);
                cx.notify();
            }))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .p(px(m.file_status_margin / 2.))
            .rounded(px(m.file_status_radius * 1.5))
            .bg(theme.popup_bg)
            .border_1()
            .border_color(theme.popup_border)
            .shadow(super::problems::shadow(theme, m))
            .map(|d| theme.ui_text(d))
            .text_color(theme.popup_text)
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(m.file_status_margin))
                    .h(px(m.file_status_size + 8.))
                    .flex()
                    .items_center()
                    .gap(px(m.corner_gap * 2.))
                    .child(div().flex_1().child(summary.to_string()))
                    .child(
                        div()
                            .id("corner-more")
                            .size(px(m.file_status_size))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(m.file_status_radius))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .when(more, |d| d.bg(hover))
                            .tooltip(Tooltip::text("More"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.corner_menu = (!more).then_some(Menu::More);
                                cx.notify();
                            }))
                            .child(crate::assets::icon(
                                "expui/general/moreVertical",
                                m.icon_size,
                                theme.text_secondary,
                            )),
                    ),
            )
            .when(more, |d| {
                d.child(
                    row("corner-compact")
                        .child(check(compact))
                        .child("Compact View")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.corner_menu = None;
                            crate::settings::set_value(
                                "weep.editor.cornerCompact",
                                serde_json::json!(!compact),
                                cx,
                            );
                        })),
                )
            })
            .child(
                div()
                    .h(px(1.))
                    .mx(px(m.file_status_margin))
                    .bg(theme.popup_separator),
            )
            .child(
                div()
                    .id("corner-level")
                    .px(px(m.file_status_margin))
                    .h(px(m.file_status_size + 8.))
                    .flex()
                    .items_center()
                    .gap(px(m.corner_count_gap))
                    .cursor_pointer()
                    .text_color(theme.link)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.corner_menu = (!levels).then_some(Menu::Levels);
                        cx.notify();
                    }))
                    .child(format!("{language}: {}", level.title()))
                    .child(crate::assets::icon(
                        "expui/general/chevronDown",
                        m.icon_size,
                        theme.link,
                    )),
            )
            .when(levels, |d| {
                d.children(Level::ALL.into_iter().map(|l| {
                    row(match l {
                        Level::None => "corner-level-none",
                        Level::Syntax => "corner-level-syntax",
                        Level::All => "corner-level-all",
                    })
                    .child(check(l == level))
                    .child(l.title())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.corner_menu = None;
                        set_level(cx, document, l);
                    }))
                }))
            })
            .into_any_element()
    }
}

#[cfg(test)]
// A slice of one typo's range is meant, not a range made into a list.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn problem(severity: Severity) -> Problem {
        Problem {
            range: 0..1,
            message: "x".into(),
            severity,
            unused: false,
            deprecated: false,
            diagnostic: None,
        }
    }

    #[test]
    fn counters_are_worst_first_and_skip_nought() {
        let problems = [
            problem(Severity::Warning),
            problem(Severity::Error),
            problem(Severity::Warning),
            problem(Severity::Info),
        ];
        assert_eq!(
            counters(&problems, &[0..1, 2..3, 4..5]),
            vec![
                (Kind::Problem(Severity::Error), 1),
                (Kind::Problem(Severity::Warning), 2),
                (Kind::Problem(Severity::Info), 1),
                (Kind::Typo, 3),
            ]
        );
        assert!(counters(&[], &[]).is_empty());
        assert_eq!(counters(&[], &[0..1]), vec![(Kind::Typo, 1)]);
    }

    #[test]
    fn levels_keep_what_they_say() {
        let mut server = problem(Severity::Warning);
        server.diagnostic = Some(weep_lsp::lsp_types::Diagnostic {
            message: "x".into(),
            code: Some(weep_lsp::lsp_types::NumberOrString::String(
                "syntax-error".into(),
            )),
            ..Default::default()
        });
        let mut lint = problem(Severity::Warning);
        lint.diagnostic = Some(weep_lsp::lsp_types::Diagnostic::default());
        let parser = problem(Severity::Error);
        let all = vec![server.clone(), lint.clone(), parser.clone()];
        assert_eq!(by_level(all.clone(), Level::All), all);
        assert_eq!(by_level(all.clone(), Level::Syntax), vec![server, parser]);
        assert!(by_level(all, Level::None).is_empty());
        assert!(Level::All.typos() && !Level::Syntax.typos() && !Level::None.typos());
    }

    #[test]
    fn step_goes_round_the_file() {
        let starts = [4, 10, 20];
        assert_eq!(step(&starts, 0, true), Some(4));
        assert_eq!(step(&starts, 10, true), Some(20));
        assert_eq!(step(&starts, 25, true), Some(4));
        assert_eq!(step(&starts, 10, false), Some(4));
        assert_eq!(step(&starts, 2, false), Some(20));
        assert_eq!(step(&[], 2, false), None);
    }

    #[test]
    fn a_long_sentence_is_underlined_under_its_last_word() {
        assert_eq!(last_word("It goes on and on."), 15..17);
        assert_eq!(last_word("it is well-known!\" "), 6..16);
        assert_eq!(last_word("don't"), 0..5);
        assert_eq!(last_word("..."), 0..3, "no word: the whole");
        assert!(is_long_sentence(&harper("LongSentences")));
        assert!(!is_long_sentence(&harper("OxfordComma")));
    }

    fn harper(rule: &str) -> Problem {
        let mut p = problem(Severity::Weak);
        p.diagnostic = Some(weep_lsp::lsp_types::Diagnostic {
            source: Some(PROOFREADER.into()),
            code: Some(weep_lsp::lsp_types::NumberOrString::String(rule.into())),
            ..Default::default()
        });
        p
    }

    #[test]
    fn a_proofreaders_rules_count_as_grammar_typos_and_style() {
        let problems = [
            harper("PronounVerbAgreement"),
            harper("LongSentences"),
            harper("SplitWords"),
            harper("SomeRuleNotSeenYet"),
            problem(Severity::Weak),
        ];
        // The spellchecker's typo on another word than Harper's.
        assert_eq!(
            counters(&problems, &[7..9]),
            vec![
                (Kind::Problem(Severity::Weak), 1),
                (Kind::Grammar, 2),
                (Kind::Typo, 2),
                (Kind::Style, 1),
            ]
        );
        assert_eq!(
            summary(&counters(&problems[..2], &[])),
            "1 grammar error, 1 style suggestion"
        );
    }

    #[test]
    fn a_word_both_find_misspelt_counts_once() {
        // Harper's typo on 0..1, the spellchecker's on the same word.
        assert_eq!(
            counters(&[harper("SplitWords")], &[0..1]),
            vec![(Kind::Typo, 1)]
        );
    }

    #[test]
    fn next_sits_over_the_bar_and_never_past_the_edge() {
        // WEEP's bar column (12) is narrower than the 20 px button: the
        // row ends on the edge, the button over the whole column.
        assert_eq!(row_right(12., 20.), 0.);
        // A column as wide as the button or wider: centred over it.
        assert_eq!(row_right(20., 20.), 0.);
        assert_eq!(row_right(28., 20.), 4.);
        let (right, button, column) = (row_right(28., 20.), 20., 28.);
        assert_eq!(right + button / 2., column / 2.);
    }

    #[test]
    fn the_popup_hangs_under_the_counters() {
        // Two 20 px buttons, 6 apart and 6 from the counters.
        assert_eq!(under_right(0., true, 20., 6.), 52.);
        // Compact View: the icon alone ends the row.
        assert_eq!(under_right(0., false, 20., 6.), 0.);
        assert_eq!(under_right(4., false, 20., 6.), 4.);
    }

    #[test]
    fn the_track_starts_under_the_row() {
        assert_eq!(track_top(None, 600.), 0.);
        assert_eq!(track_top(Some(32.), 600.), 32.);
        // A view shorter than the row: no track left, never a negative one.
        assert_eq!(track_top(Some(32.), 20.), 20.);
        assert_eq!(track_top(Some(32.), -1.), 0.);
    }

    #[test]
    fn summary_says_each_count_in_words() {
        let problems = [problem(Severity::Error), problem(Severity::Weak)];
        assert_eq!(
            summary(&counters(&problems, &[3..4, 5..6])),
            "1 error, 1 weak warning, 2 typos"
        );
        assert_eq!(summary(&[]), "No problems found");
    }
}
