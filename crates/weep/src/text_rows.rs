//! Screen geometry for wrapped UTF-8. Each visual row covers part of a
//! shaped line. Only a hard break advances the document byte offset.

use gpui::{
    fill, point, px, size, Bounds, Hsla, LineLayout, Pixels, TextAlign, TextLayout, Window,
    WrappedLineLayout,
};
use std::ops::Range;
use std::sync::Arc;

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
    highlight_boxes(layout, align, ranges, |rect, color| {
        window.paint_quad(fill(rect, *color).corner_radii(radius));
    });
}

/// Split byte ranges at soft wraps, using the same glyph positions as the text.
pub(crate) fn highlight_boxes<T>(
    layout: &TextLayout,
    align: TextAlign,
    ranges: &[(Range<usize>, T)],
    mut emit: impl FnMut(Bounds<Pixels>, &T),
) {
    let bounds = layout.bounds();
    let height = layout.line_height();
    let rows = rows(layout);
    for (range, value) in ranges {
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
            let mut left = bounds.left() + x.start;
            if align != TextAlign::Left {
                left += aligned_shift(align, bounds.size.width, row.width());
            }
            let top = bounds.top() + height * i as f32;
            let rect = Bounds::new(point(left, top), size(x.end - x.start, height));
            emit(rect, value);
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

    #[test]
    fn word_across_a_wrap_uses_glyph_offsets_on_each_row() {
        let text = "a果bc";
        let line = Arc::new(LineLayout {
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
        });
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
    }
}
