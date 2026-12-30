use super::{DatabaseTool, DatabaseToolEvent, Verb};
use crate::actions::DatabaseOpenConnections;
use crate::assets::icon;
use crate::debug_tool::section_title;
use crate::empty_state::{ButtonKeys, EmptyButton, EmptyState};
use crate::focus_cycle;
use crate::label::fitted;
use crate::rust_tools::ToolShell;
use crate::scrollbar::scrollbar;
use crate::skin::Skin;
use crate::theme::{Metrics, Theme};
use crate::tooltip::Tooltip;
use gpui::{div, prelude::*, px, Context, Div, Entity, Window};
use std::rc::Rc;
use weep_db::form::{DriverRow, DRIVERS};
use weep_db::Driver;

fn new_connection(row: &DriverRow, tool: Entity<DatabaseTool>) -> EmptyButton {
    let driver = Driver::from(row.id.to_owned());
    EmptyButton {
        id: row.id,
        label: row.name,
        chord: None,
        on_click: Rc::new(move |_, cx| {
            tool.update(cx, |_, cx| {
                cx.emit(DatabaseToolEvent::NewConnection(Some(driver.clone())))
            })
        }),
    }
}

pub(super) fn connections(
    root: Div,
    shell: &ToolShell,
    window: &mut Window,
    cx: &mut Context<DatabaseTool>,
) -> Div {
    let open = EmptyButton {
        id: "database-open-connections",
        label: Verb::OpenConnections.label(),
        chord: None,
        on_click: Rc::new(|window, cx| {
            window.dispatch_action(Box::new(DatabaseOpenConnections), cx)
        }),
    };
    let tool = cx.entity();
    let import = EmptyButton {
        id: "database-import-datagrip",
        label: Verb::Import.label(),
        chord: None,
        on_click: Rc::new(move |_, cx| tool.update(cx, |_, cx| cx.emit(DatabaseToolEvent::Import))),
    };
    if Skin::current(cx) == Skin::Tui {
        let state = EmptyState {
            icon: "weep/database",
            glyph: "◆",
            title: "Database",
            description:
                "Add a connection to see its tables here, or describe one in .weep/connections.json",
            button: Some(open),
        };
        let mut more: Vec<_> = DRIVERS
            .iter()
            .map(|driver| new_connection(driver, cx.entity()))
            .collect();
        more.push(import);
        return shell.empty_actions(root, state, more, window, cx);
    }

    let keys = ButtonKeys::new(&shell.focus_handle(), DRIVERS.len() + 2, window, cx);
    let theme = cx.global::<Theme>();
    let m = cx.global::<Metrics>();
    let row = |index, button, path: &'static str, color, detail: Option<String>| {
        keys.button(index, button, px(m.focus_outline), window, |b, focused| {
            let item = div()
                .id(b.id)
                .flex()
                .items_center()
                .w_full()
                .h(px(m.tree_row_wash))
                .flex_shrink_0()
                .px(px(m.tree_pad_left))
                .gap(px(m.tree_icon_gap))
                .rounded(px(m.tree_row_radius))
                .cursor_pointer()
                .hover(|s| s.bg(theme.list_bg_hovered))
                .active(|s| s.bg(theme.ghost_pressed))
                .when(focused, |d| d.bg(theme.list_bg_selected))
                .text_color(theme.list_text)
                .whitespace_nowrap()
                .tooltip(Tooltip::text(b.label))
                .child(icon(path, m.icon_size, color))
                .child(div().min_w_0().overflow_hidden().child(fitted(b.label)))
                .when_some(detail, |d, text| {
                    d.child(
                        div()
                            .ml_auto()
                            .min_w_0()
                            .text_color(theme.list_text_secondary)
                            .text_size(px(m.search_count_size))
                            .child(fitted(text).hide_if_cut()),
                    )
                });
            focus_cycle::ring(item, focused, m.tree_row_radius, theme, m)
        })
    };
    let drivers: Vec<_> = DRIVERS
        .iter()
        .enumerate()
        .map(|(index, driver)| {
            let (color, detail) = match driver.port {
                None => (theme.icon_green, "File".to_owned()),
                Some(port) => (theme.icon_blue, format!("Port {port}")),
            };
            row(
                index,
                new_connection(driver, cx.entity()),
                "weep/database",
                color,
                Some(detail),
            )
        })
        .collect();
    let file = row(
        DRIVERS.len(),
        open,
        "expui/general/edit",
        theme.icon_secondary,
        None,
    );
    let from_ide = row(
        DRIVERS.len() + 1,
        import,
        "weep/folder-outline",
        theme.icon_secondary,
        None,
    );
    let title = section_title("New Connection", theme);
    let separator = theme.separator;
    let scroll = keys.scroll.clone();
    let metrics = *m;
    let content = gpui::container_query(move |size, _, _| {
        let m = metrics;
        let gap = 2. * m.tree_row_inset;
        let rows = drivers.len() + 2;
        let regular = m.breakpoints_top
            + m.breakpoints_header
            + rows as f32 * m.tree_row_height
            + gap
            + 2. * m.tree_icon_gap
            + m.control_border
            + m.panel_pad_x;
        let compact = size.height < px(regular);
        div()
            .id("database-start")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .flex()
            .flex_col()
            .px(px(m.panel_pad_x))
            .when(compact, |d| d.py(px(m.focus_outline)))
            .child(focus_cycle::scrolls(&scroll))
            .when(!compact, |d| {
                d.gap(px(gap)).pb(px(m.panel_pad_x)).child(
                    div()
                        .flex()
                        .items_center()
                        .h(px(m.breakpoints_header))
                        .flex_shrink_0()
                        .mt(px(m.breakpoints_top))
                        .pl(px(m.debug_section_pad_x))
                        .child(title),
                )
            })
            .children(drivers)
            .child(
                div()
                    .mx(px(m.tree_pad_left))
                    .my(px(if compact { gap } else { m.tree_icon_gap }))
                    .h(px(m.control_border))
                    .flex_shrink_0()
                    .bg(separator),
            )
            .child(file)
            .child(from_ide)
            .child(focus_cycle::scrolls_end())
    });
    keys.list(root).child(content.size_full()).child(scrollbar(
        "database-start-scroll",
        &keys.scroll,
        m.scrollbar_thumb,
        theme,
        m,
    ))
}
