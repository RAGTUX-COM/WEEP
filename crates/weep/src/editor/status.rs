mod toolbar;

use super::*;
use weep_git::{Hunk, HunkKind};

pub(super) struct Bar {
    index: usize,
    kind: HunkKind,
    span: Range<Pixels>,
}

fn bars(
    map: &DisplayMap,
    hunks: &[Hunk],
    visible: Range<usize>,
    conflicts: &[usize],
    deletion_height: Pixels,
) -> Vec<Bar> {
    if hunks.is_empty() || map.rows.is_empty() || visible.is_empty() {
        return Vec::new();
    }
    let first = map.at(visible.start).0;
    let last = map.at(visible.end - 1).0 + 1;
    let start = hunks.partition_point(|h| h.row + h.rows < first);
    let mut bars = Vec::new();
    for (index, h) in hunks.iter().enumerate().skip(start) {
        if h.row > last {
            break;
        }
        let end = h.row + h.rows;
        let next = conflicts.partition_point(|&row| row < h.row);
        if conflicts
            .get(next)
            .is_some_and(|&row| row < end.max(h.row + 1))
        {
            continue;
        }
        let top = map.top(map.display_row(h.row, 0));
        let span = if h.rows == 0 {
            let from = (top - deletion_height / 2.).max(px(0.));
            from..from + deletion_height
        } else {
            let Some(row) = map.rows.get(end - 1) else {
                continue;
            };
            let bottom = map.top(row.display_start + row.segments.len());
            if bottom <= top {
                continue;
            }
            top..bottom
        };
        bars.push(Bar {
            index,
            kind: h.kind,
            span,
        });
    }
    bars
}

