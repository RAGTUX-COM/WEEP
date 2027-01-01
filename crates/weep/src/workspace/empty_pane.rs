//! M10 (start-forms): the editor's empty pane in Fleet's form
//! (`docs/fleet-probe.md`, "M10 forms: start-forms"). Three shortcut tiles
//! (`tileButton.*`) with the keymap's chords, over "No recent files" and its
//! hint, or over "Recent Files": the recent files as rows, the first one
//! selected, Up and Down to move and Enter to open while the pane has the
//! focus. The column sits 10 under the island's top and 30 % down what is
//! left. The tui skin keeps its own welcome (`render_tui_welcome`), with
//! the same recent files under its chords (`render_tui_recent`).

use super::{display_path, Pane, Workspace};
use crate::assets::{file_icon, icon};
use crate::focus_cycle::{FocusNext, FocusPrev};
use crate::list::{self, Move};
use crate::theme::{metrics::RECENT_MAX_ROWS, Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{
    div, prelude::*, px, Context, Div, ElementId, FontWeight, Pixels, SharedString, Size, Window,
};
use std::path::{Path, PathBuf};

/// Fleet's three tiles: the action's id (its chord from the keymap) and the
/// label (`editor-empty-tiles.png`).
pub const EDITOR_TILES: [(&str, &str); 3] = [
    ("goto/everything", "Go To..."),
    ("goto/action", "Actions..."),
    ("new-file", "New File..."),
];

/// The recent files the list shows: newest first, once each, those still
/// on disk (`exists`), at most `max`.
pub fn recent_rows(recent: &[PathBuf], exists: impl Fn(&Path) -> bool, max: usize) -> Vec<PathBuf> {
    let mut rows: Vec<PathBuf> = Vec::new();
    for path in recent {
        if rows.len() == max {
            break;
        }
        if !rows.contains(path) && exists(path) {
            rows.push(path.clone());
        }
    }
    rows
}

#[derive(Default)]
pub(crate) struct RecentList {
    pub selected: usize,
    pub scroll: gpui::ScrollHandle,
    page: std::cell::Cell<usize>,
}

impl RecentList {
    pub fn select(&mut self, ix: usize) {
        self.selected = ix;
        self.scroll.scroll_to_item(ix);
    }

    pub fn step(&mut self, mv: Move, len: usize) {
        let ix = list::step(Some(self.selected), len, mv, self.page.get()).unwrap_or(0);
        self.select(ix);
    }

    pub fn height(&self, room: f32, row: f32, gap: f32) -> f32 {
        let page = ((room + gap) / (row + gap)).max(1.) as usize;
        if self.page.replace(page) != page {
            self.scroll.scroll_to_item(self.selected);
        }
        (page as f32 * (row + gap) - gap).min(room.max(0.))
    }

    pub fn first(&self, visible: usize) -> usize {
        self.page.set(visible);
        (self.selected + 1).saturating_sub(visible)
    }
}

/// `text` cut to `cols` cells in the middle, a `…` where it was cut: the
/// tui skin's form of Fleet's middle-shortened path (one char a cell).
pub fn fit_middle(text: &str, cols: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= cols {
        return text.to_string();
    }
    if cols == 0 {
        return String::new();
    }
    let keep = cols - 1;
    let head = keep.div_ceil(2);
    let tail = keep / 2;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

/// `text` on one line, shortened in the middle with "..." when it does not
/// fit, its start and end kept equally wide ("~/bstore2/r...rc/client.rs").
pub fn middle_truncated(text: &str, color: gpui::Hsla) -> Div {
    div().min_w_0().overflow_hidden().text_color(color).child(
        crate::label::fitted(text.to_string())
            .ellipsis(TILE_ELLIPSIS)
            .middle(),
    )
}

/// A tile's line of text in a narrow tile: cut at its end with "...", and
/// gone once not even its first character and the "..." fit, as Fleet's
/// tiles in a narrow island ("Go T...", "Ctrl+...", then blank).
pub fn tile_text(text: impl Into<SharedString>) -> Div {
    div().min_w_0().overflow_hidden().child(
        crate::label::fitted(text.into())
            .ellipsis(TILE_ELLIPSIS)
            .vanishing(),
    )
}

/// What Fleet's empty pane cuts a tile's line and a recent path with.
const TILE_ELLIPSIS: &str = "...";

/// A tile: a hint line (the chord, or an icon on the startup page) over the
/// label, Fleet's `tileButton.off.*` colours.
pub fn tile(
    id: ElementId,
    hint: gpui::AnyElement,
    label: &str,
    theme: &Theme,
    m: &Metrics,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(m.tile_height))
        .px(px(m.tile_pad))
        .py(px(m.tile_pad))
        .flex()
        .flex_col()
        .gap(px(m.tile_line_gap))
        .rounded(px(m.tile_radius))
        .bg(theme.tile_bg)
        .relative()
        // The border over the fill, not in the layout: the text stays 16
        // in whether a theme draws one (light) or not (dark).
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(px(m.tile_radius))
                .border_1()
                .border_color(theme.tile_border),
        )
        .hover(|s| s.bg(theme.tile_bg_hovered))
        .active(|s| s.bg(theme.tile_bg_pressed))
        .cursor_pointer()
        .whitespace_nowrap()
        .overflow_hidden()
        .child(
            div()
                .h(px(m.tile_line))
                .min_w_0()
                .flex()
                .items_center()
                .child(hint),
        )
        .child(
            div()
                .h(px(m.tile_line))
                .min_w_0()
                .flex()
                .items_center()
                .text_color(theme.tile_text)
                .child(tile_text(label.to_string())),
        )
}

