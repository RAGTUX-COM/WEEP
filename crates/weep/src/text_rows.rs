//! Screen geometry for wrapped UTF-8. Each visual row covers part of a
//! shaped line. Only a hard break advances the document byte offset.

use gpui::{
    fill, point, px, size, Bounds, Hsla, LineLayout, Pixels, TextAlign, TextLayout, Window,
    WrappedLineLayout,
};
use std::ops::Range;
use std::sync::Arc;

pub(crate) fn drag_step(past: Pixels) -> Pixels {
    const AUTOSCROLL_RATE: f32 = 0.25;
    const AUTOSCROLL_MAX: f32 = 48.;
    px((f32::from(past) * AUTOSCROLL_RATE).clamp(-AUTOSCROLL_MAX, AUTOSCROLL_MAX))
}

pub(crate) fn closest_byte(line: &LineLayout, x: Pixels) -> usize {
    if x >= line.width {
        return line.len;
    }
    let byte = line.closest_index_for_x(x);
    // GPUI 0.3 skips the midpoint of the final glyph on multi-byte lines.
    if byte == line.len {
        if let Some(last) = line.runs.iter().rev().find_map(|r| r.glyphs.last()) {
            if x - last.position.x <= line.width - x {
                return last.index;
            }
        }
    }
    byte
}

/// GPUI's x_for_index scans from the first glyph for each byte. Fill each
/// byte once, in paint order, even where glyph indices repeat or go backwards.
pub(crate) fn byte_positions(line: &LineLayout) -> Vec<Pixels> {
    let mut positions = Vec::with_capacity(line.len + 1);
    for glyph in line.runs.iter().flat_map(|run| run.glyphs.iter()) {
        if glyph.index >= positions.len() {
            positions.resize(glyph.index + 1, glyph.position.x);
        }
    }
    positions.resize(line.len + 1, line.width);
    positions
}

pub(crate) struct Row {
    pub bytes: Range<usize>,
    pub line_start: usize,
    pub line: Arc<LineLayout>,
    pub left: Pixels,
}

impl Row {
    pub fn x(&self, at: usize) -> Pixels {
        self.line
            .x_for_index(at.clamp(self.bytes.start, self.bytes.end) - self.line_start)
            - self.left
    }

    fn width(&self) -> Pixels {
        self.x(self.bytes.end)
    }

    fn highlight(&self, range: &Range<usize>) -> Option<Range<Pixels>> {
        let start = range.start.max(self.bytes.start);
        let end = range.end.min(self.bytes.end);
        if start >= end {
            return None;
        }
        let x = self.x(start)..self.x(end);
        (x.start < x.end).then_some(x)
    }
}

pub(crate) fn line_rows(line: &WrappedLineLayout, offset: usize) -> impl Iterator<Item = Row> + '_ {
    let mut start = 0;
    let mut left = px(0.);
    line.wrap_boundaries()
        .iter()
        .map(|b| {
            let glyph = &line.runs()[b.run_ix].glyphs[b.glyph_ix];
            (glyph.index, glyph.position.x)
        })
        .chain([(line.len(), line.unwrapped_layout.width)])
        .filter_map(move |(end, right)| {
            if end < start {
                return None;
            }
            let row = Row {
                bytes: offset + start..offset + end,
                line_start: offset,
                line: line.unwrapped_layout.clone(),
                left,
            };
            (start, left) = (end, right);
            Some(row)
        })
}

fn rows(layout: &TextLayout) -> Vec<Row> {
    let mut result = Vec::new();
    let mut offset = 0;
    for line in layout.line_layouts() {
        result.extend(line_rows(&line, offset));
        offset += line.len() + 1;
    }
    result
}

/// GPUI's index_for_position measures from the left even for centered text.
pub(crate) fn row_offset(layout: &TextLayout, align: TextAlign, y: Pixels) -> Pixels {
    if align == TextAlign::Left {
        return px(0.);
    }
    let b = layout.bounds();
    let height = layout.line_height();
    rows(layout)
        .iter()
        .enumerate()
        .find(|(i, _)| y < b.top() + height * (*i as f32 + 1.))
        .map_or(px(0.), |(_, row)| {
            aligned_shift(align, b.size.width, row.width())
        })
}

pub(crate) fn paint_ranges(
    layout: &TextLayout,
    align: TextAlign,
    ranges: &[(Range<usize>, Hsla)],
    radius: Pixels,
    window: &mut Window,
) {
    highlight_boxes(layout, align, ranges, px(0.), |rect, color| {
        window.paint_quad(fill(rect, *color).corner_radii(radius));
    });
}

fn insertion(rows: &[Row], at: usize) -> Option<(usize, Pixels)> {
    let i = rows
        .partition_point(|r| r.bytes.start <= at)
        .checked_sub(1)?;
    let row = &rows[i];
    (at <= row.bytes.end).then(|| (i, row.x(at)))
}

