use super::*;
use crate::diff_words::{paired_words, InlineWords, Radii, Tone, Word, WordSpan};

pub(super) struct Preview {
    pub(super) current: Range<usize>,
    previous: Range<usize>,
    pub(super) detail: Detail,
    loading: Option<Task<()>>,
}

#[derive(Default)]
pub(super) struct Detail {
    pub(super) columns: usize,
    before: InlineWords,
    after: InlineWords,
}

impl Detail {
    fn build(h: &Hunk, rope: &weep_text::Rope, tab: usize) -> Self {
        let (before, after) = if h.kind == HunkKind::Modified {
            let new = (h.row..h.row + h.rows)
                .map(|r| rope.line(r).to_string())
                .collect::<Vec<_>>();
            paired_words(
                &h.old.iter().map(String::as_str).collect::<Vec<_>>(),
                &new.iter()
                    .map(|s| s.strip_suffix('\n').unwrap_or(s))
                    .collect::<Vec<_>>(),
            )
            .1
        } else {
            (Vec::new(), Vec::new())
        };
        let columns = h
            .old
            .iter()
            .map(|s| horizontal::columns([s.as_str()], tab))
            .max()
            .unwrap_or_default();
        Self {
            columns,
            before,
            after,
        }
    }
}

impl Preview {
    fn new(hunks: &[Hunk], index: usize) -> Self {
        let h = &hunks[index];
        let old_row = hunks[..index]
            .iter()
            .fold(h.row, |row, change| row + change.old.len() - change.rows);
        Self {
            current: h.row..h.row + h.rows,
            previous: old_row..old_row + h.old.len(),
            detail: Detail::default(),
            loading: None,
        }
    }

