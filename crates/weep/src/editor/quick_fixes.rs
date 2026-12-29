//! Keyboard and pointer actions, the list of fixes and its edit preview.

use super::problems::{one_line, severity_glyph_text, severity_icon, shadow, text_width};
use super::{EditorEvent, EditorView};
use crate::actions::ShowQuickFixesPreview;
use crate::document::Severity;
use crate::skin::{self, Cell};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Bounds, ElementId, FontWeight, Global, Hsla, Pixels,
    Point, SharedString, Window,
};
use weep_lsp::preview::PreviewLine;

/// Whose fixes a popup lists: the actions at the caret (Alt+Enter), or a
/// problem's (its card's chevron, the hover's "All fixes...").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixSource {
    Caret,
    Problem(usize),
    /// A typo's fixes (`editor/spell.rs`), applied by the view itself.
    Spelling,
}

/// Where the popup opens: under a char's row at its left (the caret, a
/// problem's start), or at a point of the element (under the split button).
#[derive(Clone, Copy, Debug)]
pub enum FixAnchor {
    Char(usize),
    At(Point<Pixels>),
}

pub struct QuickFixPopup {
    /// The problem at the caret, as the header shows it.
    header: Option<(Severity, String)>,
    /// Each fix's title and whether it can be applied.
    items: Vec<(String, bool)>,
    selected: usize,
    anchor: FixAnchor,
    pub(super) source: FixSource,
    /// The preview of each item, once the workspace has worked it out
    /// (empty: nothing to show, a command's fix).
    previews: Vec<Option<Vec<PreviewLine>>>,
    asked: Vec<bool>,
}

/// `show-quick-fixes-preview` toggles the preview, shown by default (Fleet's
/// popup opened with it); kept for later popups (estimate).
pub struct QuickFixPreviewHidden(pub bool);

impl Global for QuickFixPreviewHidden {}

fn preview_shown(cx: &App) -> bool {
    !cx.try_global::<QuickFixPreviewHidden>()
        .is_some_and(|h| h.0)
}

