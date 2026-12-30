//! An empty tool, as Fleet 1.48 draws one (twenty-fourth pass: the
//! Breakpoints tool without breakpoints, `rest8-fleet-bp-gutter-alt.png`,
//! and the Debug tool without a session, `rest13-fleet-after.png`): a 24 px
//! icon in `icon.primary`, the title (14.67 px semibold, `text.primary`),
//! the description wrapped in `text.tertiary` (measured (94,94,96), the
//! shot's rendering of `LightTint_35` over the island; `text.secondary`
//! would read about 135) and, when there is one, a secondary button in the
//! Debug tool's "Add Watch" form with its chord in
//! `button.secondary.text.hint`. The rows are left-aligned in a block
//! `metrics::EMPTY_TOOL_WIDTH` wide, the block centred in the tool's area
//! (the island under its tab row). Sizes are `metrics::EMPTY_TOOL_*` and
//! the empty panel's `EMPTY_PANEL_*` (`theme.rs`).
//!
//! The tui skin draws the same words as rows on the grid: the icon's glyph,
//! a blank row, the title in `text_primary`, the description in
//! `text_tertiary` wrapped on words at [`TUI_WIDTH`] cells (Fleet's lines),
//! then a blank row and `[ Run & Debug ⌘R ]` (the chord in
//! `button_secondary_text_hint`); the block left-aligned, [`TUI_WIDTH`]
//! cells wide (less on a narrow grid), centred on the tool's grid.

use crate::assets::icon;
use crate::label::wrapped;
use crate::skin::Cell;
use crate::theme::{metrics::EMPTY_PANEL_INSET, Metrics, Theme};
use gpui::{
    container_query, div, prelude::*, px, size, AnyElement, App, AvailableSpace, ElementId,
    FontWeight, SharedString, Window,
};
use std::rc::Rc;

/// What a click on the button does.
pub type OnClick = Rc<dyn Fn(&mut Window, &mut App)>;

/// The button under the description.
pub struct EmptyButton {
    pub id: &'static str,
    pub label: &'static str,
    /// The chord drawn after the label (the platform's spelling).
    pub chord: Option<String>,
    pub on_click: OnClick,
}

/// One empty tool's content; its description a literal, or words made at
/// run time (`D`: what the Docker tool was refused with).
pub struct EmptyState<D = &'static str> {
    /// The Fleet skin's icon (an `assets::icon` path).
    pub icon: &'static str,
    /// The tui skin's glyph for it.
    pub glyph: &'static str,
    pub title: &'static str,
    pub description: D,
    pub button: Option<EmptyButton>,
}

/// The tui block's width in cells: Fleet's description lines ("Click on
/// the line numbers in", "configuration to debug your") are 28 and 27
/// chars, so the words break where Fleet's do.
pub const TUI_WIDTH: usize = 28;

