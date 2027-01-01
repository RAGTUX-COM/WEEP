//! Problem cards, the widget's sort order and the controls for applying a fix.

use super::quick_fixes::{FixAnchor, FixSource};
use super::EditorView;
use crate::document::{Problem, Severity};
use crate::theme::{to_hsla, Metrics, Theme};
use gpui::{
    div, point, prelude::*, px, AnyElement, App, BoxShadow, ElementId, Font, FontWeight, Global,
    Hsla, Pixels, SharedString, TextRun, Window,
};
use weep_lsp::preview::Mark;
use weep_theme::Color;

// ---- colours ---------------------------------------------------------------------

/// A split button's colours (`button.<kind>.*`).
#[derive(Clone, Copy, Debug)]
pub struct SplitColors {
    pub bg: Hsla,
    pub bg_hovered: Hsla,
    pub text: Hsla,
    pub separator: Hsla,
}

/// What the problem cards and the quick fixes paint with, read once with
/// the theme.
#[derive(Clone, Debug)]
pub struct FixColors {
    /// An error's fix: `button.dangerous.*` (`#D73251`, `f-ctrle2.png`).
    pub dangerous: SplitColors,
    /// A warning's: `button.warning.*` (`#9F680C`, `widget2.png`).
    pub warning: SplitColors,
    /// A weak warning's or an info's: `button.secondary.*` (estimate).
    pub secondary: SplitColors,
    /// `diff.added.word`, `diff.deleted.word`, `diff.modified.word` (text
    /// attributes): the preview's washes (`#1C5543` and `#164B86` over the
    /// popup, `f-qf39-*.png`).
    pub added_word: Hsla,
    pub deleted_word: Hsla,
    pub modified_word: Hsla,
}

impl FixColors {
    pub fn from_theme(t: &weep_theme::Theme) -> FixColors {
        let first = |keys: &[&str]| {
            to_hsla(
                keys.iter()
                    .find_map(|k| t.color(k))
                    .unwrap_or(Color::TRANSPARENT),
            )
        };
        let split = |kind: &str| SplitColors {
            bg: first(&[
                &format!("button.{kind}.background.default"),
                "button.primary.background.default",
            ]),
            bg_hovered: first(&[
                &format!("button.{kind}.background.hovered"),
                &format!("button.{kind}.background.default"),
            ]),
            text: first(&[
                &format!("button.{kind}.text.default"),
                "button.primary.text.default",
                "text.primary",
            ]),
            separator: first(&[
                &format!("button.{kind}.separator.default"),
                "popup.separator",
            ]),
        };
        let word = |key: &str, fallback: Color| {
            to_hsla(
                t.attributes(key)
                    .and_then(|a| a.background)
                    .unwrap_or(fallback),
            )
        };
        FixColors {
            dangerous: split("dangerous"),
            warning: split("warning"),
            secondary: split("secondary"),
            added_word: word(
                "diff.added.word",
                Color::rgb(0x14, 0x83, 0x5E).with_alpha(0x80),
            ),
            deleted_word: word(
                "diff.deleted.word",
                Color::rgb(0xD7, 0x32, 0x51).with_alpha(0x80),
            ),
            modified_word: word(
                "diff.modified.word",
                Color::rgb(0x08, 0x70, 0xE4).with_alpha(0x80),
            ),
        }
    }

    pub fn split(&self, severity: Severity) -> SplitColors {
        match severity {
            Severity::Error => self.dangerous,
            Severity::Warning => self.warning,
            Severity::Weak | Severity::Info => self.secondary,
        }
    }

    pub(super) fn mark(&self, mark: Mark) -> Hsla {
        match mark {
            Mark::Added => self.added_word,
            Mark::Deleted => self.deleted_word,
            Mark::Modified => self.modified_word,
        }
    }
}

// ---- the widget's sort -------------------------------------------------------------

/// The problems widget's order, its sliders menu's "Sort by" (Fleet has no
/// settings key for it: kept for the session, for every editor; estimate).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProblemSort {
    #[default]
    LineNumber,
    Severity,
}

#[derive(Default)]
pub struct ProblemSortSetting(pub ProblemSort);

impl Global for ProblemSortSetting {}

pub fn problem_sort(cx: &App) -> ProblemSort {
    cx.try_global::<ProblemSortSetting>()
        .map(|s| s.0)
        .unwrap_or_default()
}

fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Weak => 2,
        Severity::Info => 3,
    }
}

