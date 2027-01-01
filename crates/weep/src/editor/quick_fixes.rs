//! Keyboard and pointer actions, the list of fixes and its edit preview.

mod layout;
use super::problems::{one_line, severity_glyph_text, severity_icon, shadow, text_width};
use super::smart::Fix;
use super::{EditorEvent, EditorView};
use crate::actions::ShowQuickFixesPreview;
use crate::document::Severity;
use crate::list::{self, Move};
use crate::skin::{self, Cell};
use crate::theme::{Metrics, Theme};
use gpui::{
    deferred, div, point, prelude::*, px, size, AnyElement, App, Bounds, ElementId, FontWeight,
    Global, Hsla, Pixels, Point, ScrollHandle, SharedString, Window,
};
use layout::FixLayout;
use weep_lsp::preview::PreviewLine;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixRequest {
    serial: u64,
    version: u64,
}

/// Whose fixes a popup lists: the actions at the caret (Alt+Enter), or a
/// problem's (its card's chevron, the hover's "All fixes...").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixSource {
    Caret(FixRequest),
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
    page: usize,
    scroll: ScrollHandle,
    anchor: FixAnchor,
    pub(super) source: FixSource,
    actions: Vec<Fix>,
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

fn fix_row(items: &[(String, bool)], selected: usize, mv: Move, page: usize) -> Option<usize> {
    let enabled = |&i: &usize| items[i].1;
    let n = items.len();
    match mv {
        Move::Up => (0..selected).rev().chain((selected..n).rev()).find(enabled),
        Move::Down => (selected + 1..n).chain(0..=selected).find(enabled),
        _ => {
            let at = list::step(Some(selected), n, mv, page)?;
            let mut up = (0..=at).rev();
            let mut down = at..n;
            if matches!(mv, Move::PageUp | Move::Home) {
                up.find(enabled).or_else(|| down.find(enabled))
            } else {
                down.find(enabled).or_else(|| up.find(enabled))
            }
        }
    }
}

impl QuickFixPopup {
    pub(super) fn new(
        header: Option<(Severity, String)>,
        items: Vec<(String, bool)>,
        anchor: FixAnchor,
        source: FixSource,
    ) -> Option<Self> {
        if items.is_empty() {
            return None;
        }
        let selected = items.iter().position(|(_, enabled)| *enabled).unwrap_or(0);
        let n = items.len();
        Some(Self {
            header,
            items,
            selected,
            page: 0,
            scroll: ScrollHandle::new(),
            anchor,
            source,
            actions: Vec::new(),
            previews: vec![None; n],
            asked: vec![false; n],
        })
    }

    fn set_page(&mut self, page: usize) {
        if self.page != page {
            self.page = page;
            self.scroll.scroll_to_item(self.selected);
        }
    }
}

impl EditorView {
    pub fn begin_quick_fixes(&mut self, cx: &mut Context<Self>) -> FixRequest {
        self.close_quick_fixes(cx);
        self.fix_request(cx)
    }

    pub fn fix_request(&self, cx: &App) -> FixRequest {
        FixRequest {
            serial: self.smart.fix_serial,
            version: self.version(cx),
        }
    }

    pub fn show_caret_fixes(
        &mut self,
        request: FixRequest,
        header: Option<(Severity, String)>,
        caret: usize,
        actions: Vec<Fix>,
        cx: &mut Context<Self>,
    ) {
        let items = actions.iter().map(|f| (f.title(), f.enabled())).collect();
        let popup = QuickFixPopup::new(
            header,
            items,
            FixAnchor::Char(caret),
            FixSource::Caret(request),
        )
        .map(|mut p| {
            p.actions = actions;
            p
        });
        self.show_quick_fixes(popup, cx);
    }

    pub fn caret_fix(&mut self, request: FixRequest, item: usize, cx: &App) -> Option<&mut Fix> {
        if self.fix_request(cx) != request {
            return None;
        }
        let popup = self.smart.quick_fixes.as_mut()?;
        popup.actions.get_mut(item)
    }