impl EditorView {
    /// Opens the quick fixes popup (`quick-fixes`, a problem card's chevron).
    pub fn show_quick_fixes(
        &mut self,
        header: Option<(Severity, String)>,
        items: Vec<(String, bool)>,
        anchor: FixAnchor,
        source: FixSource,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            self.smart.quick_fixes = None;
            cx.notify();
            return;
        }
        let selected = items.iter().position(|(_, enabled)| *enabled).unwrap_or(0);
        let n = items.len();
        self.smart.completion = None;
        self.smart.hover = None;
        self.smart.quick_fixes = Some(QuickFixPopup {
            header,
            items,
            selected,
            anchor,
            source,
            previews: vec![None; n],
            asked: vec![false; n],
        });
        self.ask_quick_fix_preview(cx);
        cx.notify();
    }

    /// A problem's fixes as the popup, from the titles its card holds.
    pub(super) fn open_problem_fixes(
        &mut self,
        ix: usize,
        anchor: FixAnchor,
        header: bool,
        cx: &mut Context<Self>,
    ) {
        let problems = self.problems(cx);
        let Some(p) = problems.get(ix) else {
            return;
        };
        let titles = self.fix_titles(ix).cloned().unwrap_or_default();
        let header = header.then(|| (p.severity, one_line(&p.message)));
        let items = titles.into_iter().map(|t| (t, true)).collect();
        self.show_quick_fixes(header, items, anchor, FixSource::Problem(ix), cx);
    }

    /// The preview of `item` of the open popup, if it is still the one asked.
    pub fn set_quick_fix_preview(
        &mut self,
        source: FixSource,
        item: usize,
        lines: Vec<PreviewLine>,
        cx: &mut Context<Self>,
    ) {
        if let Some(popup) = self.smart.quick_fixes.as_mut() {
            if popup.source == source && item < popup.previews.len() {
                popup.previews[item] = Some(lines);
                cx.notify();
            }
        }
    }

    pub fn close_quick_fixes(&mut self, cx: &mut Context<Self>) -> bool {
        if self.smart.quick_fixes.take().is_some() {
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn quick_fixes_open(&self) -> bool {
        self.smart.quick_fixes.is_some()
    }

    fn ask_quick_fix_preview(&mut self, cx: &mut Context<Self>) {
        if !preview_shown(cx) {
            return;
        }
        let Some(popup) = self.smart.quick_fixes.as_mut() else {
            return;
        };
        let item = popup.selected;
        if popup.asked.get(item).copied().unwrap_or(true) {
            return;
        }
        popup.asked[item] = true;
        if popup.source == FixSource::Spelling {
            let lines = self.spelling_preview(item, cx);
            self.set_quick_fix_preview(FixSource::Spelling, item, lines, cx);
            return;
        }
        cx.emit(EditorEvent::QuickFixPreview {
            source: popup.source,
            item,
        });
    }

    /// Up and Down in the popup: the next fix that can be applied.
    pub(super) fn quick_fix_step(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.smart.quick_fixes.as_mut() else {
            return false;
        };
        let n = popup.items.len() as isize;
        let mut at = popup.selected as isize;
        for _ in 0..n {
            at = (at + delta).rem_euclid(n);
            if popup.items[at as usize].1 {
                break;
            }
        }
        popup.selected = at as usize;
        self.ask_quick_fix_preview(cx);
        cx.notify();
        true
    }

    /// Enter: the selected fix is applied.
    pub(super) fn quick_fix_accept(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.smart.quick_fixes.take() else {
            return false;
        };
        self.apply_quick_fix(
            popup.source,
            popup.selected,
            popup.items[popup.selected].1,
            cx,
        );
        true
    }

    fn apply_quick_fix(
        &mut self,
        source: FixSource,
        item: usize,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        if !enabled {
            return;
        }
        match source {
            FixSource::Caret => cx.emit(EditorEvent::ApplyQuickFix { item }),
            FixSource::Spelling => self.apply_spelling_fix(item, cx),
            FixSource::Problem(problem) => {
                cx.emit(EditorEvent::ApplyProblemFix { problem, fix: item })
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_quick_fixes_preview(
        &mut self,
        _: &ShowQuickFixesPreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = !preview_shown(cx);
        cx.set_global(QuickFixPreviewHidden(!hidden));
        self.ask_quick_fix_preview(cx);
        cx.notify();
    }

    // ---- the Fleet skin ----------------------------------------------------------

    /// The popup's sizes: its width from the widest of the header, the rows
    /// and the footer, and its height.
    fn quick_fix_size(
        &self,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &App,
    ) -> (Pixels, Pixels) {
        let popup = self.smart.quick_fixes.as_ref().expect("open");
        let font = f32::from(window.rem_size());
        let mut width = px(0.);
        if let Some((_, message)) = &popup.header {
            width = width.max(
                px(m.quick_fix_header_pad_left + m.icon_size + m.problem_hover_text_gap)
                    + text_width(message, FontWeight::SEMIBOLD, font, theme, window)
                    + px(m.quick_fix_header_pad_right),
            );
        }
        for (title, _) in &popup.items {
            width = width.max(
                px(2. * m.quick_fix_list_pad_x + 2. * m.quick_fix_row_pad_x)
                    + text_width(title, crate::theme::UI_LABEL_WEIGHT, font, theme, window),
            );
        }
        let footer = self.quick_fix_footer(cx);
        width = width.max(
            px(2. * m.quick_fix_footer_pad_x)
                + text_width(&footer, crate::theme::UI_LABEL_WEIGHT, font, theme, window),
        );
        let width = width + px(2.);
        let header = if popup.header.is_some() {
            m.quick_fix_header_height + 1.
        } else {
            0.
        };
        let height = 2.
            + header
            + 2. * m.quick_fix_list_pad_y
            + popup.items.len() as f32 * m.quick_fix_row
            + m.quick_fix_footer_height;
        (width, px(height))
    }

    fn quick_fix_footer(&self, cx: &App) -> String {
        match crate::keymap::hint_for(cx, "show-quick-fixes-preview") {
            Some(chord) => format!("Preview fix {chord}"),
            None => "Preview fix".to_string(),
        }
    }

    pub(super) fn render_quick_fixes(
        &mut self,
        theme: &Theme,
        m: &Metrics,
        bounds: Bounds<Pixels>,
        lh: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (width, height) = self.quick_fix_size(theme, m, window, cx);
        let anchor = self.smart.quick_fixes.as_ref().expect("open").anchor;
        // Under the row at the char's left; over the row when there is no
        // room under it.
        let (mut x, mut y, row_top) = match anchor {
            FixAnchor::Char(offset) => {
                let b = self.char_bounds(offset, true, window, cx);
                (b.origin.x, b.origin.y + lh, b.origin.y)
            }
            FixAnchor::At(p) => (p.x, p.y, p.y),
        };
        let mut flipped = false;
        if y + height > bounds.size.height && row_top - height >= px(0.) {
            y = row_top - height;
            flipped = true;
        }
        // Inside the window, not only the editor: the chevron's popup ends
        // at the window's edge (`f-chev-menu.png`).
        let right = window.viewport_size().width - bounds.origin.x - px(1.);
        x = x.min(right - width).max(px(0.));
        let beside = matches!(anchor, FixAnchor::At(_));
        let footer: SharedString = self.quick_fix_footer(cx).into();
        let editor_font = theme.mono_font.clone();
        let font_size = self.tm.font_size;
        let shown = preview_shown(cx);
        let entity = cx.entity();
        let popup = self.smart.quick_fixes.as_ref().expect("open");
        let selected = popup.selected;
        let header = popup.header.clone().map(|(severity, message)| {
            div()
                .h(px(m.quick_fix_header_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(px(m.quick_fix_header_pad_left))
                .pr(px(m.quick_fix_header_pad_right))
                .gap(px(m.problem_hover_text_gap))
                .child(severity_icon(severity, true, theme, m))
                .child(
                    div()
                        .whitespace_nowrap()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(SharedString::from(message)),
                )
        });
        let rows: Vec<AnyElement> = popup
            .items
            .iter()
            .enumerate()
            .map(|(ix, (title, enabled))| {
                let enabled = *enabled;
                let entity = entity.clone();
                div()
                    .id(ElementId::NamedInteger("quick-fix".into(), ix as u64))
                    .h(px(m.quick_fix_row))
                    .flex_shrink_0()
                    .py(px(m.quick_fix_row_inset))
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .px(px(m.quick_fix_row_pad_x))
                            .rounded(px(m.popup_row_radius))
                            .whitespace_nowrap()
                            .when(ix == selected, |d| d.bg(theme.list_bg_focused))
                            .when(ix != selected && enabled, |d| {
                                d.hover(|s| s.bg(theme.list_bg_hovered))
                            })
                            .text_color(if enabled {
                                theme.popup_text
                            } else {
                                theme.text_tertiary
                            })
                            .child(SharedString::from(title.clone())),
                    )
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(popup) = this.smart.quick_fixes.take() {
                                this.apply_quick_fix(popup.source, ix, enabled, cx);
                            }
                        });
                    })
                    .into_any_element()
            })
            .collect();
        let preview = popup
            .previews
            .get(selected)
            .cloned()
            .flatten()
            .filter(|lines| shown && !lines.is_empty());
        let card = div()
            .id("quick-fixes")
            .absolute()
            .left(x)
            .top(y)
            .w(width)
            .occlude()
            .map(|d| theme.ui_text(d))
            .text_color(theme.popup_text)
            .rounded(px(m.popup_radius))
            .border_1()
            .border_color(theme.popup_border)
            .bg(theme.popup_bg)
            .shadow(shadow(theme, m))
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(header)
            .when(popup.header.is_some(), |d| {
                d.child(div().h(px(1.)).flex_shrink_0().bg(theme.popup_separator))
            })
            .child(
                div()
                    .px(px(m.quick_fix_list_pad_x))
                    .py(px(m.quick_fix_list_pad_y))
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .child(
                div()
                    .h(px(m.quick_fix_footer_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px(px(m.quick_fix_footer_pad_x))
                    .bg(theme.popup_footer_bg)
                    .text_color(theme.popup_footer_text)
                    .whitespace_nowrap()
                    .child(footer),
            )
            .into_any_element();
        let mut out = vec![card];
        if let Some(lines) = preview {
            let ph = px(2. + 2. * m.quick_fix_preview_pad_y) + lh * lines.len() as f32;
            let gap = px(m.quick_fix_preview_gap);
            // The chevron's popup has its preview at its left, 10 under its
            // top (`f-chev-menu.png`: 190 for a popup at 181; estimate
            // for its width, mostly hidden there under the popup).
            let (px_, py) = if beside && x - width >= px(0.) {
                (x - width, y + gap)
            } else if !flipped && y + height + gap + ph <= bounds.size.height {
                (x, y + height + gap)
            } else {
                (x, (y - gap - ph).max(px(0.)))
            };
            let digits = lines
                .iter()
                .filter(|l| !l.heading)
                .map(|l| l.number.to_string().len())
                .max()
                .unwrap_or(1);
            let number_w = self.space_px * digits as f32;
            let rows: Vec<AnyElement> = lines
                .into_iter()
                .map(|line| {
                    // A file's name or what the edit does to a file, in the
                    // UI's face and secondary colour (estimate).
                    if line.heading {
                        return div()
                            .h(lh)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .map(|d| theme.ui_text(d))
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(line.text.clone()))
                            .into_any_element();
                    }
                    div()
                        .h(lh)
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .child(
                            div()
                                .w(number_w)
                                .flex_shrink_0()
                                .text_color(theme.line_number)
                                .child(SharedString::from(line.number.to_string())),
                        )
                        .child(div().w(px(m.quick_fix_preview_number_gap)).flex_shrink_0())
                        .children(preview_segments(&line, theme, lh))
                        .into_any_element()
                })
                .collect();
            out.push(
                div()
                    .id("quick-fix-preview")
                    .absolute()
                    .left(px_)
                    .top(py)
                    .w(width)
                    .occlude()
                    .font_family(editor_font)
                    .text_size(px(font_size))
                    .text_color(theme.text_primary)
                    .rounded(px(m.popup_radius))
                    .border_1()
                    .border_color(theme.popup_border)
                    .bg(theme.popup_bg)
                    .shadow(shadow(theme, m))
                    .overflow_hidden()
                    .px(px(m.quick_fix_preview_pad_x))
                    .py(px(m.quick_fix_preview_pad_y))
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element(),
            );
        }
        out
    }

    // ---- the tui skin ------------------------------------------------------------

    /// The popup as a box of cells under the caret's row: the problem as its
    /// title, a row per fix (the selected filled), the footer's words on
    /// the bottom edge; the preview a second box under it.
    pub(super) fn render_quick_fixes_tui(
        &mut self,
        theme: &Theme,
        m: Metrics,
        bounds: Bounds<Pixels>,
        cell: Cell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let anchor = self.smart.quick_fixes.as_ref().expect("open").anchor;
        let (ax, ay) = match anchor {
            FixAnchor::Char(offset) => {
                let b = self.char_bounds(offset, true, window, cx);
                (b.origin.x, b.origin.y + px(cell.h))
            }
            FixAnchor::At(p) => (p.x, p.y),
        };
        let footer = self.quick_fix_footer(cx);
        let shown = preview_shown(cx);
        let entity = cx.entity();
        let popup = self.smart.quick_fixes.as_ref().expect("open");
        let all_cols = Cell::fit(bounds.size.width, cell.w);
        let all_rows = Cell::fit(bounds.size.height, cell.h);
        let title = popup
            .header
            .as_ref()
            .map(|(s, msg)| (severity_glyph_text(*s), msg.clone()));
        let widest = popup
            .items
            .iter()
            .map(|(t, _)| Cell::text_cols(t) + 2)
            .chain(
                title
                    .as_ref()
                    .map(|(g, t)| Cell::text_cols(t) + Cell::text_cols(g) + 3),
            )
            .chain(std::iter::once(Cell::text_cols(&footer) + 2))
            .max()
            .unwrap_or(10);
        let cols = (widest + 2).clamp(12, all_cols.max(12));
        let rows = (popup.items.len() + 2).min(all_rows.max(3));
        let x = skin::floor_to(
            ax.min(cell.cols(all_cols.saturating_sub(cols))).max(px(0.)),
            cell.w,
        );
        let mut y = skin::floor_to(ay, cell.h);
        if y + cell.rows(rows) > bounds.size.height {
            y = (ay - px(cell.h) - cell.rows(rows)).max(px(0.));
        }
        let selected = popup.selected;
        let body_rows: Vec<AnyElement> = popup
            .items
            .iter()
            .enumerate()
            .map(|(ix, (t, enabled))| {
                let enabled = *enabled;
                let entity = entity.clone();
                div()
                    .id(ElementId::NamedInteger("quick-fix".into(), ix as u64))
                    .h(px(cell.h))
                    .w_full()
                    .px(px(cell.w))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .when(ix == selected, |d| d.bg(theme.list_bg_focused))
                    .text_color(if enabled {
                        theme.popup_text
                    } else {
                        theme.text_tertiary
                    })
                    .child(SharedString::from(t.clone()))
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            if let Some(popup) = this.smart.quick_fixes.take() {
                                this.apply_quick_fix(popup.source, ix, enabled, cx);
                            }
                        });
                    })
                    .into_any_element()
            })
            .collect();
        let mut strip = Vec::new();
        if let Some((glyph, msg)) = title {
            strip.push(skin::title(format!("{glyph} {msg}"), theme.popup_text));
        }
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .children(body_rows)
            .into_any_element();
        let b = skin::boxed(
            cell,
            cols,
            rows,
            strip,
            Vec::new(),
            body,
            theme.popup_bg,
            theme.border,
            theme,
            m,
        )
        .child(
            div()
                .absolute()
                .top(cell.rows(rows - 1))
                .left(cell.cols(2))
                .h(px(cell.h))
                .bg(theme.popup_bg)
                .text_color(theme.text_tertiary)
                .whitespace_nowrap()
                .child(SharedString::from(format!(" {footer} "))),
        );
        let mut out = vec![div()
            .id("quick-fixes")
            .absolute()
            .left(x)
            .top(y)
            .occlude()
            .child(b)
            .into_any_element()];
        let preview = popup
            .previews
            .get(selected)
            .cloned()
            .flatten()
            .filter(|l| shown && !l.is_empty());
        if let Some(lines) = preview {
            let digits = lines
                .iter()
                .filter(|l| !l.heading)
                .map(|l| l.number.to_string().len())
                .max()
                .unwrap_or(1);
            let prow = (lines.len() + 2).min(all_rows.max(3));
            let py = if y + cell.rows(rows + prow) <= bounds.size.height {
                y + cell.rows(rows)
            } else {
                (y - cell.rows(prow)).max(px(0.))
            };
            let lh = px(cell.h);
            let rows_el: Vec<AnyElement> = lines
                .iter()
                .map(|line| {
                    // A heading: `── Lib.cs` in the secondary colour.
                    if line.heading {
                        return div()
                            .h(lh)
                            .px(px(cell.w))
                            .flex()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(format!("── {}", line.text)))
                            .into_any_element();
                    }
                    div()
                        .h(lh)
                        .px(px(cell.w))
                        .flex()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .child(
                            div()
                                .w(cell.cols(digits + 1))
                                .flex_shrink_0()
                                .text_color(theme.line_number)
                                .child(SharedString::from(line.number.to_string())),
                        )
                        .children(preview_segments(line, theme, lh))
                        .into_any_element()
                })
                .collect();
            let body = div()
                .size_full()
                .flex()
                .flex_col()
                .children(rows_el)
                .into_any_element();
            out.push(
                div()
                    .absolute()
                    .left(x)
                    .top(py)
                    .occlude()
                    .child(skin::boxed(
                        cell,
                        cols,
                        prow,
                        Vec::new(),
                        Vec::new(),
                        body,
                        theme.popup_bg,
                        theme.border,
                        theme,
                        m,
                    ))
                    .into_any_element(),
            );
        }
        out
    }
}

/// A preview line's text in runs, the marked ones washed (the line's
/// height, the chars' width).
fn preview_segments(line: &PreviewLine, theme: &Theme, lh: Pixels) -> Vec<AnyElement> {
    let chars: Vec<char> = line.text.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    let piece = |from: usize, to: usize, wash: Option<Hsla>| {
        let text: String = chars[from..to].iter().collect();
        div()
            .h(lh)
            .flex()
            .items_center()
            .flex_shrink_0()
            .when_some(wash, |d, c| d.bg(c))
            .child(SharedString::from(text))
            .into_any_element()
    };
    for (range, mark) in &line.spans {
        let (start, end) = (range.start.min(chars.len()), range.end.min(chars.len()));
        if start > at {
            out.push(piece(at, start, None));
        }
        if end > start {
            out.push(piece(start, end, Some(theme.fixes.mark(*mark))));
        }
        at = end.max(at);
    }
    if at < chars.len() {
        out.push(piece(at, chars.len(), None));
    }
    out
}