/// The order the widget lists problems in, as indices into `problems`
/// (each its severity and start): by place, or worst first and by place
/// within a severity (Fleet: the error at 39 over the warning at 34).
/// Ctrl+E keeps going by place either way (Fleet did).
pub fn sorted_order(problems: &[(Severity, usize)], sort: ProblemSort) -> Vec<usize> {
    let mut order: Vec<usize> = (0..problems.len()).collect();
    match sort {
        ProblemSort::LineNumber => order.sort_by_key(|&i| (problems[i].1, i)),
        ProblemSort::Severity => {
            order.sort_by_key(|&i| (severity_rank(problems[i].0), problems[i].1, i))
        }
    }
    order
}

/// A problem's fixes in the order its card offers them: the server's
/// preferred one first, else its first quick fix, the rest as sent (each
/// `(preferred, quick fix)`). The first is the split button's and the
/// hover's link, the one `apply-primary-quick-fix` applies.
pub fn primary_first(fixes: &[(bool, bool)]) -> Vec<usize> {
    let primary = fixes
        .iter()
        .position(|f| f.0)
        .or_else(|| fixes.iter().position(|f| f.1));
    let mut order: Vec<usize> = Vec::with_capacity(fixes.len());
    order.extend(primary);
    order.extend((0..fixes.len()).filter(|i| Some(*i) != primary));
    order
}