    pub(super) fn show_quick_fixes(
        &mut self,
        popup: Option<QuickFixPopup>,
        cx: &mut Context<Self>,
    ) {
        if !matches!(popup.as_ref().map(|p| p.source), Some(FixSource::Caret(_))) {
            self.smart.dismiss_quick_fixes();
        }
        self.smart.quick_fixes = popup;
        if self.quick_fixes_open() {
            self.hide_problem_hover();
            self.smart.completion = None;
            self.smart.hover = None;
            self.ask_quick_fix_preview(cx);
        }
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
        let popup = QuickFixPopup::new(header, items, anchor, FixSource::Problem(ix));
        self.show_quick_fixes(popup, cx);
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
        if self.smart.dismiss_quick_fixes() {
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
        if !popup.items[item].1 || popup.asked[item] {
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

    pub(super) fn quick_fix_step(&mut self, mv: Move, cx: &mut Context<Self>) -> bool {
        let Some(popup) = self.smart.quick_fixes.as_mut() else {
            return false;
        };
        if let Some(next) = fix_row(&popup.items, popup.selected, mv, popup.page) {
            popup.selected = next;
            popup.scroll.scroll_to_item(next);
            self.ask_quick_fix_preview(cx);
            cx.notify();
        }
        true
    }

    pub(super) fn quick_fix_accept(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(popup) = &self.smart.quick_fixes else {
            return false;
        };
        self.apply_quick_fix(popup.selected, cx);
        true
    }

    fn apply_quick_fix(&mut self, item: usize, cx: &mut Context<Self>) {
        let Some(popup) = &self.smart.quick_fixes else {
            return;
        };
        if !popup.items.get(item).is_some_and(|(_, enabled)| *enabled) {
            return;
        }
        match popup.source {
            FixSource::Caret(request) => {
                if let Some(action) = self.caret_fix(request, item, cx).cloned() {
                    cx.emit(EditorEvent::ApplyQuickFix(Box::new(action)));
                }
            }
            FixSource::Spelling => self.apply_spelling_fix(item, cx),
            FixSource::Problem(problem) => self.apply_problem_fix(problem, item, cx),
        }
        self.smart.dismiss_quick_fixes();
        cx.notify();
    }

    pub(super) fn toggle_quick_fixes_preview(
        &mut self,
        _: &ShowQuickFixesPreview,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_global(QuickFixPreviewHidden(preview_shown(cx)));
        self.ask_quick_fix_preview(cx);
        cx.notify();
    }

    // ---- the Fleet skin ----------------------------------------------------------

    fn quick_fix_width(&self, footer: &str, theme: &Theme, m: &Metrics, window: &Window) -> Pixels {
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
        width = width.max(
            px(2. * m.quick_fix_footer_pad_x)
                + text_width(footer, crate::theme::UI_LABEL_WEIGHT, font, theme, window),
        );
        width + px(2.)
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
        let footer = self.quick_fix_footer(cx);
        let width = self.quick_fix_width(&footer, theme, m, window);
        let anchor = match self.smart.quick_fixes.as_ref().expect("open").anchor {
            FixAnchor::Char(offset) => self.char_bounds(offset, true, window, cx),
            FixAnchor::At(p) => Bounds::new(p, size(px(0.), px(0.))),
        };
        let viewport = window.viewport_size();
        let margin = px(m.island_margin);
        let view = Bounds::new(
            point(margin - bounds.left(), margin - bounds.top()),
            size(viewport.width - margin * 2., viewport.height - margin * 2.),
        );
        let popup = self.smart.quick_fixes.as_mut().expect("open");
        let layout = FixLayout::place(
            view,
            anchor,
            width,
            popup.items.len(),
            popup.header.is_some(),
            m,
        );
        popup.set_page(layout.page);
        let clipped = layout.menu.size.width < width;
        let editor_font = theme.mono_font.clone();
        let font_size = self.tm.font_size;
        let shown = preview_shown(cx);
        let entity = cx.entity();
        let selected = popup.selected;
        let header = popup.header.clone().map(|(severity, message)| {
            div()
                .h(px(m.quick_fix_header_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(px(m.quick_fix_header_pad_left))
                .pr(px(m.quick_fix_header_pad_left))
                .gap(px(m.problem_hover_text_gap))
                .child(severity_icon(severity, true, theme, m))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(crate::label::fitted(message.clone())),
                )
                .id("quick-fix-header")
                .when(clipped, |d| {
                    d.tooltip(crate::tooltip::Tooltip::in_menu(message))
                })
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
                            .child(crate::label::fitted(title.clone())),
                    )
                    .when(clipped, |d| {
                        d.tooltip(crate::tooltip::Tooltip::in_menu(title.clone()))
                    })
                    .when(enabled, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| this.apply_quick_fix(ix, cx));
                        })
                    })
                    .into_any_element()
            })
            .collect();
        let preview = popup
            .previews
            .get(selected)
            .and_then(Option::as_ref)
            .filter(|lines| shown && !lines.is_empty());
        let card = div()
            .id("quick-fixes")
            .absolute()
            .left(layout.menu.left())
            .top(layout.menu.top())
            .w(layout.menu.size.width)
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
                crate::scrollbar::popup_list(
                    div()
                        .id("quick-fix-rows")
                        .h(px(m.quick_fix_row * layout.page as f32))
                        .px(px(m.quick_fix_list_pad_x))
                        .flex()
                        .flex_col()
                        .children(rows),
                    "quick-fix-scrollbar",
                    &popup.scroll,
                    theme,
                    m,
                )
                .my(px(m.quick_fix_list_pad_y)),
            )
            .child(
                div()
                    .id("quick-fix-toggle-preview")
                    .cursor_pointer()
                    .hover(|style| style.text_color(theme.popup_text))
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_quick_fixes_preview(&ShowQuickFixesPreview, window, cx);
                    }))
                    .h(px(m.quick_fix_footer_height))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .px(px(m.quick_fix_footer_pad_x))
                    .bg(theme.popup_footer_bg)
                    .text_color(theme.popup_footer_text)
                    .whitespace_nowrap()
                    .child(div().min_w_0().flex_1().child(crate::label::fitted(footer)))
                    .when(popup.items.len() > layout.page, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .ml(px(m.quick_fix_row_pad_x))
                                .child(format!("{}/{}", selected + 1, popup.items.len())),
                        )
                    }),
            );
        let mut out = vec![deferred(card).with_priority(1).into_any_element()];
        if let Some(lines) = preview {
            let frame = px(2. + 2. * m.quick_fix_preview_pad_y);
            let ph = frame + lh * lines.len() as f32;
            let digits = lines
                .iter()
                .filter(|l| !l.heading)
                .map(|l| l.number.to_string().len())
                .max()
                .unwrap_or(1);
            let number_w = self.space_px * digits as f32;
            let columns = lines
                .iter()
                .map(|line| line.text.chars().count())
                .max()
                .unwrap_or(0);
            let content_w =
                number_w + px(m.quick_fix_preview_number_gap) + self.space_px * columns as f32;
            let desired = size(
                content_w.ceil() + px(2. + 2. * m.quick_fix_preview_pad_x),
                ph,
            );
            let Some(rect) = layout.preview(desired, frame + lh, px(m.quick_fix_preview_gap))
            else {
                return out;
            };
            let rows: Vec<AnyElement> = lines
                .iter()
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
                        .w(content_w)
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
                        .children(preview_segments(line, theme, lh))
                        .into_any_element()
                })
                .collect();
            out.push(
                deferred(
                    div()
                        .id(ElementId::NamedInteger(
                            "quick-fix-preview".into(),
                            selected as u64,
                        ))
                        .absolute()
                        .left(rect.left())
                        .top(rect.top())
                        .w(rect.size.width)
                        .h(rect.size.height)
                        .occlude()
                        .font_family(editor_font)
                        .text_size(px(font_size))
                        .text_color(theme.text_primary)
                        .rounded(px(m.popup_radius))
                        .border_1()
                        .border_color(theme.popup_border)
                        .bg(theme.popup_bg)
                        .shadow(shadow(theme, m))
                        .overflow_scroll()
                        .px(px(m.quick_fix_preview_pad_x))
                        .py(px(m.quick_fix_preview_pad_y))
                        .flex()
                        .flex_col()
                        .children(rows),
                )
                .with_priority(1)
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
        let popup = self.smart.quick_fixes.as_mut().expect("open");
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
        popup.set_page(rows - 2);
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
                    .flex_shrink_0()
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
                    .when(enabled, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            entity.update(cx, |this, cx| this.apply_quick_fix(ix, cx));
                        })
                    })
                    .into_any_element()
            })
            .collect();
        let mut strip = Vec::new();
        if let Some((glyph, msg)) = title {
            strip.push(skin::title(format!("{glyph} {msg}"), theme.popup_text));
        }
        let body = div()
            .id("quick-fix-tui-rows")
            .overflow_y_scroll()
            .track_scroll(&popup.scroll)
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
            .and_then(Option::as_ref)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_keys_skip_unavailable_actions_and_keep_pages_within_the_list() {
        let rows = [false, true, true, false, false, true, false];
        let items: Vec<_> = rows.map(|ok| (String::new(), ok)).into();
        assert_eq!(fix_row(&items, 1, Move::Up, 3), Some(5));
        assert_eq!(fix_row(&items, 5, Move::Down, 3), Some(1));
        assert_eq!(fix_row(&items, 1, Move::PageDown, 3), Some(5));
        assert_eq!(fix_row(&items, 5, Move::PageUp, 3), Some(2));
        assert_eq!(fix_row(&items, 5, Move::PageDown, 3), Some(5));
        assert_eq!(fix_row(&items[..1], 0, Move::Down, 3), None);
    }
}