/// `text` broken on spaces into lines of at most `width` chars (a longer
/// word stands alone on its line).
pub fn wrap(text: &str, width: usize) -> Vec<String> {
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

/// The tui block on a grid of `cols` x `rows`: its width in cells and its
/// top-left cell, the block of `height` rows centred both ways.
pub fn tui_place(cols: usize, rows: usize, height: usize) -> (usize, usize, usize) {
    let width = TUI_WIDTH.min(cols.saturating_sub(2)).max(1);
    let left = cols.saturating_sub(width) / 2;
    let top = rows.saturating_sub(height) / 2;
    (width, left, top)
}

/// The button's text in the tui skin: `[ Run & Debug ⌘R ]`, as label and
/// chord.
fn tui_button_cols(label: &str, chord: Option<&str>) -> usize {
    Cell::text_cols(label) + chord.map_or(0, |c| Cell::text_cols(c) + 1) + 4
}

fn tool_width(width: f32, m: &Metrics) -> f32 {
    let inset = m.panel_pad_x.min(width * EMPTY_PANEL_INSET);
    (width - 2. * inset).min(m.empty_tool_width)
}

#[derive(Debug, PartialEq, Eq)]
enum Arrangement {
    WithIcon,
    TextFirst,
    ActionFirst,
}

impl Arrangement {
    fn button_gap(&self, m: &Metrics) -> f32 {
        match self {
            Self::ActionFirst => m.empty_tool_gap_title,
            Self::TextFirst | Self::WithIcon => m.empty_tool_gap_text,
        }
    }
}

fn arrangement(height: f32, content: f32, m: &Metrics) -> Arrangement {
    let room = height - m.empty_tool_drop;
    if room < content {
        Arrangement::ActionFirst
    } else if room < content + m.empty_panel_icon + m.empty_panel_gap_icon {
        Arrangement::TextFirst
    } else {
        Arrangement::WithIcon
    }
}

/// The Debug tool's "Add Watch" form: a 24 px `button.secondary`, 8 in
/// each side; the chord one Inter space after the label.
fn button_frame(b: &EmptyButton, theme: &Theme, m: &Metrics) -> gpui::Div {
    div()
        .min_w_0()
        .max_w_full()
        .min_h(px(m.button_height))
        .px(px(m.debug_add_watch_pad_x))
        .py(px((m.button_height - m.empty_panel_text_line) / 2.))
        .line_height(px(m.empty_panel_text_line))
        .flex()
        .flex_wrap()
        .items_center()
        .flex_shrink_0()
        .gap(px(m.run_popup_button_chord_gap))
        .rounded(px(m.button_radius))
        .bg(theme.button_secondary_bg)
        .text_color(theme.button_secondary_text)
        .cursor_pointer()
        .hover(|s| s.bg(theme.button_secondary_bg_hovered))
        .child(wrapped(b.label, None).max_w_full())
        .when_some(b.chord.clone(), |d, chord| {
            d.child(
                wrapped(SharedString::from(chord), None)
                    .max_w_full()
                    .text_color(theme.button_secondary_text_hint),
            )
        })
}

fn fleet_button(b: EmptyButton, theme: &Theme, m: &Metrics) -> gpui::Stateful<gpui::Div> {
    button_frame(&b, theme, m)
        .id(b.id)
        .active(|s| s.bg(theme.button_secondary_bg_pressed))
        .on_click(move |_, window, cx| (b.on_click)(window, cx))
}

impl<D: Into<SharedString>> EmptyState<D> {
    /// The Fleet skin: fills its parent and centres the block in it.
    pub fn fleet(self, theme: &Theme, m: &Metrics) -> AnyElement {
        self.fleet_with(Vec::new(), theme, m)
    }

    /// `fleet`, with `more` buttons in rows under the first (the Database
    /// tool's quick adds), the button's gap between them.
    pub fn fleet_with(self, more: Vec<EmptyButton>, theme: &Theme, m: &Metrics) -> AnyElement {
        let title = self.title;
        let description = self.description.into();
        let symbol = icon(self.icon, m.empty_panel_icon, theme.icon_primary);
        let primary = theme.text_primary;
        let tertiary = theme.text_tertiary;
        let (measure_button, button) = self
            .button
            .map(|b| (button_frame(&b, theme, m), fleet_button(b, theme, m)))
            .unzip();
        let more = (!more.is_empty()).then(|| {
            div()
                .mt(px(m.empty_tool_gap_text))
                .flex()
                .flex_wrap()
                .gap(px(m.empty_tool_gap_text))
                .children(more.into_iter().map(|b| fleet_button(b, theme, m)))
        });
        let m = *m;
        container_query(move |bounds, window, cx| {
            let width = px(tool_width(bounds.width.into(), &m));
            let message = || {
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(
                        wrapped(title, None)
                            .text_size(px(m.empty_tool_title_size))
                            .line_height(px(m.empty_panel_title_line))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(primary),
                    )
                    .child(
                        wrapped(description.clone(), None)
                            .mt(px(m.empty_tool_gap_title))
                            .line_height(px(m.empty_panel_text_line))
                            .text_color(tertiary),
                    )
            };
            let block = |gap| {
                div()
                    .w(width)
                    .flex()
                    .flex_col()
                    .items_start()
                    .text_size(gpui::rems(1.))
                    .gap(px(gap))
                    .child(message())
            };
            let mut content = block(m.empty_tool_gap_text)
                .children(measure_button)
                .into_any_element();
            let natural = content.layout_as_root(
                size(AvailableSpace::Definite(width), AvailableSpace::MaxContent),
                window,
                cx,
            );
            let layout = arrangement(bounds.height.into(), natural.height.into(), &m);
            let main = block(layout.button_gap(&m))
                .when(layout == Arrangement::ActionFirst, |d| d.flex_col_reverse())
                .children(button);
            let column = div()
                .my_auto()
                .w(width)
                .flex_shrink_0()
                .flex()
                .flex_col()
                .text_size(gpui::rems(1.))
                .when(layout == Arrangement::WithIcon, |d| {
                    d.child(div().mb(px(m.empty_panel_gap_icon)).child(symbol))
                })
                .child(main)
                .children(more);
            div()
                .id(ElementId::Name(format!("empty-{title}").into()))
                .size_full()
                .pt(px(m.empty_tool_drop))
                .flex()
                .flex_col()
                .items_center()
                .overflow_y_scroll()
                .child(column)
        })
        .into_any_element()
    }

    /// The tui skin on a grid of `cols` x `rows` cells (the caller sets the
    /// grid's font and measures it).
    pub fn tui(self, cell: Cell, cols: usize, rows: usize, theme: &Theme) -> AnyElement {
        self.tui_with(Vec::new(), cell, cols, rows, theme)
    }

    /// `tui`, with `more` buttons a row each after a blank row.
    pub fn tui_with(
        self,
        more: Vec<EmptyButton>,
        cell: Cell,
        cols: usize,
        rows: usize,
        theme: &Theme,
    ) -> AnyElement {
        let description: SharedString = self.description.into();
        let lines = wrap(&description, TUI_WIDTH.min(cols.saturating_sub(2)).max(1));
        let height = 3
            + lines.len()
            + if self.button.is_some() { 2 } else { 0 }
            + if more.is_empty() { 0 } else { 1 + more.len() };
        let more_rows = (!more.is_empty()).then(|| {
            div()
                .mt(cell.rows(1))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .children(more.into_iter().map(|b| {
                    let on_click = b.on_click.clone();
                    let text = format!("[ {} ]", b.label);
                    div()
                        .id(ElementId::Name(b.id.into()))
                        .w(cell.cols(Cell::text_cols(&text)))
                        .h(px(cell.h))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .text_color(theme.button_secondary_text)
                        .hover(|s| s.bg(theme.button_secondary_bg_hovered))
                        .on_click(move |_, window, cx| on_click(window, cx))
                        .child(SharedString::from(text))
                }))
        });
        let (width, left, top) = tui_place(cols, rows, height);
        let row = |text: SharedString, color| {
            div()
                .h(px(cell.h))
                .w(cell.cols(width))
                .flex_shrink_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(color)
                .child(text)
        };
        let button = self.button.map(|b| {
            let on_click = b.on_click.clone();
            let n = tui_button_cols(b.label, b.chord.as_deref());
            div().mt(cell.rows(1)).flex_shrink_0().flex().child(
                div()
                    .id(ElementId::Name(b.id.into()))
                    .flex()
                    .flex_shrink_0()
                    .w(cell.cols(n))
                    .h(px(cell.h))
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(theme.button_secondary_text)
                    .hover(|s| s.bg(theme.button_secondary_bg_hovered))
                    .on_click(move |_, window, cx| on_click(window, cx))
                    .child(SharedString::from(format!("[ {}", b.label)))
                    .when_some(b.chord, |d, chord| {
                        d.child(
                            div()
                                .text_color(theme.button_secondary_text_hint)
                                .child(SharedString::from(format!(" {chord}"))),
                        )
                    })
                    .child(" ]"),
            )
        });
        div()
            .id(ElementId::Name(format!("empty-{}", self.title).into()))
            .size_full()
            .pl(cell.cols(left))
            .pt(cell.rows(top))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(row(self.glyph.into(), theme.icon_primary))
            .child(div().h(px(cell.h)).flex_shrink_0())
            .child(row(self.title.into(), theme.text_primary))
            .children(
                lines
                    .into_iter()
                    .map(|l| row(l.into(), theme.text_tertiary)),
            )
            .children(button)
            .children(more_rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmarks_in_a_short_split_keeps_its_instructions() {
        let m = Metrics::at(1.55);
        let height = 195. - m.panel_header_pad_top - m.panel_tab_height - m.panel_header_pad_bottom;
        let copy = m.empty_panel_title_line + m.empty_tool_gap_title + 3. * m.empty_panel_text_line;
        assert_eq!(arrangement(height, copy, &m), Arrangement::TextFirst);
    }

    #[test]
    fn short_tools_put_the_action_in_reach_and_restore_the_icon_when_resized() {
        for zoom in [0.8, 1., 1.55, 2.] {
            let m = Metrics::at(zoom);
            let content = m.empty_panel_title_line
                + m.empty_tool_gap_title
                + 3. * m.empty_panel_text_line
                + m.empty_tool_gap_text
                + m.button_height;
            assert_eq!(
                arrangement(40. * zoom, content, &m),
                Arrangement::ActionFirst
            );
            assert_eq!(
                arrangement(120. * zoom, content, &m),
                Arrangement::TextFirst
            );
            assert_eq!(arrangement(220. * zoom, content, &m), Arrangement::WithIcon);
        }
    }

    #[test]
    fn short_todo_panel_fits_the_last_line_below_refresh() {
        let m = Metrics::at(1.55);
        let height = 160.;
        let copy = m.button_height
            + m.empty_panel_title_line
            + m.empty_tool_gap_title
            + 3. * m.empty_panel_text_line;
        let layout = arrangement(height, copy + m.empty_tool_gap_text, &m);
        assert_eq!(layout, Arrangement::ActionFirst);
        assert!(m.empty_tool_drop + copy + layout.button_gap(&m) <= height);
    }

    #[test]
    fn narrow_tools_keep_the_text_inside_the_panel_padding() {
        let m = Metrics::at(1.55);
        assert_eq!(tool_width(291., &m), 291. - 2. * m.panel_pad_x);
        assert_eq!(tool_width(560., &m), m.empty_tool_width);
        assert_eq!(tool_width(0., &m), 0.);
    }

    #[test]
    fn descriptions_break_where_fleets_do() {
        assert_eq!(
            wrap(
                "Click on the line numbers in Editor to toggle breakpoints",
                TUI_WIDTH
            ),
            [
                "Click on the line numbers in",
                "Editor to toggle breakpoints"
            ]
        );
        assert_eq!(
            wrap(
                "Create new or run existing configuration to debug your code",
                TUI_WIDTH
            ),
            [
                "Create new or run existing",
                "configuration to debug your",
                "code"
            ]
        );
        // A word longer than the width stands alone.
        assert_eq!(wrap("a verylongword b", 4), ["a", "verylongword", "b"]);
        assert!(wrap("", 10).is_empty());
    }

    #[test]
    fn the_tui_block_is_centred() {
        // 40 x 30 cells, a 6-row block: 28 wide, 6 in, 12 down.
        assert_eq!(tui_place(40, 30, 6), (28, 6, 12));
        // A narrow grid: the block takes all but a cell on each side.
        assert_eq!(tui_place(20, 4, 6), (18, 1, 0));
        assert_eq!(tui_place(0, 0, 3), (1, 0, 0));
        assert_eq!(tui_button_cols("Run & Debug", Some("⌘R")), 18);
        assert_eq!(
            Cell::text_cols("[ Run & Debug ⌘R ]"),
            tui_button_cols("Run & Debug", Some("⌘R"))
        );
    }
}
