//! Selecting the preview's text with the mouse, and copying it.
//!
//! The model (places, words, the copied text) is `weep_markdown::select`;
//! this is its gpui side. Each text the preview paints is tracked as it is
//! prepainted ([`Paint::track`]), with its place (block, piece) and its
//! `TextLayout`, so a press finds the nearest text and the byte under the
//! pointer (gpui's `TextLayout::index_for_position`, as Zed's preview does;
//! it measures from the left, so a centred or right-aligned row's pointer is
//! moved by the row's offset first, [`row_offset`]).
//! A press puts the caret there (Shift extends, a double press takes a word,
//! a triple one the whole text: a paragraph, a heading, a cell, a code
//! block); a drag takes everything between, across blocks, and scrolls the
//! preview while the pointer is past its top or bottom. The selection is
//! painted as its runs' background in the theme's selection colour; the
//! `copy` action (Ctrl+C, Cmd+C) copies it as plain text and `select-all`
//! takes the whole page. A link still opens on a click: on a press and
//! release with no drag, Shift or double press between.

use super::MarkdownPreview;
use crate::text_rows::{paint_ranges, row_offset};
use gpui::{
    canvas, div, point, prelude::*, px, AnyElement, App, ClipboardItem, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TextAlign, TextLayout, TextRun,
    Window,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use weep_markdown::select::{self as model, Selection, Spot};

/// How far the pointer moves with the button down before a press is a
/// drag, in px (an estimate, `docs/fleet-probe.md`).
const DRAG_THRESHOLD: f32 = 3.;
/// A drag past the view's top or bottom scrolls this share of its distance
/// past the edge each frame, at most [`AUTOSCROLL_MAX`] px (estimates).
const AUTOSCROLL_RATE: f32 = 0.25;
const AUTOSCROLL_MAX: f32 = 48.;

/// The texts prepainted in the last frame, by (block, piece).
#[derive(Default)]
pub(super) struct Hits(RefCell<Vec<Hit>>);

/// A text's place (block, piece), its layout and its alignment.
type Hit = ((usize, usize), TextLayout, TextAlign);

impl Hits {
    pub(super) fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The place nearest to `p`: in the text under it, else in the nearest
    /// text, at the byte nearest to `p` within it.
    fn spot(&self, p: Point<Pixels>) -> Option<Spot> {
        let hits = self.0.borrow();
        let distance = |layout: &TextLayout| {
            let b = layout.bounds();
            let dx = f32::from((b.left() - p.x).max(p.x - b.right()).max(px(0.)));
            let dy = f32::from((b.top() - p.y).max(p.y - b.bottom()).max(px(0.)));
            dx * dx + dy * dy
        };
        let ((block, piece), layout, align) = hits
            .iter()
            .min_by(|a, b| distance(&a.1).total_cmp(&distance(&b.1)))?;
        let b = layout.bounds();
        let y = p.y.clamp(b.top(), (b.bottom() - px(1.)).max(b.top()));
        let x = p.x.clamp(b.left(), b.right()) - row_offset(layout, *align, y);
        let inside = point(x.max(b.left()), y);
        let ix = layout
            .index_for_position(inside)
            .unwrap_or_else(|ix| ix)
            .min(layout.len());
        Some(Spot::new(*block, *piece, ix))
    }
}

/// What the blocks are painted with for the selection, shared by a frame's
/// list items.
pub(super) struct Paint {
    pub hits: Rc<Hits>,
    pub selection: Option<Selection>,
    pub color: Hsla,
}

impl Paint {
    /// `runs` over a text `len` bytes long, piece `piece` of block `block`,
    /// with the selected part on the selection's colour.
    pub(super) fn runs(
        &self,
        block: usize,
        piece: usize,
        len: usize,
        runs: Vec<TextRun>,
    ) -> Vec<TextRun> {
        match self.selection.and_then(|s| s.in_piece(block, piece, len)) {
            Some(range) => paint_runs(runs, range, self.color),
            None => runs,
        }
    }

    /// The selection's boxes for a text aligned by `align` (not left),
    /// piece `piece` of block `block`, `len` bytes long, laid out in
    /// `layout`, painted behind its glyphs.
    pub(super) fn boxes(
        &self,
        block: usize,
        piece: usize,
        len: usize,
        layout: TextLayout,
        align: TextAlign,
    ) -> Option<AnyElement> {
        let range = self.selection?.in_piece(block, piece, len)?;
        let color = self.color;
        Some(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    paint_ranges(&layout, align, &[(range.clone(), color)], px(0.), window);
                },
            )
            .absolute()
            .size_full()
            .into_any_element(),
        )
    }

    /// `element`, which paints the text laid out in `layout`, tracked as
    /// piece `piece` of block `block` once prepainted.
    /// `align` is the text's alignment as its element paints it.
    pub(super) fn track(
        &self,
        block: usize,
        piece: usize,
        layout: TextLayout,
        align: TextAlign,
        element: AnyElement,
    ) -> AnyElement {
        let hits = self.hits.clone();
        div()
            .on_children_prepainted(move |_, _, _| {
                hits.0
                    .borrow_mut()
                    .push(((block, piece), layout.clone(), align));
            })
            .child(element)
            .into_any_element()
    }
}

/// `runs` split at `range`'s ends, the runs inside it on `color`.
fn paint_runs(runs: Vec<TextRun>, range: Range<usize>, color: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0;
    for run in runs {
        let (start, end) = (at, at + run.len);
        at = end;
        let cuts = [
            start,
            range.start.clamp(start, end),
            range.end.clamp(start, end),
            end,
        ];
        for w in cuts.windows(2) {
            if w[1] > w[0] {
                let mut part = run.clone();
                part.len = w[1] - w[0];
                if w[0] >= range.start && w[1] <= range.end {
                    part.background_color = Some(color);
                }
                out.push(part);
            }
        }
    }
    out
}