fn parent_label(path: &Path, root: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.parent().map(display_path).unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TileStyle {
    Full,
    Labels,
    Icons,
}

struct Welcome {
    tiles: TileStyle,
    gap: f32,
    pad: f32,
    head: f32,
    list: f32,
}

impl Welcome {
    fn fit(size: Size<Pixels>, m: &Metrics, has_rows: bool, label: f32, chord: f32) -> Self {
        let w = f32::from(size.width);
        let h = f32::from(size.height) - m.editor_tab_bar_height;
        let pad = m
            .empty_pane_side
            .min((w - 3. * m.start_row - 2. * m.tile_gap).max(0.) / 2.)
            .min(w * m.empty_pane_side / m.tiles_width);
        let gap = m.tile_gap.min((w - 3. * m.start_row).max(0.) / 2.);
        let tile = ((w - 2. * (pad + gap)).min(m.tiles_width - 2. * gap)) / 3.;
        let full_head = m.recent_header_gap + m.empty_panel_text_line + m.recent_list_gap;
        let rows = if has_rows {
            3. * m.recent_row_height + 2. * m.recent_row_gap
        } else {
            m.empty_pane_title_gap
                + m.empty_panel_title_line
                + m.empty_panel_text_line
                + m.empty_pane_hint_gap
        };
        let tiles = if tile >= label.max(chord) + 2. * m.tile_pad
            && h >= rows + m.tile_height + full_head
        {
            TileStyle::Full
        } else if tile >= label + 2. * m.control_border {
            TileStyle::Labels
        } else {
            TileStyle::Icons
        };
        let room = h - if tiles == TileStyle::Full {
            m.tile_height
        } else {
            m.recent_row_height
        };
        let head = if tiles == TileStyle::Full {
            full_head
        } else if room >= m.recent_row_height + 2. * m.tile_gap + m.empty_panel_text_line {
            2. * m.tile_gap + m.empty_panel_text_line
        } else {
            m.tile_gap
        };
        Self {
            tiles,
            gap,
            pad,
            head,
            list: (room - head - m.empty_pane_top).max(0.),
        }
    }
    fn shortcuts(
        &self,
        pane: &Pane,
        chords: &[String; 3],
        theme: &Theme,
        m: &Metrics,
        window: &Window,
    ) -> Div {
        div()
            .w_full()
            .flex()
            .gap(px(self.gap))
            .children(EDITOR_TILES.iter().enumerate().map(|(k, (action, label))| {
                let action = *action;
                let handle = &pane.tile_focus[k];
                let focused = handle.is_focused(window);
                // A tile pressed by a key runs its action as a click does,
                // from the pane (its keys are the workspace's).
                let pane_focus = pane.focus_handle.clone();
                let id = ElementId::NamedInteger("recent-action".into(), k as u64);
                let tile = match self.tiles {
                    TileStyle::Full => tile(
                        id,
                        tile_text(chords[k].clone())
                            .text_color(theme.tile_text_hint)
                            .into_any_element(),
                        label,
                        theme,
                        m,
                    ),
                    TileStyle::Labels | TileStyle::Icons => {
                        let path = [
                            "expui/general/search",
                            "expui/actions/lightning",
                            "expui/general/add",
                        ][k];
                        div()
                            .id(id)
                            .h(px(m.recent_row_height))
                            .relative()
                            .rounded(px(m.tile_radius))
                            .bg(theme.tile_bg)
                            .border_1()
                            .border_color(theme.tile_border)
                            .text_color(theme.tile_text)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(theme.tile_bg_hovered))
                            .active(|s| s.bg(theme.tile_bg_pressed))
                            .when(self.tiles == TileStyle::Labels, |d| d.child(*label))
                            .when(self.tiles == TileStyle::Icons, |d| {
                                d.child(icon(path, m.icon_size, theme.icon_primary))
                            })
                    }
                }
                .flex_1()
                .min_w_0()
                .tooltip(Tooltip::action(action))
                .on_click(move |_, window, cx| {
                    if let Some(action) = crate::keymap::action_for(action) {
                        window.dispatch_action(action, cx);
                    }
                });
                crate::focus_cycle::ring(
                    crate::focus_cycle::stop(tile, handle, move |window, cx| {
                        if let Some(action) = crate::keymap::action_for(action) {
                            pane_focus.focus(window, cx);
                            window.dispatch_action(action, cx);
                        }
                    }),
                    focused,
                    m.tile_radius,
                    theme,
                    m,
                )
            }))
    }

    fn empty(&self, size: Size<Pixels>, theme: &Theme, m: &Metrics, window: &Window) -> Div {
        div()
            .w_full()
            .pt(px(if self.tiles == TileStyle::Full {
                m.empty_pane_title_gap
            } else {
                m.tile_gap
            }))
            .pl(px(if self.tiles == TileStyle::Full {
                m.tile_pad
            } else {
                0.
            }))
            .flex()
            .flex_col()
            .gap(px(m.empty_pane_hint_gap))
            .child(
                div()
                    .h(px(m.empty_panel_title_line))
                    .flex()
                    .items_center()
                    .text_size(px(m.empty_pane_title_size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_primary)
                    .child(tile_text("No recent files")),
            )
            .when(
                self.list >= m.empty_panel_title_line + m.empty_panel_text_line
                    && f32::from(size.width) - 2. * self.pad
                        >= theme
                            .ui_text_width("Search files with 'Goto' or create a new file", window),
                |d| {
                    d.child(
                        div()
                            .h(px(m.empty_panel_text_line))
                            .flex()
                            .items_center()
                            .text_color(theme.text_secondary)
                            .child(tile_text("Search files with 'Goto' or create a new file")),
                    )
                },
            )
    }
}

impl Workspace {
    pub(super) fn empty_pane_rows(&self) -> Vec<PathBuf> {
        recent_rows(&self.recent, |p| p.is_file(), RECENT_MAX_ROWS)
    }

    pub(super) fn render_empty_pane(&self, p: usize, m: &Metrics, cx: &Context<Self>) -> Div {
        let workspace = cx.entity();
        let metrics = *m;
        let rows = self.empty_pane_rows();
        div().absolute().inset_0().child(
            gpui::container_query(move |size, window, cx| {
                workspace.update(cx, |this, cx| {
                    this.welcome(p, size, &rows, &metrics, window, cx)
                })
            })
            .size_full(),
        )
    }

    fn welcome(
        &self,
        p: usize,
        size: Size<Pixels>,
        rows: &[PathBuf],
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let chords =
            EDITOR_TILES.map(|(action, _)| crate::keymap::hint_for(cx, action).unwrap_or_default());
        let label = EDITOR_TILES
            .iter()
            .map(|(_, label)| theme.ui_text_width(label, window))
            .fold(0., f32::max);
        let chord = chords
            .iter()
            .map(|key| theme.ui_text_width(key, window))
            .fold(0., f32::max);
        let page = Welcome::fit(size, m, !rows.is_empty(), label, chord);
        let tiles = page.shortcuts(&self.panes[p], &chords, theme, m, window);
        let below = if rows.is_empty() {
            page.empty(size, theme, m, window)
        } else {
            self.welcome_files(p, rows, &page, m, window, cx)
        };
        let mut above = div();
        above.style().flex_grow = Some(crate::theme::metrics::EMPTY_PANE_TOP_SHARE);
        above.style().flex_shrink = Some(1.);
        above.style().flex_basis = Some(px(0.).into());
        let mut under = div();
        under.style().flex_grow = Some(1. - crate::theme::metrics::EMPTY_PANE_TOP_SHARE);
        under.style().flex_shrink = Some(1.);
        under.style().flex_basis = Some(px(0.).into());
        div()
            .size_full()
            .pt(px(m.empty_pane_top))
            .px(px(page.pad))
            .flex()
            .flex_col()
            .items_center()
            .overflow_hidden()
            .child(above)
            .child(
                div()
                    .h(px(m.editor_tab_bar_height - m.empty_pane_top))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w_full()
                    .max_w(px(m.tiles_width))
                    .font_weight(crate::theme::UI_LABEL_WEIGHT)
                    .flex()
                    .flex_col()
                    .child(tiles)
                    .child(below),
            )
            .child(under)
    }

    fn welcome_files(
        &self,
        p: usize,
        rows: &[PathBuf],
        page: &Welcome,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.global::<Theme>();
        let selected = self.panes[p]
            .recents
            .selected
            .min(rows.len().saturating_sub(1));
        let entity = cx.entity();
        let recent = &self.panes[p].recents;
        let room = rows.len() as f32 * (m.recent_row_height + m.recent_row_gap) - m.recent_row_gap;
        let height = recent.height(page.list.min(room), m.recent_row_height, m.recent_row_gap);
        let fill = if self.panes[p].focus_handle.is_focused(window) {
            theme.list_bg_focused
        } else {
            theme.list_bg_selected
        };
        let list = div()
            .id(("recent-files", p))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(m.recent_row_gap))
            .children(rows.iter().cloned().enumerate().map(|(ix, path)| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let entity = entity.clone();
                let parent = parent_label(&path, &self.root);
                div()
                    .id(ElementId::NamedInteger("empty-recent".into(), ix as u64))
                    .h(px(m.recent_row_height))
                    .flex_shrink_0()
                    .px(px(m.recent_row_pad.min(page.pad.max(m.popup_row_icon_gap))))
                    .tooltip(Tooltip::text(display_path(&path)))
                    .flex()
                    .items_center()
                    .gap(px(m.popup_row_icon_gap))
                    .rounded(px(m.popup_row_radius))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .when(ix == selected, |d| d.bg(fill))
                    .when(ix != selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
                    .child(
                        icon(file_icon(&name), m.icon_size, theme.icon_secondary).flex_shrink_0(),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_color(theme.text_primary)
                            .child(crate::label::fitted(name).middle()),
                    )
                    .when(!parent.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_color(theme.list_text_secondary)
                                .child(crate::label::fitted(parent).vanishing().middle()),
                        )
                    })
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.active_pane = p;
                            this.panes[p].recents.select(0);
                            this.edit_path(&path, cx);
                        });
                    })
            }));
        let title = div()
            .h(px(page.head))
            .pl(px(m.recent_header_inset))
            .pt(px(if page.tiles == TileStyle::Full {
                m.recent_header_gap
            } else {
                m.tile_gap
            }))
            .text_color(theme.text_secondary)
            .when(page.head > m.tile_gap, |d| {
                d.child(
                    div()
                        .h(px(m.empty_panel_text_line))
                        .flex()
                        .items_center()
                        .child(tile_text("Recent Files")),
                )
            });
        div().w_full().flex().flex_col().child(title).child(
            crate::scrollbar::popup_list(list, ("recent-scroll", p), &recent.scroll, theme, m)
                .h(px(height)),
        )
    }

    /// The pane holds the key context because a child of the focused element
    /// is outside the dispatch path.
    pub(super) fn recent_keys(p: usize, d: Div, cx: &Context<Self>) -> Div {
        let (rows, enter) = (cx.entity(), cx.entity());
        let (next, prev, click) = (cx.entity(), cx.entity(), cx.entity());
        list::scroll_keys(
            d.key_context(list::context("EmptyPane")),
            None,
            move |mv, window, cx| {
                rows.update(cx, |this, cx| {
                    let len = this.empty_pane_rows().len();
                    if let Some(pane) = this.panes.get_mut(p) {
                        pane.focus_handle.focus(window, cx);
                        pane.recents.step(mv, len);
                        cx.notify();
                    }
                });
            },
        )
        // A click in the empty pane gives it the keys (its tiles' Tab).
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            click.update(cx, |this, cx| {
                if let Some(pane) = this.panes.get(p) {
                    if !pane.focus_handle.contains_focused(window, cx) {
                        pane.focus_handle.focus(window, cx);
                    }
                }
            })
        })
        // Fleet's cycle (the keyboard probe, `v-empty-tabs`): the pane
        // itself (no ring), then the three tiles, around; the tree is
        // not in it.
        .on_action(move |_: &FocusNext, window, cx| {
            next.update(cx, |this, cx| this.step_empty_pane(p, true, window, cx))
        })
        .on_action(move |_: &FocusPrev, window, cx| {
            prev.update(cx, |this, cx| this.step_empty_pane(p, false, window, cx))
        })
        .on_action(move |_: &list::Confirm, _, cx| {
            enter.update(cx, |this, cx| this.open_recent(p, cx))
        })
    }

    /// The tui welcome's recent files: under the chords, a blank row,
    /// `Recent Files` in `text_secondary`, then a row each (the name, two
    /// cells, the path cut in its middle in `text_tertiary`), the selected
    /// one filled with `list_bg_focused`, as the startup page's rows; a click
    /// opens one. `left`, `top`, `width` in cells; at most `max` rows.
    pub(super) fn render_tui_recent(
        &self,
        p: usize,
        (left, top, width, max): (usize, usize, usize, usize),
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let cell = crate::skin::Cell::current(cx);
        let rows = self.empty_pane_rows();
        let selected = self.panes[p]
            .recents
            .selected
            .min(rows.len().saturating_sub(1));
        let mut out = vec![div()
            .absolute()
            .left(cell.cols(left + 1))
            .top(cell.rows(top + 1))
            .h(px(cell.h))
            .whitespace_nowrap()
            .text_color(theme.text_secondary)
            .child("Recent Files")
            .into_any_element()];
        let entity = cx.entity();
        let first = self.panes[p]
            .recents
            .first(max)
            .min(rows.len().saturating_sub(max));
        for (ix, path) in rows.into_iter().enumerate().skip(first).take(max) {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let room = width.saturating_sub(crate::skin::Cell::text_cols(&name) + 4);
            let shown = fit_middle(&display_path(&path), room);
            let entity = entity.clone();
            out.push(
                div()
                    .id(ElementId::NamedInteger("tui-recent".into(), ix as u64))
                    .absolute()
                    .left(cell.cols(left))
                    .top(cell.rows(top + 2 + ix - first))
                    .w(cell.cols(width))
                    .h(px(cell.h))
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .cursor_pointer()
                    .when(ix == selected, |d| d.bg(theme.list_bg_focused))
                    .child(div().w(cell.cols(1)).flex_shrink_0())
                    .child(div().text_color(theme.text_primary).child(name))
                    .child(div().w(cell.cols(2)).flex_shrink_0())
                    .child(div().text_color(theme.text_tertiary).child(shown))
                    .on_click(move |_, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.active_pane = p;
                            this.panes[p].recents.select(0);
                            this.edit_path(&path, cx);
                        });
                    })
                    .into_any_element(),
            );
        }
        out
    }

    fn step_empty_pane(
        &mut self,
        p: usize,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.panes.get(p) else {
            return;
        };
        let mut stops = vec![pane.focus_handle.clone()];
        // The tui skin draws no tiles: its pane is the only stop.
        if crate::skin::Skin::current(cx) != crate::skin::Skin::Tui {
            stops.extend(pane.tile_focus.iter().cloned());
        }
        crate::focus_cycle::step(&stops, forward, window, cx);
        cx.notify();
    }

    fn open_recent(&mut self, p: usize, cx: &mut Context<Self>) {
        let rows = self.empty_pane_rows();
        let Some(pane) = self.panes.get(p) else {
            return;
        };
        let Some(path) = rows.get(pane.recents.selected.min(rows.len().saturating_sub(1))) else {
            return;
        };
        self.active_pane = p;
        self.panes[p].recents.select(0);
        self.edit_path(path, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_distinguish_same_named_files_without_repeating_the_filename() {
        let root = Path::new("/work");
        assert_eq!(parent_label(Path::new("/work/main.rs"), root), "");
        assert_eq!(
            parent_label(Path::new("/work/tests/main.rs"), root),
            "tests"
        );
        assert_eq!(
            parent_label(Path::new("/other/main.rs"), root),
            display_path(Path::new("/other"))
        );
    }

    #[test]
    fn recent_files_keep_a_toolbar_and_a_list_in_a_split() {
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            for (width, height, style) in [
                (160., 194., TileStyle::Icons),
                (310., 283., TileStyle::Labels),
                (598., 437., TileStyle::Full),
            ] {
                let page = Welcome::fit(
                    gpui::size(px(width * zoom), px(height * zoom)),
                    &m,
                    true,
                    67. * zoom,
                    88. * zoom,
                );
                assert_eq!(page.tiles, style);
                assert!(page.list >= m.recent_row_height);
                assert!(width * zoom - 2. * (page.gap + page.pad) >= 3. * m.start_row);
            }
        }
    }

    #[test]
    fn recent_rows_skip_missing_and_repeated_files() {
        let recent: Vec<PathBuf> = [
            "/a/one.rs",
            "/a/gone.rs",
            "/a/one.rs",
            "/a/two.rs",
            "/a/three.rs",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let exists = |p: &Path| !p.ends_with("gone.rs");
        assert_eq!(
            recent_rows(&recent, exists, 10),
            vec![
                PathBuf::from("/a/one.rs"),
                PathBuf::from("/a/two.rs"),
                PathBuf::from("/a/three.rs")
            ]
        );
        assert_eq!(recent_rows(&recent, exists, 2).len(), 2);
        assert!(recent_rows(&[], exists, 10).is_empty());
    }

    #[test]
    fn a_path_is_fitted_in_its_middle() {
        assert_eq!(fit_middle("/a/b.rs", 10), "/a/b.rs");
        assert_eq!(fit_middle("/home/u/src/main.rs", 9), "/hom…n.rs");
        assert_eq!(fit_middle("/home/u/src/main.rs", 9).chars().count(), 9);
        assert_eq!(fit_middle("ñañaña", 4), "ña…a");
        assert_eq!(fit_middle("abc", 1), "…");
        assert_eq!(fit_middle("abc", 0), "");
    }

    #[test]
    fn recent_navigation_moves_by_complete_rows_and_stops_at_the_ends() {
        let mut rows = RecentList::default();
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            let room = 109. * zoom;
            let fit = rows.height(room, m.recent_row_height, m.recent_row_gap);
            assert!((fit - 100. * zoom).abs() < 0.01);
            rows.step(Move::Home, 10);
            rows.step(Move::Up, 10);
            assert_eq!(rows.selected, 0);
            rows.step(Move::PageDown, 10);
            assert_eq!(rows.selected, 3);
            rows.step(Move::End, 10);
            rows.step(Move::Down, 10);
            assert_eq!(rows.selected, 9);
            assert_eq!(rows.first(4), 6);
            rows.step(Move::Up, 3);
            assert_eq!(rows.selected, 1);
            rows.step(Move::Down, 0);
            assert_eq!(rows.selected, 0);
        }
    }

    #[test]
    fn the_tiles_are_fleets() {
        let labels: Vec<&str> = EDITOR_TILES.iter().map(|(_, l)| *l).collect();
        assert_eq!(labels, ["Go To...", "Actions...", "New File..."]);
        for (id, _) in EDITOR_TILES {
            assert!(crate::keymap::action_for(id).is_some(), "{id}");
        }
    }
}
