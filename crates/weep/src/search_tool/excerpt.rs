use super::{ResultList, SearchTool};
use crate::label::{fitted, Fitted, LineHitTest};
use crate::skin::Cell;
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Bounds, Div, Entity, FontWeight, HighlightStyle, Pixels,
    Point, SharedString, Stateful, UniformListDecoration, Window,
};
use std::ops::Range;
use weep_search::{FileMatches, LineMatch, ResultRow};

pub(super) struct StickyFile {
    pub panel: Entity<SearchTool>,
    pub focused: bool,
}

impl UniformListDecoration for StickyFile {
    fn compute(
        &self,
        visible: Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        height: Pixels,
        _: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let panel = self.panel.read(cx);
        let first = visible.start;
        let Some(ix) = panel.tree.context_header(first) else {
            return div().into_any_element();
        };
        if bounds.size.height < height * 2. || -offset.y <= height * ix {
            return div().into_any_element();
        }
        // The next file pushes this header out as it reaches the top.
        let top = if matches!(
            panel.tree.rows.get(first + 1),
            Some(ResultRow::Source { .. })
        ) {
            -offset.y
        } else {
            height * first
        };
        let list = panel.result_list(self.focused, self.panel.clone(), cx);
        let theme = cx.global::<Theme>();
        let m = Metrics::for_search(window, cx);
        div()
            .relative()
            .w_full()
            .child(
                div()
                    .id("search-sticky-file")
                    .absolute()
                    .top(top)
                    .w_full()
                    .h(height)
                    .bg(theme.island_background)
                    .block_mouse_except_scroll()
                    .child(list.header_row(ix, &panel.tree.rows[ix], theme, &m))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .h(px(m.control_border))
                            .bg(theme.border),
                    ),
            )
            .into_any_element()
    }
}

struct Excerpt {
    text: String,
    first: usize,
    ranges: Vec<Range<usize>>,
}

impl Excerpt {
    fn new(line: &LineMatch, active: usize, tab_size: usize) -> Self {
        let at = line.ranges.get(active).map_or(0, |r| r.start);
        let window = line.window_around(at);
        let first = line.ranges.partition_point(|r| r.end <= window.start);
        let mut ranges: Vec<_> = line.ranges[first..]
            .iter()
            .take_while(|r| r.start < window.end)
            .map(|r| r.start.saturating_sub(window.start)..r.end.min(window.end) - window.start)
            .collect();
        let text = crate::editor::expand_tabs(&line.text[window], tab_size, ranges.iter_mut());
        Self {
            text,
            first,
            ranges,
        }
    }

    fn label(self, selected: Option<usize>, theme: &Theme) -> (Fitted, Option<Pick>) {
        let active = selected.unwrap_or(0).saturating_sub(self.first);
        let reveal = self.ranges.get(active).cloned().unwrap_or_default();
        let highlights = self.ranges.iter().enumerate().map(|(i, r)| {
            let (ink, fill) = match selected {
                Some(_) if i == active => (theme.search_match_text, theme.search_match_bg),
                Some(_) => (theme.list_text, theme.selection_match_bg),
                None => (theme.interline_match_text, theme.interline_match_bg),
            };
            (
                r.clone(),
                HighlightStyle {
                    color: Some(ink),
                    background_color: Some(fill),
                    ..Default::default()
                },
            )
        });
        let mut label = fitted(self.text).highlights(highlights).reveal(reveal);
        let pick = (self.ranges.len() > 1 || self.first > 0).then(|| Pick {
            layout: label.track(),
            first: self.first,
            ranges: self.ranges,
        });
        (label, pick)
    }
}

pub(super) struct Pick {
    layout: LineHitTest,
    first: usize,
    ranges: Vec<Range<usize>>,
}

impl Pick {
    pub fn at(&self, x: Pixels) -> usize {
        let byte = self.layout.byte_at(x);
        self.first
            + self
                .ranges
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| {
                    r.start.saturating_sub(byte) + (byte + 1).saturating_sub(r.end)
                })
                .map_or(0, |(i, _)| i)
    }
}

pub(super) fn line_number(file: &FileMatches, i: usize) -> (String, bool) {
    let digits = file
        .lines
        .last()
        .map_or(2, |l| (l.row + 1).to_string().len().max(2));
    let row = file.lines[i].row;
    let gap = i > 0 && file.lines[i - 1].row + 1 < row;
    (format!("{:>digits$}", row + 1), gap)
}

