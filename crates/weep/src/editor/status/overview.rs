use super::*;

#[derive(PartialEq)]
struct Track {
    generation: u64,
    bounds: Bounds<Pixels>,
    inset: Pixels,
    total: Pixels,
    scale: f32,
}

pub(in crate::editor) struct Overview {
    track: Track,
    marks: Vec<Bar>,
}

impl EditorView {
    pub(super) fn layout_overview(&mut self, conflicts: &[usize], window: &Window, cx: &App) {
        let tm = self.tm;
        let width = px(skin::snap(window, tm.scrollbar_mark_height));
        let zone = crate::scrollbar::zone(tm.scrollbar_thumb, cx.global::<Metrics>());
        let edge = (tm.scrollbar_mark_width + tm.scrollbar_mark_height).max(zone);
        let bounds = self.last_bounds;
        let scale = window.scale_factor();
        let height = ((bounds.size.height - self.bar_top - px(tm.scrollbar_mark_width)) * scale)
            .floor()
            / scale;
        let total = self.content_height(cx) + self.top_inset;
        let hunks = &self.document.read(cx).hunks;
        if !self.options.scrollbar_marks
            || self.embed.is_some()
            || tm.scrollbar_thumb <= 0.
            || hunks.is_empty()
            || height < width
            || bounds.size.width < px(edge) + width
            || total - bounds.size.height < px(1.)
        {
            self.status_overview = None;
            return;
        }
        let track = Track {
            generation: self.map.generation,
            bounds: Bounds::new(
                point(
                    px(skin::snap(window, f32::from(bounds.right()) - edge)) - width,
                    bounds.top() + self.bar_top,
                ),
                size(width, height),
            ),
            total,
            scale,
            inset: self.top_inset,
        };
        if self
            .status_overview
            .as_ref()
            .is_none_or(|o| o.track != track)
        {
            self.status_overview = Some(Overview::new(track, &self.map, hunks, conflicts));
        }
    }
}

impl Overview {
    fn new(track: Track, map: &DisplayMap, hunks: &[Hunk], conflicts: &[usize]) -> Self {
        let bounds = track.bounds;
        let minimum = bounds.size.width;
        let scale = bounds.size.height / track.total;
        let project = |y: Pixels| {
            ((bounds.top() + (track.inset + y) * scale) * track.scale).floor() / track.scale
        };
        let mut marks = bars(map, hunks, 0..map.total, conflicts, px(0.));
        for bar in &mut marks {
            let start = project(bar.span.start + px(map.lh)).min(bounds.bottom() - minimum);
            let extent = bar.span.end - bar.span.start - px(map.lh);
            let height = (extent * scale * track.scale).round() / track.scale;
            bar.span = start..(start + height.max(minimum)).min(bounds.bottom());
        }
        marks.dedup_by(|later, first| {
            if later.span.start != first.span.start {
                return false;
            }
            if later.span.end > first.span.end {
                std::mem::swap(first, later);
            }
            true
        });
        Self { track, marks }
    }

    pub(super) fn hit(&self, position: Point<Pixels>) -> Option<usize> {
        let bounds = self.track.bounds;
        if position.x < bounds.left() - bounds.size.width || position.x >= bounds.right() {
            return None;
        }
        let end = self
            .marks
            .partition_point(|bar| bar.span.start <= position.y);
        self.marks[..end]
            .last()
            .filter(|bar| bar.span.contains(&position.y))
            .map(|bar| bar.index)
    }

    pub(in crate::editor) fn paint(&self, window: &mut Window, theme: &Theme) {
        let bounds = self.track.bounds;
        for bar in &self.marks {
            let rect = Bounds::from_corners(
                point(bounds.left(), bar.span.start),
                point(bounds.right(), bar.span.end),
            );
            window.paint_quad(fill(rect, bar.color(theme)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(lines: usize) -> Track {
        Track {
            generation: 1,
            bounds: Bounds::new(point(px(200.), px(60.)), size(px(2.), px(600.))),
            inset: px(0.),
            total: px(24. * lines as f32),
            scale: 1.,
        }
    }

    #[test]
    fn overview_opens_the_same_hunk_as_the_gutter_without_stealing_thumb_clicks() {
        let text = "one\na\nb\nc\nend\n";
        let hunks = weep_git::line_hunks("old\na\nx\ny\nend\ngone\n", text);
        let mut map = DisplayMap {
            lh: 24.,
            ..Default::default()
        };
        map.rebuild(&Buffer::new(text), None);
        let overview = Overview::new(track(60), &map, &hunks, &[]);
        assert_eq!(overview.marks.len(), 3);
        assert_eq!(overview.hit(point(px(201.), px(71.))), Some(0));
        assert_eq!(overview.hit(point(px(201.), px(80.))), None);
        assert_eq!(overview.hit(point(px(201.), px(98.))), Some(1));
        assert_eq!(overview.hit(point(px(204.), px(98.))), None);
        assert_eq!(overview.hit(point(px(201.), px(120.))), Some(2));
        let conflicts = Overview::new(track(60), &map, &hunks, &[3]);
        assert_eq!(conflicts.hit(point(px(201.), px(98.))), None);
    }

    #[test]
    fn a_long_change_does_not_disappear_behind_a_short_one_in_the_same_pixel() {
        let text = format!("changed\nsame\n{}", "new\n".repeat(200));
        let mut map = DisplayMap {
            lh: 24.,
            ..Default::default()
        };
        map.rebuild(&Buffer::new(&text), None);
        let hunks = weep_git::line_hunks("x\nsame\n", &text);
        let overview = Overview::new(track(6_000), &map, &hunks, &[]);
        assert_eq!(overview.hit(point(px(201.), px(76.))), Some(1));
    }

    #[test]
    fn dense_changes_fit_the_track() {
        let new = "a\nc\n".repeat(10_000);
        let mut map = DisplayMap {
            lh: 24.,
            ..Default::default()
        };
        map.rebuild(&Buffer::new(&new), None);
        let hunks = (0..10_000)
            .map(|i| Hunk {
                row: 2 * i + 1,
                rows: 1,
                kind: HunkKind::Modified,
                old: vec!["b".into()],
            })
            .collect::<Vec<_>>();
        let overview = Overview::new(track(new.lines().count()), &map, &hunks, &[]);
        assert!(overview.marks.len() <= 600);
        assert!(overview.marks.last().unwrap().span.end <= overview.track.bounds.bottom());
    }
}
