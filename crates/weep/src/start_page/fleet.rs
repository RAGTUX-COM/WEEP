use super::*;
use crate::dialog::{self, ButtonKind};
use crate::tooltip::Tooltip;
use gpui::{AnyElement, Div, MouseButton, Size, Stateful};

struct Page {
    width: f32,
    top: f32,
    side: bool,
    compact: bool,
    version: bool,
    list: f32,
    row: f32,
}

impl Page {
    fn fit(size: Size<Pixels>, m: &Metrics, count: usize) -> Self {
        let w = f32::from(size.width) - 2. * m.tile_pad;
        let h = f32::from(size.height);
        let full = m.start_row + 2. * m.start_section_gap + m.tile_height;
        let footer = m.empty_panel_text_line + 2. * m.start_version_bottom;
        let pitch = m.start_ws_row + m.start_ws_row_gap;
        let compact = h < m.tile_pad + full + 2. * pitch + footer;
        let side = !compact && w >= m.start_list_width + m.start_column_gap + m.tiles_width;
        let header = if compact {
            m.start_row + m.tile_gap
        } else {
            full
        };
        let version = h >= header + m.tile_pad + 2. * pitch + footer;
        let pad = if compact {
            m.start_ws_pad_top
        } else {
            m.tile_pad
        };
        let room = h - header - if version { footer } else { pad };
        let top = if compact {
            pad
        } else {
            (room - count.min(6) as f32 * pitch).clamp(pad, m.start_top)
        };
        let list = (room - top).max(0.);
        let row = if list < m.start_ws_row {
            m.start_row
        } else {
            m.start_ws_row
        };
        Self {
            width: w.min(m.tiles_width).max(0.),
            top,
            side,
            compact,
            version,
            list,
            row,
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Search,
    Open,
    NewFile,
}

impl StartPage {
    pub(super) fn render_fleet(
        &self,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let page = cx.entity();
        div()
            .flex_1()
            .min_h_0()
            .mx(px(m.island_margin))
            .mr(px(m.island_margin_right))
            .bg(theme.island_background)
            .rounded(px(m.island_radius))
            .overflow_hidden()
            .child(
                gpui::container_query(move |size, window, cx| {
                    page.update(cx, |this, cx| this.body(size, window, cx))
                })
                .size_full(),
            )
            .into_any_element()
    }

    fn body(&self, size: Size<Pixels>, window: &Window, cx: &Context<Self>) -> Div {
        let m = cx.global::<Metrics>();
        let theme = cx.global::<Theme>();
        let page = Page::fit(size, m, self.workspaces.len());
        let search = self.action(Action::Search, &page, window, cx);
        let open = self.action(Action::Open, &page, window, cx);
        let new = self.action(Action::NewFile, &page, window, cx);
        let title = div()
            .h(px(m.start_row))
            .flex_shrink_0()
            .flex()
            .gap(px(m.tile_gap))
            .items_center()
            .child(self.heading(theme, m, window, cx))
            .child(search);
        let mut main = div().w(px(page.width)).flex().flex_col().flex_shrink_0();
        if page.compact {
            main = main.child(title.child(open).child(new));
        } else {
            let tiles = div()
                .mt(px(m.start_section_gap))
                .flex()
                .flex_shrink_0()
                .gap(px(m.start_tile_gap))
                .child(open)
                .child(new)
                .when(page.width == m.tiles_width, |d| {
                    d.child(div().flex_1().min_w_0().px(px(m.tile_pad)))
                });
            main = main.child(title).child(tiles);
        }
        let gap = if page.compact {
            m.tile_gap
        } else {
            m.start_section_gap
        };
        let list = self.workspace_list(&page, cx).mt(px(gap));
        div()
            .size_full()
            .relative()
            .flex()
            .justify_center()
            .pt(px(page.top))
            .gap(px(m.start_column_gap))
            .when(page.side, |d| d.child(sidebar(theme, m)))
            .child(main.child(list))
            .when(page.version, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(m.start_version_inset))
                        .bottom(px(m.start_version_bottom))
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(format!(
                            "Version {}",
                            env!("CARGO_PKG_VERSION")
                        ))),
                )
            })
    }

    fn heading(&self, theme: &Theme, m: &Metrics, window: &Window, cx: &App) -> Div {
        let title = div().flex_1().min_w_0().h_full().flex().items_center();
        let Some((input, _)) = &self.field else {
            return title
                .text_size(px(m.start_title_size))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child(crate::label::fitted("Workspaces"));
        };
        let focused = input.read(cx).is_focused(window);
        let border = m.search_border(focused, window);
        title
            .px(px(m.find_bar_pad_left))
            .rounded(px(m.input_radius))
            .bg(theme.input_bg)
            .relative()
            .border(border)
            .border_color(if focused {
                theme.input_focus_border
            } else {
                theme.input_border
            })
            .when(focused, |d| {
                d.child(dialog::focus_ring(
                    border,
                    m.focus_outline,
                    m.input_radius,
                    theme.input_focus_outline,
                ))
            })
            .child(div().flex_1().min_w_0().h_full().child(input.clone()))
    }

    fn activate(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Search if self.field.is_some() => self.hide_field(window, cx),
            Action::Search => self.show_field(window, cx),
            Action::Open => self.show_open(window, cx),
            Action::NewFile => self.new_file(cx),
        }
    }

    fn action(
        &self,
        action: Action,
        page: &Page,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        let handle = &self.actions[action as usize];
        let focused = handle.is_focused(window);
        let button = match action {
            Action::Search => {
                let active = self.field.is_some();
                let path = if active {
                    "expui/general/closeSmall"
                } else {
                    "expui/general/search"
                };
                let search = crate::toolbar::icon_button("start-search", path, theme, m)
                    .size(px(m.start_row))
                    .relative()
                    .map(|d| {
                        if active {
                            d.tooltip(Tooltip::text("Close Search"))
                        } else {
                            d.tooltip(Tooltip::action("find"))
                        }
                    });
                focus_cycle::ring(search, focused, m.button_radius, theme, m)
            }
            Action::Open | Action::NewFile => {
                let (id, path, label, command) = if matches!(action, Action::Open) {
                    ("start-open", "weep/folder", "Open...", "open")
                } else {
                    (
                        "start-new-file",
                        "expui/general/add",
                        "New File",
                        "new-file",
                    )
                };
                let button = if page.compact && page.width < min_header(theme, m, window) {
                    let button = crate::toolbar::icon_button(id, path, theme, m)
                        .size(px(m.start_row))
                        .relative();
                    focus_cycle::ring(button, focused, m.button_radius, theme, m)
                } else if page.compact {
                    dialog::button(id, label.into(), ButtonKind::Secondary, focused, theme, m)
                } else {
                    let tile = tile(
                        id.into(),
                        icon(path, m.icon_size, theme.icon_primary).into_any_element(),
                        label,
                        theme,
                        m,
                    )
                    .flex_1()
                    .min_w_0();
                    focus_cycle::ring(tile, focused, m.tile_radius, theme, m)
                };
                button.tooltip(Tooltip::action(command))
            }
        };
        let page = cx.entity();
        focus_cycle::stop(button, handle, move |window, cx| {
            page.update(cx, |this, cx| this.activate(action, window, cx));
        })
        .on_click(cx.listener(move |this, _, window, cx| this.activate(action, window, cx)))
    }

    fn workspace_list(&self, page: &Page, cx: &Context<Self>) -> Div {
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        let rows = self.rows(cx);
        if rows.is_empty() {
            let empty = if self.workspaces.is_empty() {
                "No recent workspaces"
            } else {
                "No matching workspaces"
            };
            return div().text_color(theme.text_secondary).child(empty);
        }
        let gap = m.start_ws_row_gap;
        let height = self.recent.height(page.list, page.row, gap);
        let list = div()
            .id("workspaces")
            .h_full()
            .flex()
            .flex_col()
            .gap(px(gap))
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(ix, row)| self.workspace_row(ix, row, page.row, cx)),
            );
        crate::scrollbar::popup_list(list, "start-scroll", &self.recent.scroll, theme, m)
            .h(px(height))
            .flex_shrink_0()
    }

    fn workspace_row(
        &self,
        ix: usize,
        row: &Recent,
        height: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        let root = row.root.clone();
        let single = height < m.start_ws_row;
        let selected = self.recent.selected == ix;
        let more = div()
            .id(ElementId::NamedInteger("start-ws-more".into(), ix as u64))
            .absolute()
            .top(px(if single {
                (height - m.start_more) / 2.
            } else {
                m.start_more_top
            }))
            .right(px(m.start_more_right))
            .size(px(m.start_more))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.popup_row_radius))
            .hover(|s| s.bg(theme.ghost_hovered))
            .tooltip(Tooltip::text("More Actions"))
            .child(icon(
                "expui/general/moreVertical",
                m.icon_size,
                theme.icon_primary,
            ))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.recent.selected = ix;
                    this.show_menu(root.clone(), event.position(), window, cx);
                }),
            );
        let root = row.root.clone();
        div()
            .id(ElementId::NamedInteger("start-ws".into(), ix as u64))
            .h(px(height))
            .flex_shrink_0()
            .relative()
            .px(px(m.start_ws_pad_x))
            .pt(px(if single {
                (height - m.start_ws_line) / 2.
            } else {
                m.start_ws_pad_top
            }))
            .rounded(px(m.popup_row_radius))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme.list_bg_focused))
            .when(!selected, |d| d.hover(|s| s.bg(theme.list_bg_hovered)))
            .tooltip(Tooltip::text(root.display().to_string()))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.recent.selected = ix;
                    this.show_menu(root.clone(), event.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.recent.selected != ix && this.menu.is_none() {
                    this.recent.selected = ix;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.recent.selected = ix;
                this.open_selected(cx);
            }))
            .child(
                div()
                    .h(px(m.start_ws_line))
                    .pr(px(m.start_more + m.start_more_right))
                    .flex()
                    .items_center()
                    .text_color(theme.text_primary)
                    .child(crate::label::fitted(row.name.clone()).middle()),
            )
            .when(!single, |d| {
                d.child(
                    div()
                        .h(px(m.start_ws_line))
                        .flex()
                        .items_center()
                        .child(middle_truncated(&row.path, theme.text_secondary)),
                )
            })
            .child(more)
    }
}

