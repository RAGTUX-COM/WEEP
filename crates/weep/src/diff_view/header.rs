use super::{DiffSource, Metrics, Status, StatusEntry, Theme};
use gpui::{canvas, div, point, prelude::*, px, AvailableSpace, Pixels};

pub(super) fn fit_height(height: f32, m: &mut Metrics) -> f32 {
    let room = height - m.diff_row - 2. * m.diff_card_padding;
    let summary = room - m.diff_card_header - m.diff_strip;
    let controls = m.button_height + 2. * m.control_border;
    if summary >= controls {
        return summary.min(m.diff_card_header + 2. * m.diff_card_inset);
    }
    let header = (room - m.diff_strip).clamp(controls, m.diff_card_header);
    m.diff_collapsed_row -= m.diff_card_header - header;
    m.diff_card_header = header;
    m.diff_strip = (room - header).clamp(0., m.diff_strip);
    0.
}

pub(super) struct Layout {
    pub left: f32,
    pub gap: f32,
    pub end: f32,
    pub icon: bool,
    pub compact_button: bool,
}

impl Layout {
    pub fn fit(width: f32, status: bool, edit: bool, button: Option<f32>, m: &Metrics) -> Self {
        let end = (m.diff_card_header - m.button_height) / 2.;
        let name = 4. * m.icon_size;
        let check = if status {
            m.diff_card_icon_x - m.diff_card_check_x
        } else {
            0.
        };
        let pencil = if edit { m.button_height } else { 0. };
        let lead = m.diff_card_check_x + check + (m.diff_card_name_x - m.diff_card_icon_x);
        let available = width - lead - pencil - name;
        let gap = if edit { m.diff_pencil_gap } else { 0. };
        let full = button.map_or(m.diff_card_inset, |w| w + end + gap);
        let compact_button = button.is_some() && full > available;
        let gap = if compact_button {
            2. * m.control_border
        } else {
            gap
        };
        let end = if compact_button {
            m.diff_card_inset
        } else {
            end
        };
        let icon = if compact_button {
            available >= gap + m.button_height + end
        } else {
            available >= full
        };
        Self {
            left: if icon {
                m.diff_card_check_x
            } else {
                m.diff_card_inset
            },
            gap,
            end,
            icon,
            compact_button,
        }
    }

    pub fn button(
        &self,
        id: gpui::ElementId,
        conflict: bool,
        focused: bool,
        theme: &Theme,
        m: &Metrics,
    ) -> gpui::Stateful<gpui::Div> {
        let (label, glyph, width) = if conflict {
            ("Mark Resolved", "weep/check", m.merge_mark_width)
        } else {
            ("Revert", "expui/general/undo", m.diff_revert_width)
        };
        let button = crate::dialog::button_frame(
            id,
            crate::dialog::ButtonKind::Secondary,
            focused,
            theme,
            m,
        )
        .mr(px(self.end));
        if self.compact_button {
            button
                .w(px(m.button_height))
                .px_0()
                .tooltip(crate::tooltip::Tooltip::text(label))
                .child(crate::assets::icon(
                    glyph,
                    m.icon_size,
                    theme.button_secondary_text,
                ))
        } else {
            button.w(px(width)).child(label)
        }
    }
}

pub(super) fn details(
    source: &DiffSource,
    display: Option<&StatusEntry>,
    theme: &Theme,
    m: &Metrics,
) -> gpui::Div {
    let old_name = display.and_then(|e| e.old_path.as_ref()?.file_name());
    let label = |text| {
        div()
            .min_w_0()
            .overflow_hidden()
            .text_color(theme.text_secondary)
            .child(crate::label::fitted(text).middle())
    };
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .overflow_hidden()
        .gap(px(m.git_old_name_gap))
        .when(
            display.is_some_and(|e| e.status == Status::Recreated),
            |d| d.child(label("Deletion staged".to_owned()).text_color(theme.git_deleted_text)),
        )
        .children(old_name.map(|o| label(format!("({})", o.to_string_lossy())).line_through()))
        .children(source.folder.clone().map(label))
}

