use super::{Metrics, Theme};
use gpui::{canvas, div, point, prelude::*, px, AvailableSpace, Pixels};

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
    fn a_scrolled_header_stays_inside_its_own_card() {
        let y = |top, bottom| header_top(px(top), px(bottom), px(141.), px(51.));
        assert_eq!(y(344., 720.), px(344.));
        assert_eq!(y(141., 600.), px(141.));
        assert_eq!(y(-8409., 24937.), px(141.));
        assert_eq!(y(-500., 185.), px(134.));
        assert_eq!(y(-500., 110.), px(59.));
    }
}