fn min_header(theme: &Theme, m: &Metrics, window: &Window) -> f32 {
    let title = theme.ui_text_width("Workspaces", window) * m.start_title_size
        / f32::from(window.rem_size());
    title
        + theme.ui_text_width("Open...New File", window)
        + 4. * (m.text_button_pad_x + m.button_pad_x + m.control_border)
        + 3. * m.tile_gap
        + m.start_row
}

fn sidebar(theme: &Theme, m: &Metrics) -> Div {
    div().w(px(m.start_list_width)).flex_shrink_0().child(
        div()
            .h(px(m.start_row))
            .relative()
            .rounded(px(m.popup_row_radius))
            .bg(theme.list_bg_selected)
            .flex()
            .items_center()
            .pl(px(m.start_list_icon_inset))
            .gap(px(m.start_list_label_inset
                - m.start_list_icon_inset
                - m.icon_size))
            .child(icon("weep/folder", m.icon_size, theme.icon_primary))
            .text_color(theme.text_primary)
            .child("Workspaces"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_windows_keep_the_search_and_at_least_one_project_in_reach() {
        for zoom in [0.7, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            for (w, h) in [
                (780., 473.),
                (1040., 339.),
                (820., 319.),
                (1264., 791.),
                (1664., 949.),
            ] {
                let island = size(
                    px(w - 2. * m.island_margin),
                    px(h - m.toolbar_height - m.status_bar_height),
                );
                let page = Page::fit(island, &m, 16);
                assert!(page.list >= page.row);
                let width = page.width
                    + if page.side {
                        m.start_list_width + m.start_column_gap
                    } else {
                        0.
                    };
                assert!(width <= w - 2. * m.island_margin);
                assert!(page.top >= 0.);
            }
        }
    }

    #[test]
    fn a_few_projects_in_a_roomy_window_keep_the_measured_layout() {
        let m = Metrics::at(1.2);
        let page = Page::fit(size(px(1244.), px(715.)), &m, 3);
        assert!(page.side && page.version && !page.compact);
        assert_eq!(page.top, m.start_top);
        assert_eq!(page.width, m.tiles_width);
        assert_eq!(page.row, m.start_ws_row);
    }
}