/// A problem's message on one line, as Fleet shows a server's "mismatched
/// types\nexpected `u32`, found `&str`" (`f-widget.png`).
pub fn one_line(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- icons -------------------------------------------------------------------------

/// A problem's icon: filled on the hover card, the expanded card and the
/// quick fixes' header, an outline on the widget's other rows (Linux:
/// `f-widget.png`, `f-ctrle2.png`).
pub(crate) fn severity_icon(
    severity: Severity,
    filled: bool,
    theme: &Theme,
    m: &Metrics,
) -> AnyElement {
    let size = m.icon_size;
    let layer = |path: &str, color: Hsla| {
        crate::assets::icon(path, size, color)
            .absolute()
            .left_0()
            .top_0()
    };
    let d = div().size(px(size)).flex_shrink_0().relative();
    match (severity, filled) {
        (Severity::Error, true) => d
            .child(layer("weep/circle", theme.icon_red))
            .child(layer("weep/exclamation", gpui::white())),
        (Severity::Error, false) => d.child(layer("expui/status/errorOutline", theme.icon_red)),
        (Severity::Warning, true) => d.child(layer("weep/warning-filled", theme.icon_yellow)),
        (Severity::Warning, false) => {
            d.child(layer("expui/status/warningOutline", theme.icon_yellow))
        }
        (Severity::Weak, _) => d.child(layer("expui/status/warningOutline", theme.icon_secondary)),
        (Severity::Info, true) => d
            .child(layer("weep/circle", theme.icon_blue))
            .child(layer("weep/exclamation", gpui::white())),
        (Severity::Info, false) => d.child(layer("expui/status/infoOutline", theme.icon_blue)),
    }
    .into_any_element()
}

/// The width of `text` in the UI face.
pub fn text_width(
    text: &str,
    weight: FontWeight,
    size: f32,
    theme: &Theme,
    window: &Window,
) -> Pixels {
    let font = Font {
        weight,
        ..theme.ui_font.clone()
    };
    let text: SharedString = text.to_string().into();
    let run = TextRun {
        len: text.len(),
        font,
        color: theme.text_primary,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(size), &[run], None)
        .width
}

pub(crate) fn shadow(theme: &Theme, m: &Metrics) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: theme.shadow_medium,
        offset: point(px(0.), px(m.popup_shadow_offset_y)),
        blur_radius: px(m.popup_shadow_blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

impl EditorView {
    /// The fix titles fetched for problem `ix`, primary first.
    pub(super) fn fix_titles(&self, ix: usize) -> Option<&Vec<String>> {
        self.smart.fix_titles(ix)
    }

    // ---- the hover card ----------------------------------------------------------

    /// Leave room for both actions even when the editor is in a narrow split.
    pub(super) fn render_problem_hover(
        &mut self,
        // None for a typo (`editor/spell.rs`): its fixes are the spelling rows.
        ix: Option<usize>,
        p: &Problem,
        theme: &Theme,
        m: &Metrics,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bounds = self.last_bounds;
        let lh = self.line_height();
        let offset = self
            .offset_at_point(self.hover_position, cx)
            .unwrap_or(p.range.start);
        let b = self.char_bounds(offset, false, window, cx);
        let (primary, all_fixes) = match ix {
            Some(ix) => (
                self.fix_titles(ix)
                    .and_then(|titles| titles.first().cloned()),
                true,
            ),
            None => {
                let rows = self.typo_hover_rows(cx);
                (rows.first().cloned(), rows.len() > 1)
            }
        };
        let docs = self
            .smart
            .hover
            .as_ref()
            .filter(|h| h.from_mouse)
            .map(|h| h.lines.clone())
            .filter(|l| !l.is_empty());
        let primary_chord = crate::keymap::hint_for(cx, "apply-primary-quick-fix");
        let all_chord = crate::keymap::hint_for(cx, "quick-fixes");
        let font = f32::from(window.rem_size());
        let message: SharedString = one_line(&p.message).into();
        let viewport = window.viewport_size();
        let margin = px(m.island_margin);
        let max_width = px(m.smart_popup_max_width).min(viewport.width - 2. * margin);
        let lead = m.problem_hover_pad_x + m.icon_size + m.problem_hover_text_gap;
        let padding = px(lead + m.problem_hover_pad_x + 2.);
        let measure = |text: &str| {
            text_width(text, crate::theme::UI_LABEL_WEIGHT, font, theme, window).ceil()
        };
        let message_w = text_width(&message, FontWeight::SEMIBOLD, font, theme, window).ceil();
        let mut links_w = primary.as_deref().map(measure).unwrap_or_default();
        if all_fixes && primary.is_some() {
            links_w += px(m.problem_hover_link_gap).ceil() + measure("All fixes...");
        }
        let mut chords_w = px(0.);
        for chord in [
            primary_chord.as_ref(),
            all_chord.as_ref().filter(|_| all_fixes),
        ]
        .into_iter()
        .flatten()
        {
            chords_w += px(m.problem_hover_chord_gap).ceil() + measure(chord);
        }
        let hints = primary.is_some() && links_w + chords_w + padding <= max_width;
        if hints {
            links_w += chords_w;
        }
        let width = (padding + message_w.max(links_w))
            .ceil()
            .max(px(m.problem_hover_min_width))
            .min(max_width);
        let x = (bounds.left() + b.left())
            .min(bounds.right() - width)
            .max(margin);
        let y = bounds.top() + b.top();
        let target = gpui::Bounds::new(point(x, y), gpui::size(px(0.), lh));
        let height = y.max(viewport.height - target.bottom()) - margin;
        let link = |id: &'static str, label: String, chord: Option<String>| {
            div()
                .id(id)
                .flex()
                .items_center()
                .min_w_0()
                .text_color(theme.link)
                .hover(|style| style.underline())
                .gap(px(m.problem_hover_chord_gap))
                .cursor_pointer()
                .child(div().min_w_0().child(crate::label::fitted(label)))
                .children(chord.filter(|_| hints).map(|c| {
                    div()
                        .text_color(theme.text_tertiary)
                        .child(SharedString::from(c))
                }))
        };
        let links = primary.map(|title| {
            div()
                .flex()
                .items_center()
                .gap(px(m.problem_hover_link_gap))
                .h(px(m.problem_hover_line))
                .whitespace_nowrap()
                .child(
                    link("hover-fix", title, primary_chord).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.focus_handle.focus(window, cx);
                            match ix {
                                Some(ix) => this.apply_problem_fix(ix, 0, cx),
                                None => this.apply_hovered_typo_fix(cx),
                            }
                            this.hide_problem_hover();
                            cx.notify();
                        },
                    )),
                )
                .when(all_fixes, |d| {
                    d.child(
                        link("hover-all-fixes", "All fixes...".into(), all_chord)
                            .flex_shrink_0()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.focus_handle.focus(window, cx);
                                match ix {
                                    Some(ix) => {
                                        let start =
                                            this.problems(cx).get(ix).map(|p| p.range.start);
                                        if let Some(start) = start {
                                            this.open_problem_fixes(
                                                ix,
                                                FixAnchor::Char(start),
                                                true,
                                                cx,
                                            );
                                        }
                                    }
                                    None => this.show_hovered_typo_fixes(cx),
                                }
                            })),
                    )
                })
        });
        let has_docs = docs.is_some();
        let card = div()
            .id("problem-hover")
            .w(width)
            .max_h(height)
            .child(self.problem_card.child())
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .occlude()
            .font(theme.ui_font.clone())
            .text_size(px(font))
            .text_color(theme.popup_text)
            .rounded(px(m.popup_radius))
            .border_1()
            .border_color(theme.popup_border)
            .bg(theme.popup_bg)
            .shadow(shadow(theme, m))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .pl(px(m.problem_hover_pad_x))
                    .pr(px(m.problem_hover_pad_x))
                    .pt(px(m.problem_hover_pad_y))
                    .pb(px(if has_docs {
                        m.problem_hover_rule_pad
                    } else {
                        m.problem_hover_pad_y
                    }))
                    .gap(px(m.problem_hover_text_gap))
                    .child(
                        div()
                            .h(px(m.problem_hover_line))
                            .flex()
                            .items_center()
                            .child(severity_icon(p.severity, true, theme, m)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .line_height(px(m.problem_hover_line))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(wrapped_words(&message)),
                            )
                            .children(links),
                    ),
            )
            .when_some(docs, |d, lines| {
                d.child(div().h(px(1.)).flex_shrink_0().bg(theme.popup_border))
                    .child(
                        div()
                            .px(px(m.problem_hover_pad_x + 1.))
                            .py(px(m.smart_popup_pad_y))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .children(Self::markup_lines(&lines, theme, m)),
                    )
            });
        gpui::deferred(
            gpui::anchored()
                .attach(target, gpui::Anchor::BottomLeft)
                .snap_to_window_with_margin(margin)
                .child(card),
        )
        .with_priority(1)
        .into_any_element()
    }

    // ---- the expanded card -------------------------------------------------------

    /// The problem at the caret in the widget: its message wrapped beside the
    /// filled icon, `:line` at the right, and its first fix as a split button
    /// (the chevron lists them all) or "No fixes available".
    pub(super) fn render_expanded_problem(
        &mut self,
        ix: usize,
        p: &Problem,
        (line, first, last): (SharedString, bool, bool),
        theme: &Theme,
        m: &Metrics,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (bg, border) = match p.severity {
            Severity::Error => (
                theme.problems_card_error_bg,
                theme.problems_card_error_border,
            ),
            Severity::Warning => (
                theme.problems_card_warning_bg,
                theme.problems_card_warning_border,
            ),
            Severity::Weak | Severity::Info => {
                (theme.problems_card_weak_bg, theme.problems_card_weak_border)
            }
        };
        let fixes = self.fix_titles(ix).cloned().unwrap_or_default();
        let colors = theme.fixes.split(p.severity);
        let text_x = m.problems_row_pad_left + m.icon_size + m.problem_hover_text_gap;
        let message: SharedString = one_line(&p.message).into();
        let below: AnyElement = match fixes.first() {
            Some(first) => {
                let open = self
                    .smart
                    .quick_fixes
                    .as_ref()
                    .is_some_and(|q| q.source == FixSource::Problem(ix));
                let entity = cx.entity();
                let chord =
                    crate::keymap::hint_for(cx, "apply-primary-quick-fix").unwrap_or_default();
                div()
                    .mt(px(m.problems_expanded_button_gap))
                    .ml(px(text_x - m.problems_row_pad_left))
                    .flex()
                    .child(
                        div()
                            .h(px(m.split_button_height))
                            .flex()
                            .items_center()
                            .rounded(px(m.file_status_radius))
                            .bg(colors.bg)
                            .text_color(colors.text)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .id(ElementId::NamedInteger("problem-fix".into(), ix as u64))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .px(px(m.split_button_pad_x))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(colors.bg_hovered))
                                    .tooltip(crate::tooltip::Tooltip::with_shortcut(
                                        "Apply Primary Quick Fix",
                                        chord,
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.apply_problem_fix(ix, 0, cx);
                                    }))
                                    .child(SharedString::from(first.clone())),
                            )
                            .child(
                                div()
                                    .w(px(1.))
                                    .h(px(
                                        m.split_button_height - 2. * m.split_button_separator_inset
                                    ))
                                    .flex_shrink_0()
                                    .bg(colors.separator),
                            )
                            .child(
                                div()
                                    .id(ElementId::NamedInteger("problem-fixes".into(), ix as u64))
                                    .w(px(m.split_button_chevron_width))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(colors.bg_hovered))
                                    .tooltip(crate::tooltip::Tooltip::text("All Fixes"))
                                    .on_click(move |_, window, cx| {
                                        entity.update(cx, |this, cx| {
                                            this.focus_handle.focus(window, cx);
                                            if this.close_quick_fixes(cx) {
                                                return;
                                            }
                                            // Under the chevron, 2 below its box
                                            // (`f-chev-menu.png`: 181 under 179).
                                            let origin = this.last_bounds.origin;
                                            let at = this.smart.chevron.get().map(|b| {
                                                point(
                                                    b.origin.x - origin.x,
                                                    b.origin.y + b.size.height + px(2.) - origin.y,
                                                )
                                            });
                                            if let Some(at) = at {
                                                this.open_problem_fixes(
                                                    ix,
                                                    FixAnchor::At(at),
                                                    false,
                                                    cx,
                                                );
                                            }
                                        });
                                    })
                                    .child({
                                        let store = self.smart.chevron.clone();
                                        gpui::canvas(
                                            move |bounds, _, _| store.set(Some(bounds)),
                                            |_, _, _, _| {},
                                        )
                                        .absolute()
                                        .size_full()
                                    })
                                    .relative()
                                    .child(crate::assets::icon(
                                        if open {
                                            "expui/general/chevronUp"
                                        } else {
                                            "expui/general/chevronDown"
                                        },
                                        m.icon_size,
                                        colors.text,
                                    )),
                            ),
                    )
                    .into_any_element()
            }
            None => div()
                .pl(px(text_x - m.problems_row_pad_left))
                .h(px(m.problems_expanded_line))
                .flex()
                .items_center()
                .text_color(theme.problems_card_text_secondary)
                .child("No fixes available")
                .into_any_element(),
        };
        div()
            .id(ElementId::NamedInteger("problem-row".into(), ix as u64))
            // Past the card at the sides; first or last, its border over
            // the card's own (`f-ctrle1/2.png`: 107 on a card at 107.5,
            // 231 on one ending 231), else on the rows' boundary (145).
            .mx(px(-(m.problems_card_pad + m.problems_expanded_overhang)))
            .when(first, |d| d.mt(px(-(m.problems_card_pad + 1.))))
            .when(last, |d| d.mb(px(-(m.problems_card_pad + 1.))))
            .border_1()
            .border_color(border)
            .bg(bg)
            .rounded(px(m.popup_radius))
            .pl(px(
                m.problems_row_pad_left + m.problems_expanded_overhang - 1.
            ))
            .pr(px(m.problems_expanded_line_right - 1.))
            .pt(px(m.problems_expanded_pad_top))
            .pb(px(m.problems_expanded_pad_bottom))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(
                        div()
                            .h(px(m.problems_expanded_line))
                            .flex()
                            .items_center()
                            .mr(px(m.problem_hover_text_gap))
                            .child(severity_icon(p.severity, true, theme, m)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .line_height(px(m.problems_expanded_line))
                            .text_color(theme.problems_card_text)
                            .child(wrapped_words(&message)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .ml(px(m.problem_hover_text_gap))
                            .line_height(px(m.problems_expanded_line))
                            .text_color(theme.problems_card_text_secondary)
                            .child(line),
                    ),
            )
            .child(below)
            .into_any_element()
    }
}

