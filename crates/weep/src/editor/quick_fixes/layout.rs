use gpui::{point, px, size, Bounds, Pixels};

use crate::theme::Metrics;

pub(super) struct FixLayout {
    view: Bounds<Pixels>,
    anchor: Bounds<Pixels>,
    pub menu: Bounds<Pixels>,
    pub page: usize,
}

impl FixLayout {
    pub fn place(
        view: Bounds<Pixels>,
        anchor: Bounds<Pixels>,
        width: Pixels,
        count: usize,
        header: bool,
        m: &Metrics,
    ) -> Self {
        let header = if header {
            m.quick_fix_header_height + 1.
        } else {
            0.
        };
        let frame = px(2. + header + 2. * m.quick_fix_list_pad_y + m.quick_fix_footer_height);
        let row = px(m.quick_fix_row);
        let above = anchor.top() - view.top();
        let below = view.bottom() - anchor.bottom();
        let room = above
            .max(below)
            .min(view.size.height)
            .min(px(m.smart_popup_max_height));
        let page = ((f32::from(room - frame) / m.quick_fix_row).floor() as usize).clamp(1, count);
        let height = frame + row * page as f32;
        let width = width.min(view.size.width);
        let x = anchor.left().min(view.right() - width).max(view.left());
        let y = if height <= below || below >= above {
            anchor.bottom()
        } else {
            anchor.top() - height
        };
        let y = y.min(view.bottom() - height).max(view.top());
        Self {
            view,
            anchor,
            menu: Bounds::new(point(x, y), size(width, height)),
            page,
        }
    }

    /// Keep the action under the pointer when the language server sends its preview.
    pub fn preview(
        &self,
        desired: gpui::Size<Pixels>,
        one_line: Pixels,
        gap: Pixels,
    ) -> Option<Bounds<Pixels>> {
        let menu = self.menu;
        let view = self.view;
        let preferred = desired.width.max(menu.size.width);
        let desired = desired.height;
        let width = menu.size.width;
        let above = menu.top().min(self.anchor.top()) - view.top() - gap;
        let below = view.bottom() - menu.bottom().max(self.anchor.bottom()) - gap;
        let after = menu.top() >= self.anchor.bottom();
        let left = menu.left() - gap;
        let right = menu.right() + gap;
        let beside = if left - width >= view.left() {
            let width = preferred.min(left - view.left());
            Some((left - width, width))
        } else if right + width <= view.right() {
            Some((right, preferred.min(view.right() - right)))
        } else {
            None
        };
        if let Some((x, width)) = beside {
            if self.anchor.size.height == px(0.) || desired > above.max(below) {
                let height = desired.min(view.size.height);
                let y = (menu.top() + gap).min(view.bottom() - height);
                return Some(Bounds::new(point(x, y), size(width, height)));
            }
        }
        let height = desired.min(above.max(below));
        if height < one_line {
            return None;
        }
        let y = if below >= height && (after || above < height) {
            view.bottom() - below
        } else {
            view.top() + above - height
        };
        let width = preferred.min(view.size.width);
        let x = menu.left().min(view.right() - width);
        Some(Bounds::new(point(x, y), size(width, height)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn inside(view: Bounds<Pixels>, child: Bounds<Pixels>) {
        assert!(child.left() >= view.left() && child.top() >= view.top());
        assert!(child.right() <= view.right() && child.bottom() <= view.bottom());
    }

    #[test]
    fn a_docked_editor_can_open_the_full_menu_to_the_left() {
        let m = Metrics::at(1.2);
        let view = rect(-812., -80., 1244., 771.);
        let caret = rect(250., 136., 10., 31.);
        let layout = FixLayout::place(view, caret, px(615.), 1, true, &m);
        inside(view, layout.menu);
        assert_eq!(layout.menu.size.width, px(615.));
        assert_eq!(layout.menu.top(), caret.bottom());
        let preview = layout
            .preview(size(px(330.), px(46.)), px(46.), px(12.))
            .unwrap();
        inside(view, preview);
        assert!(preview.top() > layout.menu.bottom());
    }

    #[test]
    fn a_preview_can_use_the_space_beside_a_short_title() {
        let view = rect(0., 0., 820., 380.);
        let caret = rect(720., 120., 14., 40.);
        let layout = FixLayout::place(view, caret, px(390.), 6, true, &Metrics::at(1.55));
        for width in [190., 470., 1400.] {
            let preview = layout
                .preview(size(px(width), px(56.)), px(56.), px(15.))
                .unwrap();
            inside(view, preview);
            assert_eq!(preview.size.width, px(width.clamp(390., 820.)));
            assert_eq!(preview.right(), layout.menu.right());
        }
    }

    #[test]
    fn a_large_fix_list_scrolls_and_leaves_the_preview_outside_the_menu() {
        for zoom in [0.8, 1.1, 1.55, 2.] {
            let m = Metrics::at(zoom);
            for h in [320., 450., 750., 1110.] {
                let view = rect(0., 0., 770., h);
                for y in [-50., 0., h * 0.3, h * 0.5, h - 24., h + 30.] {
                    let caret = rect(635., y, 14., 24. * zoom);
                    let layout = FixLayout::place(view, caret, px(1018.), 60, true, &m);
                    inside(view, layout.menu);
                    assert!((1..60).contains(&layout.page));
                    if let Some(preview) =
                        layout.preview(size(px(800.), px(1000.)), px(32. * zoom), px(10. * zoom))
                    {
                        inside(view, preview);
                        assert!(
                            preview.bottom() < layout.menu.top()
                                || preview.top() > layout.menu.bottom()
                        );
                        assert!(preview.size.height >= px(32. * zoom));
                    }
                }
            }
        }
    }
}