impl EditorView {
    pub(super) fn close_status(&mut self, cx: &mut Context<Self>) -> bool {
        if self.status_popup.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn step_status_popup(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(ix) = self.status_popup.and_then(|i| i.checked_add_signed(by)) {
            self.show_status(ix, cx);
        }
    }

    pub(super) fn show_status(&mut self, ix: usize, cx: &mut Context<Self>) {
        let doc = self.document.read(cx);
        let Some(hunk) = doc.hunks.get(ix) else {
            return;
        };
        let row = hunk.row;
        let offset = doc.buffer.line_to_char(row);
        self.reveal(offset, cx);
        self.status_popup = Some(ix);
        self.wheel = None;
        self.sync_map(cx);
        let start = self.map.top(self.map.display_row(row, 0));
        let m = cx.global::<Metrics>();
        let room = px(m.line_status_popup_above)
            + self.top_inset
            + self.line_height() * self.sticky_rows.len() as f32;
        let bottom = start + self.line_height() * 2.;
        if start < self.scroll_y + room || bottom > self.scroll_y + self.last_bounds.size.height {
            let max = self.max_scroll_y(cx);
            self.scroll_y = (start - room - self.line_height()).clamp(self.min_scroll_y(), max);
        }
        cx.notify();
    }

    pub(super) fn can_revert_status(&self, index: usize, cx: &App) -> bool {
        let doc = self.document.read(cx);
        !self.read_only && !doc.is_read_only() && doc.can_revert_hunk(index)
    }

    pub(super) fn revert_status(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.status_popup != Some(index) || !self.can_revert_status(index, cx) {
            return;
        }
        let Some(edit) = self.document.read(cx).hunk_edit(index) else {
            return;
        };
        self.status_popup = None;
        self.replace_ranges_in_place(vec![edit], cx);
    }

    fn status_left(&self) -> Pixels {
        if self.blame.is_some() {
            self.last_bounds.left() + self.text_offset() + px(self.tm.blame_bar_x)
        } else {
            self.last_bounds.left() + px(self.tm.line_status_x)
        }
    }

    pub(super) fn status_at(&self, position: Point<Pixels>) -> Option<usize> {
        if self.tm.cell.is_some() || !self.last_bounds.contains(&position) {
            return None;
        }
        let x = position.x - self.status_left();
        let y = position.y - self.last_bounds.top();
        if x < px(0.)
            || x >= px(self.tm.line_status_hit)
            || y < self.line_height() * self.sticky_rows.len() as f32
        {
            return None;
        }
        self.status_bars
            .iter()
            .find(|bar| bar.span.contains(&(y + self.scroll_y)))
            .map(|bar| bar.index)
    }

    pub(super) fn layout_status_bars(&mut self, conflicts: &[usize], cx: &App) {
        if self.tm.line_status_hit <= 0. {
            self.status_bars.clear();
            return;
        }
        self.status_bars = bars(
            &self.map,
            &self.document.read(cx).hunks,
            self.map
                .visible_rows(self.scroll_y, self.last_bounds, self.last_bounds),
            conflicts,
            px(cx.global::<Metrics>().line_status_deletion_height),
        );
    }

    pub(super) fn paint_status_bars(&self, window: &mut Window, theme: &Theme) {
        let origin = self.last_bounds.top() - self.scroll_y;
        let snap = |window: &Window, p: Pixels| px(skin::snap(window, p.into()));
        let left = snap(window, self.status_left());
        for bar in &self.status_bars {
            let width = snap(
                window,
                px(if self.status_popup == Some(bar.index) {
                    self.tm.line_status_active_width
                } else if self.status_hovered == Some(bar.index) {
                    self.tm.line_status_hover_width
                } else {
                    self.tm.line_status_width
                }),
            );
            let color = match bar.kind {
                HunkKind::Added => theme.git_added_bg,
                HunkKind::Modified => theme.git_modified_bg,
                HunkKind::Deleted => theme.git_deleted_bg,
            };
            let bounds = Bounds::from_corners(
                point(left, snap(window, origin + bar.span.start)),
                point(left + width, snap(window, origin + bar.span.end)),
            );
            if self.status_popup == Some(bar.index) && bar.kind != HunkKind::Deleted {
                let inner = px(self.tm.current_line_left);
                let wash = Bounds::from_corners(
                    point(left + inner, bounds.top()),
                    point(self.last_bounds.right() - inner, bounds.bottom()),
                );
                let color = match bar.kind {
                    HunkKind::Added => theme.diff_added_bg,
                    _ => theme.diff_modified_bg,
                };
                window.paint_quad(
                    fill(wash, color).corner_radii(Corners::all(px(self.tm.current_line_radius))),
                );
            }
            window.paint_quad(fill(bounds, color).corner_radii(Corners::all(width / 2.)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(old: &str, new: &str) -> Vec<Bar> {
        let mut map = DisplayMap {
            lh: 24.,
            ..Default::default()
        };
        map.rebuild(&Buffer::new(new), None);
        bars(
            &map,
            &weep_git::line_hunks(old, new),
            0..map.total,
            &[],
            px(12.),
        )
    }

    #[test]
    fn one_bar_per_change_with_the_gaps_left_open() {
        let marks = layout("a\nb\nc\nd\ne", "A\nB\nc\nd\nE");
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].span, px(0.)..px(48.));
        assert_eq!(marks[1].span, px(96.)..px(120.));
    }

    #[test]
    fn a_deletion_straddles_the_boundary_even_after_the_last_row() {
        let marks = layout("a\nb\nc\nd\ne", "b\nd\n");
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0].span, px(0.)..px(12.));
        assert_eq!(marks[1].span, px(18.)..px(30.));
        assert_eq!(marks[2].span, px(42.)..px(54.));
    }

    #[test]
    fn a_wrap_continues_the_bar_but_an_unrelated_preview_does_not() {
        let text = "a\nb c d e f g h i j k l\nc\nd";
        let mut map = DisplayMap {
            lh: 20.,
            lens_h: 16.,
            lenses: vec![1],
            blocks: vec![(1, 2)],
            ..Default::default()
        };
        map.rebuild(&Buffer::new(text), Some(8));
        let changes = weep_git::line_hunks("a\nb\nc\nD", text);
        let marks = bars(&map, &changes, 3..map.total, &[3], px(12.));
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].span.start, px(36.));
        assert_eq!(marks[0].span.end, map.top(map.block_start(1).unwrap()));
        assert!(marks[0].span.end > px(56.));
    }
}