/// A message laid out to wrap between words only, as Fleet wraps it
/// ("found" / "`&str`", `f-ctrle2.png`), where gpui's own wrapping
/// would break before a backtick.
fn wrapped_words(text: &str) -> gpui::Div {
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let last = words.len().saturating_sub(1);
    div()
        .flex()
        .flex_wrap()
        .children(words.into_iter().enumerate().map(|(i, w)| {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(if i < last {
                    format!("{w} ")
                } else {
                    w.to_string()
                }))
        }))
}

pub(crate) fn severity_glyph_text(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "✗",
        Severity::Warning => "▲",
        Severity::Weak => "△",
        Severity::Info => "●",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_sort_puts_the_worst_first_and_keeps_places_within() {
        let p = [
            (Severity::Warning, 34),
            (Severity::Error, 39),
            (Severity::Info, 2),
            (Severity::Error, 5),
        ];
        assert_eq!(sorted_order(&p, ProblemSort::LineNumber), vec![2, 3, 0, 1]);
        assert_eq!(sorted_order(&p, ProblemSort::Severity), vec![3, 1, 0, 2]);
    }

    #[test]
    fn a_message_is_shown_on_one_line() {
        assert_eq!(
            one_line("mismatched types\nexpected `u32`, found `&str`"),
            "mismatched types expected `u32`, found `&str`"
        );
        assert_eq!(one_line("one"), "one");
    }

    #[test]
    fn the_primary_fix_comes_first() {
        // (preferred, quick fix)
        assert_eq!(
            primary_first(&[(false, false), (false, true), (true, true)]),
            vec![2, 0, 1]
        );
        assert_eq!(primary_first(&[(false, false), (false, true)]), vec![1, 0]);
        assert_eq!(primary_first(&[(false, false), (false, false)]), vec![0, 1]);
        assert!(primary_first(&[]).is_empty());
    }
}