impl ResultList<'_> {
    fn source_text(&self, row: &ResultRow, line: &LineMatch, theme: &Theme) -> (Div, Option<Pick>) {
        let selected = (self.selected == Some(row)).then_some(self.occurrence);
        let excerpt = Excerpt::new(line, selected.unwrap_or(0), self.tab_size);
        let (label, pick) = excerpt.label(selected, theme);
        let body = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_color(if line.ranges.is_empty() {
                theme.list_text_secondary
            } else {
                theme.list_text
            })
            .child(label);
        (body, pick)
    }

    pub(crate) fn task_row(
        &self,
        ix: usize,
        row: &ResultRow,
        theme: &Theme,
        m: &Metrics,
    ) -> Stateful<Div> {
        let ResultRow::Match {
            file, line, range, ..
        } = *row
        else {
            return self.row(ix, row, theme, m);
        };
        let file = &self.files[file];
        let (number, _) = line_number(file, line);
        let source = &file.lines[line];
        let (snippet, hit) = source.snippet(&source.ranges[range]);
        let text = snippet[hit.start..].replace('\t', " ");
        let path = file.path.strip_prefix(self.root).unwrap_or(&file.path);
        let tip = format!("{}:{}\n{text}", path.display(), source.row + 1);
        let marker = HighlightStyle {
            color: Some(theme.interline_match_text),
            background_color: Some(theme.interline_match_bg),
            ..Default::default()
        };
        let label = fitted(text).highlights([(0..hit.len(), marker)]);
        let (outer, inner) = self.row_frame(ix, row, theme, m);
        self.clickable(outer, row, None)
            .tooltip(crate::tooltip::Tooltip::text(tip))
            .child(
                inner
                    .pl(px(m.search_result_chevron_x))
                    .gap(px(m.panel_pad_x))
                    .text_color(theme.list_text)
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(theme.mono_font.clone())
                            .font_weight(FontWeight::NORMAL)
                            .when(self.selected != Some(row), |d| {
                                d.text_color(theme.line_number)
                            })
                            .child(SharedString::from(number)),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().child(label)),
            )
    }

    pub(super) fn source_row(
        &self,
        ix: usize,
        row: &ResultRow,
        file: &FileMatches,
        i: usize,
        theme: &Theme,
        m: &Metrics,
    ) -> Stateful<Div> {
        let (outer, inner) = self.row_frame(ix, row, theme, m);
        let (text, pick) = self.source_text(row, &file.lines[i], theme);
        let (number, gap) = line_number(file, i);
        let indent =
            m.search_result_chevron_x + m.search_result_header_indent * (row.depth() - 1) as f32;
        let number_color = if self.selected == Some(row) {
            theme.list_text
        } else {
            theme.line_number
        };
        self.clickable(outer, row, pick).child(
            inner
                .relative()
                .pl(px(indent))
                .gap(px(m.panel_pad_x))
                .font_family(theme.mono_font.clone())
                .font_weight(FontWeight::NORMAL)
                .when(gap, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(px(indent))
                            .right_0()
                            .h(px(m.control_border))
                            .bg(theme.border),
                    )
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(number_color)
                        .child(SharedString::from(number)),
                )
                .child(text),
        )
    }

    pub(super) fn tui_source_row(
        &self,
        base: Stateful<Div>,
        row: &ResultRow,
        file: &FileMatches,
        i: usize,
        theme: &Theme,
        cell: Cell,
    ) -> AnyElement {
        let (text, pick) = self.source_text(row, &file.lines[i], theme);
        let (number, gap) = line_number(file, i);
        self.clickable(base, row, pick)
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(theme.line_number)
                    .child(SharedString::from(format!(
                        "{}{number}│",
                        if gap { "…" } else { " " }
                    ))),
            )
            .child(div().w(px(cell.w)).flex_shrink_0())
            .child(text)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_search::{GrepOptions, GrepQuery};

    #[test]
    fn offsets_follow_tabs_and_multibyte_text() {
        let q = GrepQuery::new("茶", GrepOptions::default()).unwrap();
        let lines = q.search_text("\t茶\t茶");
        let excerpt = Excerpt::new(&lines[0], 1, 4);
        assert_eq!(excerpt.text, "    茶   茶");
        assert_eq!(excerpt.ranges, [4..7, 10..13]);
        let narrow = Excerpt::new(&lines[0], 1, 2);
        assert_eq!(narrow.ranges, [2..5, 6..9]);
    }

    #[test]
    fn a_late_hit_keeps_its_index_in_the_window() {
        let q = GrepQuery::new("чай", GrepOptions::default()).unwrap();
        let lines = q.search_text(&format!("чай{}чай чай", "🌿".repeat(900)));
        let excerpt = Excerpt::new(&lines[0], 2, 4);
        assert_eq!(excerpt.first, 1);
        assert_eq!(excerpt.ranges.len(), 2);
        assert_eq!(&excerpt.text[excerpt.ranges[1].clone()], "чай");
    }
}
