//! Fleet's tooltip: `tooltip.background` with 13 px text on an
//! 18 px line, an optional second line (a shortcut, a path) in
//! `tooltip.text.secondary`; measured in batch 3 (`docs/fleet-probe.md`).

use crate::theme::{Metrics, Theme};
use gpui::{
    div, point, prelude::*, px, AnyView, App, BoxShadow, Context, Pixels, Point, Render,
    SharedString, Window,
};

#[derive(Clone)]
enum Layout {
    Text,
    Path,
    Action(Option<SharedString>),
    Truncated(SharedString),
    Detail(SharedString),
    Menu,
}

impl Layout {
    fn suffix(&self) -> Option<SharedString> {
        match self {
            Self::Action(key) => key.clone(),
            Self::Truncated(detail) => Some(detail.clone()),
            _ => None,
        }
    }

    fn detail(&self) -> Option<SharedString> {
        match self {
            Self::Detail(detail) => Some(detail.clone()),
            _ => None,
        }
    }
}

pub struct Tooltip {
    title: SharedString,
    /// The pointer when the tooltip was asked for: gpui places the view
    /// there, and the tui skin moves its cells onto the window's grid.
    pointer: Point<Pixels>,
    layout: Layout,
}

impl Tooltip {
    pub fn action(id: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView {
        move |window, cx| {
            let title = crate::keymap::action_title(id).into();
            let key = crate::keymap::hint_for(cx, id).map(SharedString::from);
            Self::label(title, Layout::Action(key))(window, cx)
        }
    }

    pub fn text(title: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(title.into(), Layout::Text)
    }

    pub fn path(path: String) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(path.into(), Layout::Path)
    }

    fn label(title: SharedString, layout: Layout) -> impl Fn(&mut Window, &mut App) -> AnyView {
        move |window, cx| {
            let pointer = window.mouse_position();
            cx.new(|_| Tooltip {
                title: title.clone(),
                pointer,
                layout: layout.clone(),
            })
            .into()
        }
    }

    /// One line: the action's name, then its chord dimmed (the problems
    /// widget's tooltips).
    pub fn with_shortcut(
        title: impl Into<SharedString>,
        shortcut: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(title.into(), Layout::Action(Some(shortcut.into())))
    }

    /// One line over a menu's row (M10 branch-menu lane, more-01: the
    /// branch row's "Checkout 'feature'").
    pub fn in_menu(title: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(title.into(), Layout::Menu)
    }

    /// Two lines: the action's name and its shortcut, Fleet's toolbar tooltip.
    pub fn with_detail(
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(title.into(), Layout::Detail(detail.into()))
    }

