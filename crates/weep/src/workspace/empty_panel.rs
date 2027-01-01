use super::*;
use crate::dialog::{button_frame, ButtonKind};
use crate::theme::metrics::EMPTY_PANEL_INSET;

const HINT: &str = "Open new tool or drag-n-drop tool from other panels";
const OPEN: &str = "Open Tool";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Content {
    Button,
    Title,
    Help,
    Full,
}

fn content(height: f32, hint: f32, m: &Metrics) -> Content {
    let title = m.empty_panel_title_line + m.empty_panel_gap_text + m.button_height;
    let help = title + m.empty_panel_gap_title + hint;
    if height < title {
        Content::Button
    } else if height < help {
        Content::Title
    } else if height < help + m.empty_panel_icon + m.empty_panel_gap_icon {
        Content::Help
    } else {
        Content::Full
    }
}

fn hint_height(width: f32, theme: &Theme, m: &Metrics, window: &Window) -> f32 {
    let mut run = window.text_style().to_run(HINT.len());
    run.font = theme.ui_font.clone();
    window
        .text_system()
        .shape_text(
            HINT.into(),
            window.rem_size(),
            &[run],
            Some(px(width)),
            None,
        )
        .ok()
        .and_then(|lines| {
            lines
                .first()
                .map(|line| f32::from(line.size(px(m.empty_panel_text_line)).height))
        })
        .unwrap_or(m.empty_panel_text_line)
}

impl Workspace {
    pub(super) fn render_empty_panel(
        &self,
        side: Side,
        h: usize,
        theme: &Theme,
        m: &Metrics,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let panel = &self.panel(side).halves[h];
        let split = self.panel(side).halves.len() > 1;
        let size = panel.bounds.get().size;
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let button = theme.ui_text_width(OPEN, window).ceil()
            + m.button_icon_gap
            + m.button_chevron_box
            + 2. * m.button_pad_x;
        let compact = width < button + 2. * m.focus_outline;
        let inset = (width * EMPTY_PANEL_INSET)
            .floor()
            .min(((width - button) / 2.).max(0.));
        let room = width - 2. * inset;
        let title = theme.ui_text_width(side.title(), window) * m.empty_panel_title_size
            / f32::from(window.rem_size());
        let close = if split {
            m.panel_header_pad_top + m.panel_tab_height
        } else {
            0.
        };
        let available = height - 2. * m.panel_header_pad_top - close;
        let show = if compact || room < title {
            Content::Button
        } else {
            content(available, hint_height(room, theme, m, window), m)
        };
        let open = self.tools_open(panel, cx);
        let focused = open || panel.button_focus.is_focused(window);
        let id = ElementId::NamedInteger("open-tool".into(), panel.id as u64);
        let opener = button_frame(id, ButtonKind::Secondary, focused, theme, m)
            .relative()
            .track_focus(&panel.button_focus)
            .px(px((m.button_pad_x - m.control_border).max(0.)))
            .gap(px(m.button_icon_gap))
            .when(focused, |d| d.bg(theme.ghost_hovered))
            .active(|s| s.bg(theme.button_secondary_bg_pressed))
            .on_click(
                cx.listener(move |this, _, window, cx| this.toggle_tools(side, h, window, cx)),
            )
            .child(panel.tool_button.child())
            .map(|button| {
                if compact {
                    button
                        .w(px(m.button_height))
                        .tooltip(Tooltip::text(OPEN))
                        .child(icon("weep/open-tool", m.icon_size, theme.icon_primary))
                } else {
                    let arrow = if open {
                        "expui/general/chevronUp"
                    } else {
                        "expui/general/chevronDown"
                    };
                    button.child(OPEN).child(
                        div()
                            .w(px(m.button_chevron_box))
                            .h(px(m.icon_size))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(arrow, m.icon_size, theme.icon_primary)),
                    )
                }
            });

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .justify_center()
            .when(split, |d| {
                d.pt(px(close.min(
                    (height - m.button_height - 2. * m.focus_outline).max(0.),
                )))
                .child(
                    div()
                        .id(ElementId::NamedInteger(
                            "close-half".into(),
                            panel.id as u64,
                        ))
                        .absolute()
                        .top(px(m.panel_header_pad_top))
                        .left(px(m.panel_pad_x))
                        .size(px(m.panel_tab_height))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(m.panel_tab_radius))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.ghost_hovered))
                        .tooltip(Tooltip::text("Close Split"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.close_half(side, h, window, cx)
                        }))
                        .child(icon(
                            "expui/general/closeSmall",
                            m.icon_size,
                            theme.icon_secondary,
                        )),
                )
            })
            .child(
                div()
                    .mx(px(inset))
                    .flex()
                    .flex_col()
                    .items_start()
                    .when(show == Content::Button, |d| d.items_center())
                    .when(show == Content::Full, |d| {
                        d.child(div().mb(px(m.empty_panel_gap_icon)).child(icon(
                            side.icon(),
                            m.empty_panel_icon,
                            theme.icon_primary,
                        )))
                    })
                    .when(show >= Content::Title, |d| {
                        d.child(
                            div()
                                .text_size(px(m.empty_panel_title_size))
                                .line_height(px(m.empty_panel_title_line))
                                .font_weight(FontWeight::MEDIUM)
                                .whitespace_nowrap()
                                .text_color(theme.text_primary)
                                .child(side.title()),
                        )
                    })
                    .when(show >= Content::Help, |d| {
                        d.child(
                            div()
                                .w_full()
                                .mt(px(m.empty_panel_gap_title))
                                .line_height(px(m.empty_panel_text_line))
                                .text_color(theme.text_tertiary)
                                .child(HINT),
                        )
                    })
                    .child(
                        opener.when(show >= Content::Title, |d| d.mt(px(m.empty_panel_gap_text))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_panels_keep_the_button_before_the_hint_and_icon() {
        for zoom in [0.8, 1., 1.55, 2.] {
            let m = Metrics::at(zoom);
            let line = m.empty_panel_text_line;
            assert_eq!(content(220. * zoom, 3. * line, &m), Content::Full);
            assert_eq!(content(120. * zoom, 3. * line, &m), Content::Help);
            assert_eq!(content(120. * zoom, 5. * line, &m), Content::Title);
            assert_eq!(content(40. * zoom, 3. * line, &m), Content::Button);
        }
    }
}