/// The preview's selection and the press making it.
#[derive(Default)]
pub(super) struct Selecting {
    pub selection: Option<Selection>,
    pub hits: Rc<Hits>,
    /// The press under way: where it was and whether it became a drag.
    drag: Option<(Point<Pixels>, bool)>,
    /// Whether the last press may follow a link: a single one, without
    /// Shift, released without a drag.
    follow: bool,
}

impl Selecting {
    pub(super) fn follows_link(&self) -> bool {
        self.follow
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// A parse changed blocks from `first` on: a selection reaching them
    /// goes (its places may name other text now).
    pub(super) fn blocks_changed(&mut self, first: usize) {
        if self.selection.is_some_and(|s| s.ordered().1.block >= first) {
            self.selection = None;
        }
    }
}

impl MarkdownPreview {
    pub(super) fn select_down(&mut self, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let s = &mut self.selecting;
        let Some(spot) = s.hits.spot(e.position) else {
            s.selection = None;
            return;
        };
        s.follow = e.click_count == 1 && !e.modifiers.shift;
        s.selection = match e.click_count {
            1 if e.modifiers.shift => Some(match s.selection {
                Some(sel) => Selection { head: spot, ..sel },
                None => Selection::caret(spot),
            }),
            1 => Some(Selection::caret(spot)),
            n => model::piece_text(&self.parsed.blocks, spot.block, spot.piece).map(|text| {
                let range = if n == 2 {
                    model::word_at(&text, spot.offset)
                } else {
                    0..text.len()
                };
                Selection {
                    anchor: Spot {
                        offset: range.start,
                        ..spot
                    },
                    head: Spot {
                        offset: range.end,
                        ..spot
                    },
                }
            }),
        };
        s.drag = Some((e.position, false));
        cx.notify();
    }

    fn select_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let s = &mut self.selecting;
        let Some((origin, moved)) = &mut s.drag else {
            return;
        };
        if !*moved {
            let d = position - *origin;
            if f32::from(d.x).hypot(f32::from(d.y)) < DRAG_THRESHOLD {
                return;
            }
            *moved = true;
            s.follow = false;
        }
        if let (Some(sel), Some(spot)) = (&mut s.selection, s.hits.spot(position)) {
            if sel.head != spot {
                sel.head = spot;
                cx.notify();
            }
        }
    }

    fn select_up(&mut self, cx: &mut Context<Self>) {
        if self.selecting.drag.take().is_some() {
            cx.notify();
        }
    }

    /// While a drag is past the view's top or bottom: the selection taken to
    /// the text nearest the pointer, the view scrolled towards it, and
    /// another frame asked for. Called before the frame's texts are laid
    /// out again, so the last frame's places still hold.
    pub(super) fn autoscroll(&mut self, window: &mut Window) {
        if !matches!(self.selecting.drag, Some((_, true))) {
            return;
        }
        let p = window.mouse_position();
        let view = self.list.viewport_bounds();
        let past = if p.y < view.top() {
            p.y - view.top()
        } else if p.y > view.bottom() {
            p.y - view.bottom()
        } else {
            return;
        };
        if let (Some(sel), Some(spot)) =
            (&mut self.selecting.selection, self.selecting.hits.spot(p))
        {
            sel.head = spot;
        }
        let step = (f32::from(past) * AUTOSCROLL_RATE).clamp(-AUTOSCROLL_MAX, AUTOSCROLL_MAX);
        self.list.scroll_by(px(step));
        window.request_animation_frame();
    }

    /// The pointer followed outside the preview too while the button is
    /// down: a drag goes on over other panes and past the window's edge.
    pub(super) fn drag_listener(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.selecting.dragging().then(|| {
            let entity = cx.entity().downgrade();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let moved = entity.clone();
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx: &mut App| {
                        if phase.bubble() {
                            moved
                                .update(cx, |this, cx| match e.pressed_button {
                                    Some(MouseButton::Left) => this.select_move(e.position, cx),
                                    _ => this.select_up(cx),
                                })
                                .ok();
                        }
                    });
                    let up = entity.clone();
                    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx: &mut App| {
                        if phase.bubble() && e.button == MouseButton::Left {
                            up.update(cx, |this, cx| this.select_up(cx)).ok();
                        }
                    });
                },
            )
            .absolute()
            .size_0()
            .into_any_element()
        })
    }

    /// `copy`: the selection as plain text on the clipboard.
    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        let Some(sel) = self.selecting.selection else {
            return;
        };
        let text = model::copy_text(&self.parsed.blocks, &sel);
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// `select-all`: the whole page's text.
    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selecting.selection = model::select_all(&self.parsed.blocks);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{font, hsla};

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: font("x"),
            color: hsla(0., 0., 0., 1.),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    #[test]
    fn runs_split_at_the_selection() {
        let c = hsla(0.5, 0.5, 0.5, 1.);
        let out = paint_runs(vec![run(4), run(6)], 2..7, c);
        let parts: Vec<_> = out
            .iter()
            .map(|r| (r.len, r.background_color.is_some()))
            .collect();
        assert_eq!(parts, [(2, false), (2, true), (3, true), (3, false)]);
        let out = paint_runs(vec![run(4)], 0..4, c);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].background_color, Some(c));
    }
}
