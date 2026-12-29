use super::reading::{Row, Screen};
use super::{CardColumns, Metrics, Side, Theme, ViewOptions, WordSpan};
use crate::{scrollbar, theme::metrics::GIT_WHEEL_LINE};
use gpui::{
    canvas, div, point, prelude::*, px, size, AvailableSpace, Axis, Bounds, Div, ElementId, Pixels,
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

fn end_padding(m: &Metrics) -> Pixels {
    px(m.diff_marker_width.max(m.caret_width))
}

#[derive(Default)]
pub(super) struct Viewport {
    pub offset: Cell<Pixels>,
    limit: Cell<Pixels>,
    widths: [Cell<Pixels>; 2],
    pub advance: Cell<f32>,
    pub screen: RefCell<Screen>,
    pub reveal: Cell<Option<Range<usize>>>,
    pub hunk: Cell<Option<Range<usize>>>,
}

impl Viewport {
    pub fn scroll(&self, x: Pixels) -> bool {
        let x = x.clamp(px(0.), self.limit.get());
        self.offset.replace(x) != x
    }

    pub fn set_font(&self, advance: f32) {
        let prior = self.advance.replace(advance);
        if prior > 0. && prior != advance {
            self.offset.set(self.offset.get() * (advance / prior));
            self.reset_widths();
        }
    }

    pub fn reset_widths(&self) {
        for width in &self.widths {
            width.set(px(0.));
        }
    }

    fn measure(&self, side: usize, width: Pixels) {
        self.widths[side].set(self.widths[side].get().max(width));
    }

    fn range(&self, panes: &[Bounds<Pixels>; 2], margin: Pixels, m: &Metrics) -> Pixels {
        let padding = end_padding(m);
        self.widths
            .iter()
            .zip(panes)
            .fold(px(0.), |limit, (width, pane)| {
                let room = pane.size.width;
                if room > px(0.) && width.get() + padding > room {
                    limit.max(width.get() - room + margin.max(padding))
                } else {
                    limit
                }
            })
    }
}

impl CardColumns {
    pub fn cell(
        &self,
        side: &Side,
        row: Row,
        marks: Option<(usize, &[WordSpan])>,
        options: &ViewOptions,
        theme: &Theme,
        m: &Metrics,
    ) -> Div {
        let right = row.pane.right();
        let column = if right { &self.new } else { &self.old };
        let text = side.styled(theme, options);
        let layout = text.layout().clone();
        let scroll = self.viewport.clone();
        let inner = div()
            .relative()
            .left(-scroll.offset.get())
            .whitespace_nowrap()
            .flex_shrink_0()
            .min_w_full()
            .h(px(m.diff_row))
            .pr(end_padding(m));
        let content = match marks {
            Some((change, words)) if !words.is_empty() => {
                column.cell(inner, layout.clone(), change, words, theme, m)
            }
            _ => inner,
        }
        .child(scroll.surface(row, layout.clone()))
        .child(text);
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .h(px(m.diff_row))
            .mr(px(if right {
                m.diff_wash_edge
            } else {
                m.diff_number_gap
            }))
            .overflow_hidden()
            .cursor_text()
            .text_color(theme.editor_text)
            .child(content)
            .on_children_prepainted(move |_, _, _| {
                if let Some(line) = layout.line_layout_for_index(0) {
                    scroll.measure(usize::from(right), line.unwrapped_layout.width);
                }
            })
    }

    pub fn frame(
        &self,
        body: Div,
        card: usize,
        margin: Pixels,
        m: &Metrics,
        vertical: &gpui::ScrollHandle,
    ) -> Div {
        let vertical = vertical.clone();
        let m = *m;
        let columns = self.gutter;
        let scroll = self.viewport.clone();
        let wheel = scroll.clone();
        let step = px(if cfg!(target_os = "windows") {
            GIT_WHEEL_LINE
        } else {
            m.diff_row
        });
        let bars = canvas(
            move |bounds, window, cx| {
                let clip = window.content_mask().bounds;
                let half = (bounds.size.width - px(m.diff_separator)) / 2.;
                let bottom = clip.bottom().min(bounds.bottom());
                let height = px(scrollbar::zone(m.scrollbar_thumb, &m));
                let pane = |start: Pixels, end: Pixels| {
                    Bounds::new(
                        point(start, bottom - height),
                        size((end - start).max(px(0.)), height),
                    )
                };
                let panes = [
                    pane(
                        bounds.left() + px(m.diff_old_text_x),
                        bounds.left() + half
                            - px(columns.old_width + columns.old_gap + m.diff_number_gap),
                    ),
                    pane(
                        bounds.right() - half + px(columns.text_start),
                        bounds.right() - px(m.diff_wash_edge),
                    ),
                ];
                let limit = scroll.range(&panes, margin, &m);
                scroll.limit.set(limit);
                if scroll.scroll(scroll.offset.get()) {
                    window.request_animation_frame();
                }
                scroll.finish_screen(&vertical, margin, &m, window);
                if limit == px(0.)
                    || m.scrollbar_thumb <= 0.
                    || bottom - height < bounds.top().max(clip.top())
                {
                    return Vec::new();
                }
                let theme = cx.global::<Theme>().clone();
                let mut bars = Vec::with_capacity(2);
                for (i, pane) in panes.into_iter().enumerate() {
                    let width = pane.size.width;
                    if width <= px(0.) {
                        continue;
                    }
                    let scroller = scroll.clone();
                    let source = scrollbar::Source::Values {
                        extent: width.into(),
                        content: (width + limit).into(),
                        scroll: scroll.offset.get().into(),
                        set: Rc::new(move |x, window, _| {
                            if scroller.scroll(px(x)) {
                                window.refresh();
                            }
                        }),
                    };
                    let id =
                        ElementId::NamedInteger("diff-horizontal".into(), (2 * card + i) as u64);
                    let mut bar = scrollbar::bar(
                        id,
                        source,
                        Axis::Horizontal,
                        m.scrollbar_thumb,
                        false,
                        &theme,
                        &m,
                        window,
                        cx,
                    )
                    .w(width)
                    .h(height)
                    .into_any_element();
                    bar.prepaint_as_root(
                        pane.origin,
                        pane.size.map(AvailableSpace::Definite),
                        window,
                        cx,
                    );
                    bars.push(bar);
                }
                bars
            },
            |_, bars, window, cx| {
                for mut bar in bars {
                    bar.paint(window, cx);
                }
            },
        );
        body.relative()
            .on_scroll(move |event, window, cx| {
                let delta = event.delta.pixel_delta(step);
                let dx = if event.modifiers.shift && delta.x == px(0.) {
                    delta.y
                } else if delta.x.abs() >= delta.y.abs() {
                    delta.x
                } else {
                    return;
                };
                if dx != px(0.) && wheel.limit.get() > px(0.) {
                    if wheel.scroll(wheel.offset.get() - dx) {
                        window.refresh();
                    }
                    cx.stop_propagation();
                }
            })
            .child(bars.absolute().inset_0())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_outside_the_visible_fold_still_sets_the_range_until_the_font_changes() {
        let view = Viewport::default();
        view.set_font(10.);
        view.measure(0, px(800.));
        view.offset.set(px(250.));
        view.set_font(10.);
        view.measure(0, px(40.));
        assert_eq!(view.widths[0].get(), px(800.));
        view.set_font(14.);
        assert_eq!(view.widths[0].get(), px(0.));
        assert_eq!(view.offset.get(), px(350.));
    }

    #[test]
    fn both_panes_leave_room_for_the_marker_or_caret_after_the_last_glyph() {
        let m = Metrics::at(1.1);
        for side in 0..2 {
            let view = Viewport::default();
            view.measure(side, px(330.));
            let limit = |width, metrics| {
                let pane = Bounds::new(point(px(0.), px(0.)), size(px(width), px(7.)));
                view.range(&[pane; 2], px(40.), metrics)
            };
            assert_eq!(limit(333., &m), px(37.));
            assert_eq!(limit(334., &m), px(36.));
            assert_eq!(limit(335., &m), px(0.));
            let wide_caret = Metrics {
                caret_width: 6.,
                ..m
            };
            assert_eq!(limit(335., &wide_caret), px(35.));
            assert_eq!(limit(336., &wide_caret), px(0.));
        }
    }

    #[test]
    fn both_sides_follow_the_longer_line_and_stop_when_the_window_fits() {
        let viewport = Viewport::default();
        let m = Metrics::at(1.);
        let room = |width| Bounds::new(point(px(0.), px(0.)), size(px(width), px(7.)));
        viewport.measure(0, px(120.));
        viewport.measure(1, px(195.));
        viewport.measure(1, px(42.));
        let limit = viewport.range(&[room(90.), room(85.)], px(10.), &m);
        assert_eq!(limit, px(120.));
        viewport.limit.set(limit);
        assert!(viewport.scroll(px(150.)));
        assert_eq!(viewport.offset.get(), limit);
        assert!(!viewport.scroll(px(130.)));
        viewport
            .limit
            .set(viewport.range(&[room(130.), room(200.)], px(10.), &m));
        assert!(viewport.scroll(viewport.offset.get()));
        assert_eq!(viewport.offset.get(), px(0.));
        assert!(!viewport.scroll(px(-1.)));
    }
}