fn header_top(top: Pixels, bottom: Pixels, view: Pixels, height: Pixels) -> Pixels {
    view.min(bottom - height).max(top)
}

pub(super) fn pinned(
    card: gpui::Div,
    header: impl IntoElement + 'static,
    theme: &Theme,
    m: &Metrics,
) -> gpui::Div {
    let height = px(m.diff_card_header + m.diff_strip);
    let stroke = px(m.control_border);
    let color = theme
        .border
        .opacity(crate::theme::metrics::DIFF_FRAME_OPACITY);
    let header = div()
        .flex()
        .flex_col()
        .h(height)
        .block_mouse_except_scroll()
        .bg(theme.island_background)
        .child(header)
        .child(div().h(px(m.diff_strip)).bg(theme.background_secondary));

    // Position the same controls for painting and hit testing, above the scrolling lines.
    card.relative().pt(height).child(
        canvas(
            move |bounds, window, cx| {
                let clip = window.content_mask().bounds;
                let y = header_top(bounds.top(), bounds.bottom(), clip.top(), height);
                let mut header = header
                    .w(bounds.size.width)
                    .when(y > bounds.top(), |h| {
                        h.child(div().absolute().top(height).w_full().h(stroke).bg(color))
                    })
                    .into_any_element();
                header.prepaint_as_root(
                    point(bounds.left(), y),
                    bounds.size.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                header
            },
            |_, mut header, window, cx| header.paint(window, cx),
        )
        .absolute()
        .inset_0(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn short_comparisons_leave_a_line_visible_below_the_pinned_header() {
        for zoom in [0.8, 1., 1.2, 1.55, 2.] {
            let mut m = Metrics::at(zoom);
            m.diff_row = 26. * zoom;
            let height = 58. * zoom;
            assert_eq!(fit_height(height, &mut m), 0.);
            assert!(m.diff_card_header >= m.button_height + 2. * m.control_border);
            assert!(
                m.diff_card_header + m.diff_strip + m.diff_row + 2. * m.diff_card_padding
                    <= height + 0.01
            );
            let mut m = Metrics::at(zoom);
            let header = m.diff_card_header;
            let strip = m.diff_strip;
            assert_eq!(fit_height(80. * zoom, &mut m), 0.);
            assert_eq!((m.diff_card_header, m.diff_strip), (header, strip));
            assert_eq!(
                fit_height(170. * zoom, &mut m),
                header + 2. * m.diff_card_inset
            );
        }
    }

    #[test]
    fn the_summary_shrinks_before_the_controls_and_numbers() {
        let mut m = Metrics::at(1.);
        let first = m.diff_card_header + m.diff_strip + m.diff_row + 2. * m.diff_card_padding;
        let summary = fit_height(first + 38., &mut m);
        assert!(summary >= m.checkbox && summary <= 38.);
    }

    #[test]
    fn the_filename_keeps_space_next_to_the_staging_and_edit_buttons() {
        for zoom in [0.8, 1., 1.15, 1.55, 2.] {
            let m = Metrics::at(zoom);
            let short = Layout::fit(113. * zoom, true, true, Some(m.diff_revert_width), &m);
            assert!(short.compact_button);
            assert!(!short.icon);
            let snapshot = Layout::fit(113. * zoom, false, true, None, &m);
            assert!(!snapshot.icon);
            let wide = Layout::fit(480. * zoom, true, true, Some(m.merge_mark_width), &m);
            assert!(wide.icon && !wide.compact_button);
            assert_eq!(wide.left, m.diff_card_check_x);
            assert_eq!(wide.end, (m.diff_card_header - m.button_height) / 2.);
        }
    }

    #[test]
    fn a_scrolled_header_stays_inside_its_own_card() {
        let y = |top, bottom| header_top(px(top), px(bottom), px(141.), px(51.));
        assert_eq!(y(344., 720.), px(344.));
        assert_eq!(y(141., 600.), px(141.));
        assert_eq!(y(-8409., 24937.), px(141.));
        assert_eq!(y(-500., 185.), px(134.));
        assert_eq!(y(-500., 110.), px(59.));
    }
}
