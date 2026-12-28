use super::*;
use gpui::{canvas, AnyElement, MouseMoveEvent, MouseUpEvent};

pub(super) struct Drag {
    clicks: usize,
    origin: Range<usize>,
    pointer: Option<Point<Pixels>>,
}

fn unit(text: &TextEditor, hit: usize, clicks: usize) -> Range<usize> {
    match clicks {
        0 | 1 => hit..hit,
        2 => text.word_range_at(hit),
        _ => text.line_range(text.buffer.offset_to_point(hit).row),
    }
}

impl Reader {
    pub(super) fn press(&mut self, hit: usize, clicks: usize, extend: bool) {
        let span = unit(&self.text, hit, clicks);
        let anchor = if extend {
            self.text.selection().anchor
        } else {
            span.start
        };
        self.text.select(anchor, span.end);
        self.drag = Some(Drag {
            clicks,
            origin: if extend { anchor..anchor } else { span },
            pointer: None,
        });
    }

    fn extend(&mut self, at: Point<Pixels>) {
        let Some(drag) = &mut self.drag else { return };
        let Some((hit, _)) = self.viewport.screen.borrow().near(self.pane, at) else {
            return;
        };
        let span = unit(&self.text, hit.offset(&self.text), drag.clicks);
        if span.start < drag.origin.start {
            self.text.select(drag.origin.end, span.start);
        } else {
            self.text.select(drag.origin.start, span.end);
        }
        drag.pointer = Some(at);
    }
}

impl DiffView {
    fn drag_to(&mut self, at: Point<Pixels>, release: bool, cx: &mut Context<Self>) {
        if let Some(reader) = &mut self.reading {
            reader.extend(at);
            if !reader.text.selection().is_empty() {
                self.docs.current = None;
            }
            if release {
                reader.drag = None;
            }
            cx.notify();
        }
    }

    pub(in super::super) fn scroll_selection(&mut self, window: &mut Window) {
        let Some(reader) = self.reading.as_mut() else {
            return;
        };
        if !reader.focus.is_focused(window) {
            reader.drag = None;
            return;
        }
        let Some(at) = reader.drag.as_ref().and_then(|d| d.pointer) else {
            return;
        };
        reader.extend(at);
        let view = &reader.viewport;
        let screen = view.screen.borrow();
        let Some((_, area)) = screen.near(reader.pane, at) else {
            return;
        };
        let dx = crate::text_rows::drag_step(at.x - at.x.clamp(area.left(), area.right()));
        let mut moved = view.scroll(view.offset.get() + dx);
        let clip = self.scroll.bounds();
        let dy = crate::text_rows::drag_step(at.y - at.y.clamp(clip.top(), clip.bottom()));
        let dy = screen.limit_drag(dy);
        if dy != px(0.) {
            let mut offset = self.scroll.offset();
            let y = (offset.y - dy).clamp(-self.scroll.max_offset().y, px(0.));
            if offset.y != y {
                offset.y = y;
                self.scroll.set_offset(offset);
                moved = true;
            }
        }
        if moved {
            window.request_animation_frame();
        }
    }

    pub(super) fn drag_listener(&self, reader: &Reader, cx: &Context<Self>) -> Option<AnyElement> {
        reader.drag.as_ref()?;
        let view = cx.entity().downgrade();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let moved = view.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx: &mut App| {
                        if phase.capture() {
                            moved
                                .update(cx, |this, cx| {
                                    if e.pressed_button == Some(MouseButton::Left) {
                                        this.drag_to(e.position, false, cx);
                                    } else if let Some(reader) = &mut this.reading {
                                        reader.drag = None;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        }
                    });
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx: &mut App| {
                        if phase.capture() && e.button == MouseButton::Left {
                            view.update(cx, |this, cx| this.drag_to(e.position, true, cx))
                                .ok();
                        }
                    });
                },
            )
            .absolute()
            .size_0()
            .into_any_element(),
        )
    }
}