/// Empty ranges can mark insertions. At a soft wrap the point follows the next glyph.
pub(crate) fn highlight_boxes<T>(
    layout: &TextLayout,
    align: TextAlign,
    ranges: &[(Range<usize>, T)],
    point_width: Pixels,
    mut emit: impl FnMut(Bounds<Pixels>, &T),
) {
    let bounds = layout.bounds();
    let height = layout.line_height();
    let rows = rows(layout);
    for (range, value) in ranges {
        let mut paint = |i: usize, x: Range<Pixels>| {
            let mut left = bounds.left() + x.start;
            if align != TextAlign::Left {
                left += aligned_shift(align, bounds.size.width, rows[i].width());
            }
            let top = bounds.top() + height * i as f32;
            emit(
                Bounds::new(point(left, top), size(x.end - x.start, height)),
                value,
            );
        };
        if range.is_empty() {
            if point_width > px(0.) {
                if let Some((i, x)) = insertion(&rows, range.start) {
                    paint(i, x..x + point_width);
                }
            }
            continue;
        }
        let from = rows.partition_point(|r| r.bytes.end <= range.start);
        for (i, row) in rows
            .iter()
            .enumerate()
            .skip(from)
            .take_while(|(_, row)| row.bytes.start < range.end)
        {
            let Some(x) = row.highlight(range) else {
                continue;
            };
            paint(i, x);
        }
    }
}

/// The shift of a row `width` wide in a text `align_width` wide.
fn aligned_shift(align: TextAlign, align_width: Pixels, width: Pixels) -> Pixels {
    match align {
        TextAlign::Left => px(0.),
        TextAlign::Center => (align_width - width) / 2.,
        TextAlign::Right => align_width - width,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_shift_as_gpui_aligns_them() {
        assert_eq!(aligned_shift(TextAlign::Left, px(100.), px(40.)), px(0.));
        assert_eq!(aligned_shift(TextAlign::Center, px(100.), px(40.)), px(30.));
        assert_eq!(aligned_shift(TextAlign::Right, px(100.), px(40.)), px(60.));
    }

    fn shaped(text: &str) -> Arc<LineLayout> {
        Arc::new(LineLayout {
            len: text.len(),
            width: px(48.),
            runs: vec![gpui::ShapedRun {
                font_id: gpui::FontId(0),
                glyphs: gpui::ShapedGlyphs::from_vec(
                    text.char_indices()
                        .zip([0., 10., 29., 39.])
                        .map(|((index, _), x)| gpui::ShapedGlyph {
                            id: gpui::GlyphId(0),
                            position: point(px(x), px(0.)),
                            index,
                            is_emoji: false,
                        })
                        .collect(),
                ),
            }],
            ..Default::default()
        })
    }

    #[test]
    fn highlights_land_on_the_same_glyphs_as_the_caret() {
        let check = |line: &LineLayout| {
            let caret: Vec<_> = (0..=line.len).map(|byte| line.x_for_index(byte)).collect();
            assert_eq!(byte_positions(line), caret);
        };
        check(&LineLayout::default());
        let line = shaped("a果bc");
        check(&line);
        let mut glyphs = line.runs[0].glyphs.to_vec();
        glyphs.swap(1, 2);
        glyphs[3].index = glyphs[1].index;
        check(&LineLayout {
            len: line.len,
            width: line.width,
            runs: glyphs
                .chunks(2)
                .map(|run| gpui::ShapedRun {
                    font_id: gpui::FontId(0),
                    glyphs: gpui::ShapedGlyphs::from_vec(run.to_vec()),
                })
                .collect(),
            ..Default::default()
        });
    }

    #[test]
    fn drag_from_the_left_half_of_a_final_letter_includes_it() {
        let line = shaped("   ф");
        assert_eq!(closest_byte(&line, px(40.)), 3);
        assert_eq!(closest_byte(&line, px(43.5)), 3);
        assert_eq!(closest_byte(&line, px(44.)), 5);
        assert_eq!(closest_byte(&line, px(100.)), 5);
        assert_eq!(closest_byte(&LineLayout::default(), px(5.)), 0);
    }

    #[test]
    fn word_across_a_wrap_uses_glyph_offsets_on_each_row() {
        let line = shaped("a果bc");
        let mut layout = WrappedLineLayout {
            unwrapped_layout: line,
            wrap_width: Some(px(30.)),
            ..Default::default()
        };
        layout.wrap_boundaries.push(gpui::WrapBoundary {
            run_ix: 0,
            glyph_ix: 2,
        });
        let rows: Vec<_> = line_rows(&layout, 5).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].highlight(&(6..10)), Some(px(10.)..px(29.)));
        assert_eq!(rows[1].highlight(&(6..10)), Some(px(0.)..px(10.)));
        assert_eq!(rows[0].highlight(&(9..11)), None);
        assert_eq!(rows[1].highlight(&(6..9)), None);
        assert_eq!(rows[1].highlight(&(10..11)), Some(px(10.)..px(19.)));
        assert_eq!(insertion(&rows, 5), Some((0, px(0.))));
        assert_eq!(insertion(&rows, 6), Some((0, px(10.))));
        assert_eq!(insertion(&rows, 9), Some((1, px(0.))));
        assert_eq!(insertion(&rows, 11), Some((1, px(19.))));
        assert_eq!(insertion(&rows, 12), None);
    }
}
