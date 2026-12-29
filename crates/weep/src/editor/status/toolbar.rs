use super::super::*;
use crate::{assets::icon, tooltip::Tooltip};

struct Layout {
    button: f32,
    pad: f32,
    labels: Option<[f32; 2]>,
    gap: f32,
}

impl Layout {
    fn fit(m: &Metrics, available: f32, text: [f32; 2]) -> Self {
        let pad = (m.line_status_popup_height - m.toolbar_button) / 2.;
        let inner = (available - 2. * pad).max(0.);
        let labels = text.map(|width| width.ceil() + 2. * m.popup_pad);
        let gap = m.toolbar_gap / 2.;
        let separators = 3. * (m.control_border + 2. * gap);
        let full = 3. * m.toolbar_button + labels.iter().sum::<f32>() + separators;
        let compact = 5. * m.toolbar_button + separators;
        Self {
            pad,
            button: m.toolbar_button.min(inner / 5.),
            gap: if inner >= compact { gap } else { 0. },
            labels: (inner >= full).then_some(labels),
        }
    }
}

impl EditorView {
    pub(in crate::editor) fn render_status_popup(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let ix = self.status_index()?;
        let doc = self.document.read(cx);
        let hunk = doc.hunks.get(ix)?;
        let count = doc.hunks.len();
        let m = *cx.global::<Metrics>();
        let theme = cx.global::<Theme>().clone();
        let row = self.map.display_row(hunk.row, 0);
        let anchor = self
            .preview()
            .map_or(self.map.top(row), |p| p.anchor(&self.map))
            - self.scroll_y;
        let inset = self.top_inset + self.line_height() * self.sticky_rows.len() as f32;
        let top = (anchor - px(m.line_status_popup_above)).max(inset);
        let height = self.last_bounds.size.height;
        if top + px(m.line_status_popup_height) > height || anchor + self.line_height() < inset {
            return None;
        }
        let left = px(m.line_status_popup_left)
            + if self.blame.is_some() {
                self.text_offset()
            } else {
                px(0.)
            };
        let available =
            f32::from(self.last_bounds.size.width - left - px(m.line_status_popup_left));
        let layout = Layout::fit(
            &m,
            available,
            ["Revert", "Diff"].map(|s| theme.ui_text_width(s, window)),
        );
        let button = |id: &'static str,
                      image: &'static str,
                      label: Option<(&'static str, f32)>,
                      tip: &'static str,
                      enabled: bool| {
            let item = div()
                .id(id)
                .flex_shrink_0()
                .flex()
                .h(px(layout.button))
                .items_center()
                .justify_center()
                .rounded(px(m.popup_row_radius))
                .text_color(if enabled {
                    theme.popup_text
                } else {
                    theme.text_secondary
                })
                .tooltip(Tooltip::text(tip))
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(theme.ghost_hovered))
                        .active(|s| s.bg(theme.ghost_pressed))
                });
            match label {
                Some((text, width)) => item.w(px(width)).whitespace_nowrap().child(text),
                None => item.w(px(layout.button)).child(icon(
                    image,
                    m.icon_size.min(layout.button),
                    if enabled {
                        theme.icon_primary
                    } else {
                        theme.icon_secondary
                    },
                )),
            }
        };
        let separator = || {
            (layout.gap > 0.).then(|| {
                div()
                    .flex_shrink_0()
                    .w(px(m.control_border))
                    .h(px(m.toolbar_separator_height))
                    .mx(px(layout.gap))
                    .bg(theme.separator)
            })
        };
        let revert = self.can_revert_status(ix, cx);
        Some(
            deferred(
                div()
                    .id("line-status-popup")
                    .occlude()
                    .absolute()
                    .top(top)
                    .left(left)
                    .h(px(m.line_status_popup_height))
                    .p(px((layout.pad - m.control_border).max(0.)))
                    .flex()
                    .items_center()
                    .rounded(px(m.popup_radius))
                    .border(px(m.control_border))
                    .border_color(theme.popup_border)
                    .bg(theme.popup_bg)
                    .map(|d| theme.ui_text(d))
                    .shadow(vec![BoxShadow {
                        color: theme.shadow_medium,
                        offset: point(px(0.), px(m.popup_shadow_offset_y)),
                        blur_radius: px(m.popup_shadow_blur),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_move(|_, _, cx| cx.stop_propagation())
                    .child(
                        button(
                            "status-next",
                            "weep/arrow-down",
                            None,
                            "Next Change",
                            ix + 1 < count,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.step_status_popup(1, cx))),
                    )
                    .child(
                        button(
                            "status-prev",
                            "weep/arrow-up",
                            None,
                            "Previous Change",
                            ix > 0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.step_status_popup(-1, cx))),
                    )
                    .children(separator())
                    .child(
                        button(
                            "status-revert",
                            "expui/general/undo",
                            layout.labels.map(|w| ("Revert", w[0])),
                            "Revert Change",
                            revert,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.revert_status(ix, cx))),
                    )
                    .children(separator())
                    .child(
                        button(
                            "status-diff",
                            "weep/diff",
                            layout.labels.map(|w| ("Diff", w[1])),
                            "Show Diff",
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_status(cx);
                            cx.emit(EditorEvent::ShowDiff);
                        })),
                    )
                    .children(separator())
                    .child(
                        button(
                            "status-close",
                            "expui/general/close",
                            None,
                            "Close (Esc)",
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.close_status(cx);
                        })),
                    ),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_labels_become_icons_before_any_control_overflows() {
        for zoom in [0.7, 1., 1.1, 1.25, 1.75, 2.] {
            let m = Metrics::at(zoom);
            for width in [95., 142., 170., 208., 380., 768.] {
                let layout = Layout::fit(&m, width, [44. * zoom, 25. * zoom]);
                let dividers = if layout.gap > 0. {
                    3. * (2. * layout.gap + m.control_border)
                } else {
                    0.
                };
                let labels = layout.labels.unwrap_or([layout.button; 2]);
                let used =
                    layout.pad * 2. + layout.button * 3. + labels.iter().sum::<f32>() + dividers;
                assert!(
                    used <= width + 0.001,
                    "zoom {zoom}, available {width}, used {used}"
                );
                if width >= 380. * zoom {
                    assert!(layout.labels.is_some());
                }
            }
        }
    }
}