    /// One line: the name, then the detail dimmed, cut with an ellipsis
    /// (Fleet's terminal tab: "Terminal zsh /tmp/claude-1000/-home-…", a box
    /// 403.5 wide, M10 editor forms, `terminal-linux`).
    pub fn one_line(
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView {
        Self::label(title.into(), Layout::Truncated(detail.into()))
    }

    /// The tooltip in the tui skin (`docs/tui-skin.md`, Tooltips), on whole
    /// cells of the window's grid next to the pointer's target: one line is
    /// a row of cells on `tooltip.background` with a cell of margin each
    /// side and no frame; two lines are a box.
    fn render_tui(&self, window: &Window, cx: &App) -> gpui::AnyElement {
        use crate::skin::{self, Cell};
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let line = |title: SharedString, shortcut: Option<SharedString>| {
            div()
                .h(px(cell.h))
                .flex()
                .whitespace_nowrap()
                .text_color(theme.tooltip_text)
                .child(title)
                .children(shortcut.map(|s| {
                    div()
                        .pl(cell.cols(2))
                        .text_color(theme.tooltip_text_secondary)
                        .child(s)
                }))
        };
        let suffix = self.layout.suffix();
        let first = Cell::text_cols(&self.title)
            + suffix.as_ref().map(|s| 2 + Cell::text_cols(s)).unwrap_or(0);
        let viewport = window.viewport_size();
        // As many cells of text as the Fleet skin's widest box or the
        // window takes.
        let most = Cell::fit(px(m.tooltip_max_width), cell.w)
            .min(Cell::fit(viewport.width, cell.w))
            .saturating_sub(4)
            .max(1);
        let (content, cols, rows) = match self.layout.detail() {
            // The whole text on as many rows as it takes, in the box of
            // several lines.
            None if matches!(self.layout, Layout::Text | Layout::Path) && first > most => {
                let lines = skin::wrap(&self.title, most);
                let cols = lines.iter().map(|l| Cell::text_cols(l)).max().unwrap_or(0) + 4;
                let rows = lines.len() + 2;
                let body = div()
                    .size_full()
                    .px(px(cell.w))
                    .flex()
                    .flex_col()
                    .children(lines.into_iter().map(|l| line(l.into(), None)))
                    .into_any_element();
                let boxed = skin::boxed(
                    cell,
                    cols,
                    rows,
                    Vec::new(),
                    Vec::new(),
                    body,
                    theme.tooltip_bg,
                    theme.tooltip_text_secondary,
                    &theme,
                    m,
                );
                (boxed.into_any_element(), cols, rows)
            }
            None => (
                line(self.title.clone(), suffix)
                    .w(cell.cols(first + 2))
                    .px(px(cell.w))
                    .bg(theme.tooltip_bg)
                    .font_family(theme.mono_font.clone())
                    .text_size(px(cell.font_size))
                    .line_height(px(cell.h))
                    .into_any_element(),
                first + 2,
                1,
            ),
            Some(detail) => {
                let cols = first.max(Cell::text_cols(&detail)) + 4;
                let body = div()
                    .size_full()
                    .px(px(cell.w))
                    .flex()
                    .flex_col()
                    .child(line(self.title.clone(), suffix))
                    .child(
                        div()
                            .h(px(cell.h))
                            .whitespace_nowrap()
                            .text_color(theme.tooltip_text_secondary)
                            .child(detail),
                    )
                    .into_any_element();
                let boxed = skin::boxed(
                    cell,
                    cols,
                    4,
                    Vec::new(),
                    Vec::new(),
                    body,
                    theme.tooltip_bg,
                    theme.tooltip_text_secondary,
                    &theme,
                    m,
                );
                (boxed.into_any_element(), cols, 4)
            }
        };
        let size = gpui::size(cell.cols(cols), cell.rows(rows));
        let at = tui_place(self.pointer, size, viewport, cell, m.tooltip_offset_y);
        let origin = gpui_origin(self.pointer, size, viewport);
        // The view is the tooltip's size, so gpui's placement is known; the
        // cells are laid where they belong from there.
        div()
            .w(size.width)
            .h(size.height)
            .child(
                div()
                    .absolute()
                    .left(at.x - origin.x)
                    .top(at.y - origin.y)
                    .child(content),
            )
            .into_any_element()
    }
}

/// Where a tooltip of `size` sits in the tui skin: from the pointer's
/// column, on the first row at least `gap` below the pointer (Fleet's
/// offset), else ending on the row above the pointer's; inside the window
/// and on whole cells of its grid.
fn tui_place(
    pointer: Point<Pixels>,
    size: gpui::Size<Pixels>,
    viewport: gpui::Size<Pixels>,
    cell: crate::skin::Cell,
    gap: f32,
) -> Point<Pixels> {
    use crate::skin::Cell;
    let all_cols = Cell::fit(viewport.width, cell.w);
    let all_rows = Cell::fit(viewport.height, cell.h);
    let cols = Cell::fit(size.width, cell.w);
    let rows = Cell::fit(size.height, cell.h);
    let x = f32::from(pointer.x).max(0.);
    let y = f32::from(pointer.y).max(0.);
    let col = ((x / cell.w).floor() as usize).min(all_cols.saturating_sub(cols));
    let below = ((y + gap) / cell.h).ceil() as usize;
    let row = if below + rows <= all_rows {
        below
    } else {
        ((y / cell.h).floor() as usize).saturating_sub(rows)
    };
    point(cell.cols(col), cell.rows(row))
}

/// Where gpui puts a tooltip view of `size` asked for at `pointer`
/// (`Window::prepaint_tooltip`): a pixel past the pointer, flipped to its
/// other side where the window ends.
fn gpui_origin(
    pointer: Point<Pixels>,
    size: gpui::Size<Pixels>,
    viewport: gpui::Size<Pixels>,
) -> Point<Pixels> {
    let axis = |p: Pixels, extent: Pixels, end: Pixels| {
        let start = p + px(1.);
        if start + extent <= end {
            start
        } else if p - extent - px(1.) >= px(0.) {
            p - extent - px(1.)
        } else {
            px(0.)
        }
    };
    point(
        axis(pointer.x, size.width, viewport.width),
        axis(pointer.y, size.height, viewport.height),
    )
}

/// Set while a context menu is open: tooltips draw nothing then, as in
/// Fleet, where the row a menu was opened on shows no tooltip over the menu
/// (debug-rest replay: the Breakpoints tool row's tooltip covered its menu).
pub struct MenuShown(pub bool);

impl gpui::Global for MenuShown {}

pub(crate) fn menu_shown(cx: &App) -> bool {
    cx.try_global::<MenuShown>().is_some_and(|menu| menu.0)
}

fn path_parts(path: &str, separator: char) -> (String, Vec<std::ops::Range<usize>>) {
    let mut label = String::with_capacity(path.len());
    let mut ranges = Vec::new();
    for ch in path.chars() {
        if ch == separator {
            if !label.is_empty() && !label.ends_with(separator) {
                label.push('\u{202f}');
            }
            let start = label.len();
            label.push(ch);
            ranges.push(start..label.len());
        } else {
            if label.ends_with(separator) {
                label.push('\u{200a}');
            }
            label.push(ch);
        }
    }
    (label, ranges)
}

fn path_label(path: &str, theme: &Theme) -> gpui::StyledText {
    let (label, ranges) = path_parts(path, std::path::MAIN_SEPARATOR);
    let muted = gpui::HighlightStyle {
        color: Some(theme.tooltip_bg.blend(theme.tooltip_text_tertiary)),
        ..Default::default()
    };
    gpui::StyledText::new(label).with_highlights(ranges.into_iter().map(|range| (range, muted)))
}

impl Render for Tooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !matches!(self.layout, Layout::Menu) && menu_shown(cx) {
            return div().into_any_element();
        }
        if crate::skin::Skin::current(cx) == crate::skin::Skin::Tui {
            return self.render_tui(window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let width = match self.layout {
            Layout::Truncated(_) => m.tooltip_line_max_width,
            Layout::Path => m.tooltip_path_max_width,
            _ => m.tooltip_max_width,
        };
        let pad_y = if matches!(self.layout, Layout::Action(_)) {
            m.tooltip_action_pad_y
        } else {
            m.tooltip_pad_y
        };
        // gpui places the view's top-left at the pointer; Fleet's box starts 16 px
        // lower, so a transparent spacer leads.
        div()
            .flex()
            .flex_col()
            .child(div().h(px(m.tooltip_offset_y)))
            .child(
                div()
                    .max_w(px(width).min(window.viewport_size().width))
                    .px(px(m.tooltip_pad_x))
                    .py(px(pad_y))
                    .rounded(px(m.tooltip_radius))
                    .bg(theme.tooltip_bg)
                    .when(theme.tooltip_border.a > 0., |d| {
                        d.border_1().border_color(theme.tooltip_border)
                    })
                    .shadow(vec![BoxShadow {
                        color: theme.shadow_medium,
                        offset: gpui::point(px(0.), px(m.popup_shadow_offset_y)),
                        blur_radius: px(m.popup_shadow_blur),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .map(|d| theme.ui_text(d))
                    .line_height(px(m.tooltip_line))
                    .text_color(theme.tooltip_text)
                    .map(|d| match self.layout {
                        Layout::Text => d.child(self.title.clone()),
                        Layout::Path => d.child(path_label(&self.title, &theme)),
                        _ => d.child(
                            div()
                                .line_height(px(m.tooltip_line))
                                .flex()
                                .items_center()
                                .gap(px(m.tooltip_shortcut_gap))
                                .whitespace_nowrap()
                                .min_w_0()
                                .child(div().flex_shrink_0().child(self.title.clone()))
                                .children(self.layout.suffix().map(|s| {
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_color(theme.tooltip_text_secondary)
                                        .child(crate::label::fitted(s))
                                })),
                        ),
                    })
                    .children(self.layout.detail().map(|d| {
                        div()
                            .line_height(px(m.tooltip_line))
                            .text_color(theme.tooltip_text_secondary)
                            .child(d)
                    })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_paths_keep_names_and_mark_only_the_separators() {
        for (path, sep, expected) in [
            (
                r"C:\два слова\🍐.sql",
                '\\',
                "C:\u{202f}\\\u{200a}два слова\u{202f}\\\u{200a}🍐.sql",
            ),
            (
                r"\\host\share",
                '\\',
                "\\\\\u{200a}host\u{202f}\\\u{200a}share",
            ),
            ("/foo\\bar/é", '/', "/\u{200a}foo\\bar\u{202f}/\u{200a}é"),
            ("main.rs", '/', "main.rs"),
            ("/", '/', "/"),
        ] {
            let (label, ranges) = path_parts(path, sep);
            assert_eq!(label, expected);
            assert_eq!(ranges.len(), path.matches(sep).count());
            for range in ranges {
                assert_eq!(&label[range], sep.to_string());
            }
        }
    }
}