    pub(super) fn open(
        hunks: Arc<[Hunk]>,
        index: usize,
        rope: weep_text::Rope,
        tab: usize,
        cx: &mut Context<EditorView>,
    ) -> Self {
        let mut preview = Self::new(&hunks, index);
        if !preview.previous.is_empty() {
            preview.loading = Some(cx.spawn(async move |this, cx| {
                let detail = cx
                    .background_spawn(async move { Detail::build(&hunks[index], &rope, tab) })
                    .await;
                this.update(cx, |view, cx| {
                    let Some(p) = view.status_popup.as_mut().and_then(|p| p.preview.as_mut())
                    else {
                        return;
                    };
                    p.detail = detail;
                    p.loading = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        preview
    }

    pub(super) fn reserve(&self, blocks: &mut Vec<(usize, usize)>, toolbar: usize) -> usize {
        let mut leading = toolbar.saturating_sub(self.anchor_row());
        if !self.previous.is_empty() {
            if let Some(row) = self.current.end.checked_sub(1) {
                blocks.push((row, self.previous.len()));
            } else {
                leading += self.previous.len();
            }
        }
        leading
    }

    fn old_start(&self, map: &DisplayMap) -> usize {
        match self.current.end.checked_sub(1) {
            Some(row) => map
                .rows
                .get(row)
                .map_or(map.total, |r| r.display_start + r.segments.len()),
            None => map.leading.saturating_sub(self.previous.len()),
        }
    }

    fn anchor_row(&self) -> usize {
        self.current
            .start
            .saturating_sub(usize::from(self.current.is_empty()))
    }

    pub(super) fn anchor(&self, map: &DisplayMap) -> Pixels {
        if self.current.end == 0 {
            map.top(self.old_start(map))
        } else {
            map.top(map.display_row(self.anchor_row(), 0))
        }
    }

    pub(super) fn extent(&self, map: &DisplayMap) -> Range<Pixels> {
        let old = self.old_start(map);
        let start = if self.current.is_empty() {
            old
        } else {
            map.display_row(self.current.start, 0)
        };
        map.top(start)..map.top(old + self.previous.len())
    }

    pub(super) fn remove_space(&self, map: &DisplayMap, scroll: Pixels) -> Pixels {
        let top = map.top(self.old_start(map));
        let end = top + px(map.lh) * self.previous.len() as f32;
        let above = if self.current.end == 0 {
            top
        } else {
            map.top(map.leading)
        };
        scroll - (scroll.min(end) - top).max(px(0.)) - above
    }
}

struct Segment<'a> {
    line: &'a DisplayLine,
    shaped: &'a ShapedLine,
    start: usize,
    continues: bool,
    origin: Point<Pixels>,
}

impl Segment<'_> {
    fn highlights(
        &self,
        spans: &[WordSpan],
        height: Pixels,
        m: &Metrics,
        theme: &Theme,
        window: &Window,
    ) -> Vec<Word> {
        let end = self.start + self.line.char_to_source.last().copied().unwrap_or(0);
        let x = |byte: usize| {
            let i = self.line.display_byte_for_source_byte(byte - self.start);
            self.origin.x + self.shaped.x_for_index(i)
        };
        let first = spans.partition_point(|(range, _)| range.end < self.start);
        spans[first..]
            .iter()
            .take_while(|(r, _)| r.start <= end)
            .filter_map(|(r, tone)| {
                let a = r.start.max(self.start);
                let b = r.end.min(end);
                if a == b && (!r.is_empty() || (a == end && self.continues)) {
                    return None;
                }
                let left = x(a);
                let width = if a == b {
                    px(m.diff_marker_width)
                } else {
                    x(b) - left
                };
                let rect = Bounds::new(point(left, self.origin.y), size(width, height));
                Word::at(0, *tone, tone.word(theme), rect, window)
            })
            .collect()
    }
}

pub(in crate::editor) fn paint(
    editor: &Entity<EditorView>,
    frame: &Prepaint,
    bounds: Bounds<Pixels>,
    theme: &Theme,
    window: &mut Window,
    cx: &mut App,
) -> Option<Range<usize>> {
    let view = editor.read(cx);
    let popup = view.status_popup.as_ref()?;
    let p = popup.preview.as_ref()?;
    let doc = view.document.read(cx);
    let hunk = doc.hunks.get(popup.index)?;
    let m = cx.global::<Metrics>();
    let tm = frame.tm;
    let lh = px(tm.line_height);
    let map = &frame.map;
    let origin = bounds.top() - frame.scroll_y;
    let gutter = bounds.left() + frame.text_offset;
    let text_left = gutter + px(tm.gutter_width);
    let text_x = text_left - frame.scroll_x;
    let clip = ContentMask {
        bounds: Bounds::from_corners(point(text_left, bounds.top()), bounds.bottom_right()),
    };
    let extent = p.extent(map);
    let old = p.old_start(map);
    let split = map.top(old);
    let left = view.status_left() + px(tm.current_line_left);
    let right = bounds.right() - px(tm.current_line_left);
    let gap = px(skin::snap(window, 2. * m.zoom));
    let mut wash = |top: Pixels, bottom: Pixels, color| {
        if bottom > top && right > left {
            let rect =
                Bounds::from_corners(point(left, origin + top), point(right, origin + bottom));
            window.paint_quad(
                fill(rect, color).corner_radii(Corners::all(px(tm.current_line_radius))),
            );
        }
    };
    wash(
        extent.start,
        split,
        if hunk.kind == HunkKind::Added {
            theme.diff_added_bg
        } else {
            theme.diff_modified_bg
        },
    );
    wash(
        split + gap,
        extent.end,
        if hunk.kind == HunkKind::Deleted {
            theme.diff_deleted_bg
        } else {
            theme.text_primary.opacity(0.1)
        },
    );

    let mut current = Vec::new();
    for row in frame.rows.iter().filter(|r| p.current.contains(&r.row)) {
        let segment = Segment {
            line: &row.line,
            shaped: &row.shaped,
            start: row.byte_start,
            continues: row.continues,
            origin: point(text_x + px(row.wrap_x), origin + map.top(row.display)),
        };
        if let Some(spans) = p.detail.after.get(row.row - p.current.start) {
            current.push(segment.highlights(spans, lh, m, theme, window));
        }
    }

    let visible = map.visible_rows(frame.scroll_y, bounds, window.content_mask().bounds);
    let mut previous = Vec::new();
    let mut text = Vec::new();
    for d in old.max(visible.start)..(old + p.previous.len()).min(visible.end) {
        let i = d - old;
        let source = &hunk.old[i];
        let line = DisplayLine::with_start_column(source, 0, doc.buffer.indent.width);
        let shaped = shape_display_line(&line, &[], theme, tm.font_size, &frame.options, window);
        let inset = if i == 0 { gap } else { px(0.) };
        let y = origin + map.top(d) + inset;
        let segment = Segment {
            line: &line,
            shaped: &shaped,
            start: 0,
            continues: false,
            origin: point(text_x, y),
        };
        let deletion = [(0..source.len(), Tone::Deleted)];
        let spans = if hunk.kind == HunkKind::Deleted {
            &deletion[..]
        } else {
            p.detail.before.get(i).map_or(&[][..], Vec::as_slice)
        };
        previous.push(segment.highlights(spans, lh - inset, m, theme, window));
        let number = (frame.options.line_numbers != LineNumbers::Off).then(|| {
            let label = (p.previous.start + i + 1).to_string();
            shape_glyph(
                &label,
                theme.line_number,
                theme,
                tm.font_size,
                &frame.options,
                window,
            )
        });
        text.push((y - inset / 2., number, shaped));
    }
    let range = p.current.clone();
    let radii = Radii::from(m);
    let old_width = text
        .iter()
        .map(|(_, _, line)| line.width)
        .fold(px(0.), Pixels::max);
    if old_width > view.text_width {
        editor.update(cx, |e, _| e.text_width = old_width);
    }
    window.with_content_mask(Some(clip), |window| {
        for rows in [&current, &previous] {
            for i in 0..rows.len() {
                Word::paint_row(rows, i, radii, window);
            }
        }
    });
    for (y, number, shaped) in text {
        if let Some(label) = number {
            let x = gutter + px(tm.gutter_number_right) - label.width;
            let _ = label.paint(point(x, y), lh, TextAlign::Left, None, window, cx);
        }
        window.with_content_mask(Some(clip), |window| {
            let _ = shaped.paint(point(text_x, y), lh, TextAlign::Left, None, window, cx);
        });
    }
    Some(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(old: &str, new: &str, index: usize) -> (Preview, DisplayMap) {
        let buffer = Buffer::new(new);
        let hunks = weep_git::line_hunks(old, new);
        let mut preview = Preview::new(&hunks, index);
        preview.detail = Detail::build(&hunks[index], buffer.rope(), buffer.indent.width);
        let mut map = DisplayMap {
            lh: 24.,
            ..Default::default()
        };
        map.leading = preview.reserve(&mut map.blocks, 2);
        map.rebuild(&buffer, None);
        (preview, map)
    }

    #[test]
    fn deleted_prefix_leaves_space_for_toolbar_and_old_text_before_the_first_line() {
        let (preview, map) = layout("a\nb\nc", "c", 0);
        assert_eq!(preview.anchor(&map), px(48.));
        assert_eq!(preview.extent(&map), px(48.)..px(96.));
        assert_eq!(map.display_row(0, 0), 4);
        assert_eq!(preview.remove_space(&map, px(98.)), px(2.));
        assert!(map.is_gap(3));
        assert!(!map.is_gap(4));
    }

    #[test]
    fn old_numbers_follow_head_even_after_an_earlier_deletion() {
        let (preview, map) = layout("a\nb\nc\nd\ne\nf", "b\nc\nd\nE\nf", 1);
        assert_eq!(preview.previous, 4..5);
        assert_eq!(preview.current, 3..4);
        assert_eq!(preview.extent(&map), px(72.)..px(120.));
        assert_eq!(preview.remove_space(&map, px(103.)), px(96.));
        assert_eq!(preview.remove_space(&map, px(123.)), px(99.));
        assert_eq!(map.at(5), (4, 0));
    }

    #[test]
    fn additions_do_not_insert_a_phantom_old_line() {
        let (preview, map) = layout("a\nb", "a\nadd\nb", 0);
        assert_eq!(preview.extent(&map), px(48.)..px(72.));
        assert_eq!(map.display_row(2, 0), 3);
        assert!(map.blocks.is_empty());
    }

    #[test]
    fn deletion_keeps_the_preceding_line_between_the_toolbar_and_the_old_text() {
        let (preview, map) = layout("one\ntwo\nthree", "one\nthree", 0);
        assert_eq!(preview.anchor(&map), px(48.));
        assert_eq!(map.display_row(0, 0), 2);
        assert_eq!(preview.extent(&map), px(72.)..px(96.));
        assert_eq!(map.display_row(1, 0), 4);
    }

    #[test]
    fn added_lines_end_before_the_next_code_lens() {
        let buffer = Buffer::new("one\ntwo\nthree");
        let (preview, mut map) = layout("one\nthree", "one\ntwo\nthree", 0);
        map.lenses = vec![2];
        map.lens_h = 16.;
        map.rebuild(&buffer, None);
        assert_eq!(preview.extent(&map), px(48.)..px(72.));
        assert_eq!(map.top(map.display_row(2, 0)), px(88.));
    }

    #[test]
    fn inserted_rows_keep_their_own_tone_and_source_bytes() {
        let short = "\tмука 1\n\tсоль 2\n";
        let long = "\tмука 3\n\tсахар 7\n\tсоль 4\n";
        let start = "\tмука ".len();
        let change = vec![(start..start + 1, Tone::Modified)];
        for (old, new, added) in [(short, long, true), (long, short, false)] {
            let (preview, _) = layout(old, new, 0);
            let (edits, all, tone) = if added {
                (&preview.detail.before, &preview.detail.after, Tone::Added)
            } else {
                (&preview.detail.after, &preview.detail.before, Tone::Deleted)
            };
            assert_eq!(edits, &[change.clone(), change.clone()]);
            assert_eq!(all.len(), 3);
            assert_eq!(all[0], change);
            assert_eq!(all[1], [(0.."\tсахар 7".len(), tone)]);
            assert_eq!(all[2], change);
        }
    }

    #[test]
    fn many_replacements_only_mark_the_changed_word() {
        let old = "\tlet вес = before;\n".repeat(501);
        let new = "\tlet вес = after;\n".repeat(501);
        let (preview, _) = layout(&old, &new, 0);
        let start = "\tlet вес = ".len();
        for (rows, word) in [
            (&preview.detail.before, "before"),
            (&preview.detail.after, "after"),
        ] {
            assert_eq!(rows.len(), 501);
            for row in rows {
                assert_eq!(row, &[(start..start + word.len(), Tone::Modified)]);
            }
        }
    }

    #[test]
    fn source_offsets_preserve_tabs_and_utf8_in_both_versions() {
        let (preview, _) = layout("\tслива\n", "\tяблоко\n", 0);
        assert_eq!(
            preview.detail.before[0],
            [(1.."\tслива".len(), Tone::Modified)]
        );
        assert_eq!(
            preview.detail.after[0],
            [(1.."\tяблоко".len(), Tone::Modified)]
        );
    }
}
