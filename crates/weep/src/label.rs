//! Labels for fitted single lines and wrapped messages.
//!
//! gpui's own `truncate()` decides by adding up single glyph advances
//! (`LineWrapper::truncate_line`), while a text's box is sized by the shaped
//! line. Kerning makes the shaped line the narrower one ("_v", "y."), so a
//! label in a box sized to its own text lost its end with room to spare:
//! `diff_vi…` in the Files tree and in the Search tool's rows. `fitted`
//! compares the shaped line with the box instead, and asks gpui's truncator
//! only once the text really does not fit.
//!
//! A box that takes the room left in its row (`flex_1`) is safe with
//! `truncate()`; a box as wide as its text takes `fitted`:
//! `div().min_w_0().overflow_hidden().child(fitted(text))`.

use crate::theme::{Metrics, Theme};
use gpui::{
    px, size, App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, HighlightStyle,
    InspectorElementId, LayoutId, Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun,
    TextStyle, TruncateFrom, Window,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// GPUI's line clamp alone stops wrapping and clips the rest of the last
/// line. Request ellipsis for previews and let the scrollable cards wrap fully.
pub(crate) fn wrapped(text: impl gpui::IntoElement, preview_lines: Option<usize>) -> gpui::Div {
    use gpui::prelude::*;
    gpui::div()
        .min_w_0()
        .whitespace_normal()
        .when_some(preview_lines, |d, lines| {
            d.line_clamp(lines).text_ellipsis()
        })
        .child(text)
}

pub(crate) fn count_badge(count: usize, theme: &Theme, m: &Metrics) -> gpui::Div {
    use gpui::prelude::*;
    gpui::div()
        .h(px(m.search_badge))
        .min_w(px(m.search_badge))
        .px(px(m.search_badge / 4.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(theme.search_counter_bg)
        .text_color(theme.text_primary)
        .text_size(px(m.search_badge_font))
        .child(SharedString::from(count.to_string()))
}

pub(crate) fn name_and_detail(
    name: String,
    detail: Option<Fitted>,
    bold: bool,
    gap: f32,
    theme: &Theme,
) -> gpui::Div {
    use gpui::{div, prelude::*, FontWeight};
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.list_text)
                .when(bold, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(fitted(name).middle()),
        )
        .children(detail.map(|text| {
            div()
                .ml(px(gap))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_color(theme.list_text_secondary)
                .child(text)
        }))
}

/// What a box may lack of its text's width before the text counts as cut:
/// layout rounds a box's edges to device pixels.
const SLACK: f32 = 1.;

pub struct Fitted {
    text: SharedString,
    compact: Option<SharedString>,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    ellipsis: &'static str,
    vanishing: bool,
    cut: Cut,
    hit_test: Option<LineHitTest>,
}

/// Byte positions in a revealed label, including its horizontal scroll.
#[derive(Clone, Default)]
pub(crate) struct LineHitTest(Rc<RefCell<Option<(Pixels, ShapedLine)>>>);

impl LineHitTest {
    pub fn byte_at(&self, x: Pixels) -> usize {
        let painted = self.0.borrow();
        let Some((origin, line)) = &*painted else {
            return 0;
        };
        line.index_for_x((x - *origin).max(px(0.)))
            .unwrap_or(line.len())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Cut {
    End,
    Middle,
    Branch,
    Hide,
    Reveal { start: usize, end: usize },
}

pub(crate) fn single_line(text: SharedString) -> SharedString {
    if text.contains('\n') {
        text.replace('\n', " ").into()
    } else {
        text
    }
}

/// `text` on one line in the text style it is laid out in.
pub fn fitted(text: impl Into<SharedString>) -> Fitted {
    Fitted {
        text: single_line(text.into()),
        compact: None,
        highlights: Vec::new(),
        ellipsis: "…",
        vanishing: false,
        cut: Cut::End,
        hit_test: None,
    }
}

impl Fitted {
    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Styles over byte ranges of the text, in order and apart, as
    /// `StyledText::with_highlights` takes them.
    pub fn highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> Self {
        self.highlights = highlights.into_iter().collect();
        self
    }

    /// What a cut text ends in, "…" unless set (Fleet's empty pane cuts
    /// with "...").
    pub fn ellipsis(mut self, ellipsis: &'static str) -> Self {
        self.ellipsis = ellipsis;
        self
    }

    /// Nothing painted when not even the first character and the ellipsis
    /// fit, as Fleet's empty pane tiles go blank in a narrow island.
    pub fn vanishing(mut self) -> Self {
        self.vanishing = true;
        self
    }

    /// Keep a byte range in view without shortening the text. The parent
    /// clips the two edges. The font and available width are known at paint.
    pub fn reveal(mut self, range: Range<usize>) -> Self {
        self.cut = Cut::Reveal {
            start: range.start,
            end: range.end,
        };
        self
    }

    pub(crate) fn track(&mut self) -> LineHitTest {
        let map = LineHitTest::default();
        self.hit_test = Some(map.clone());
        map
    }

    pub fn hide_if_cut(mut self) -> Self {
        self.cut = Cut::Hide;
        self
    }

    /// Try a shorter name before cutting a plain label.
    pub fn compact(mut self, text: Option<SharedString>) -> Self {
        self.compact = text.map(single_line);
        self
    }
}

impl Fitted {
    /// Cut in the middle instead of at the end, as Fleet shortens a path
    /// ("~/bstore2/r...rc/client.rs"): the start and the end kept equally
    /// wide, the ellipsis between them. The highlights go with a cut.
    pub fn middle(mut self) -> Self {
        self.cut = Cut::Middle;
        self
    }

    pub fn branch(mut self) -> Self {
        self.cut = Cut::Branch;
        self
    }
}

fn reveal_offset(start: Pixels, end: Pixels, room: Pixels, margin: Pixels) -> Pixels {
    if end <= room {
        return px(0.);
    }
    (end + margin - room).min(start)
}

fn middle_cut(
    text: &str,
    x: impl Fn(usize) -> f32,
    total: f32,
    half: f32,
    cut: Cut,
) -> (usize, usize) {
    let mut head = 0;
    for (ix, c) in text.char_indices() {
        let end = ix + c.len_utf8();
        if x(end) > half {
            break;
        }
        head = end;
    }
    let remaining = match cut {
        Cut::Branch => 2. * half - x(head),
        _ => half,
    };
    let mut tail = text.len();
    for (ix, _) in text.char_indices().rev() {
        if ix < head || total - x(ix) > remaining {
            break;
        }
        tail = ix;
    }
    (head, tail)
}

/// Whether a cut text shows at all: a vanishing one needs room for its
/// first character and the ellipsis (`least`), with the label's slack.
fn shows(vanishing: bool, room: f32, least: f32) -> bool {
    !vanishing || room + SLACK >= least
}

pub struct FittedLayout {
    line: ShapedLine,
    runs: Vec<TextRun>,
    style: TextStyle,
    font_size: Pixels,
    line_height: Pixels,
}

impl FittedLayout {
    fn draw(&self, line: &ShapedLine, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let room = (bounds.size.width - line.width).max(px(0.));
        let mut origin = bounds.origin;
        let offset = match self.style.text_align {
            TextAlign::Right => room,
            TextAlign::Center => room / 2.,
            TextAlign::Left => px(0.),
        };
        if self.style.text_align != TextAlign::Left {
            origin.x = px(crate::skin::snap(window, (origin.x + offset).into()));
        }
        let _ = line.paint_background(origin, self.line_height, TextAlign::Left, None, window, cx);
        let _ = line.paint(origin, self.line_height, TextAlign::Left, None, window, cx);
    }
}

fn runs(
    len: usize,
    style: &TextStyle,
    highlights: &[(Range<usize>, HighlightStyle)],
) -> Vec<TextRun> {
    let mut runs = Vec::new();
    let mut at = 0;
    for (range, highlight) in highlights {
        let (start, end) = (range.start.min(len), range.end.min(len));
        if start < at || end <= start {
            continue;
        }
        if at < start {
            runs.push(style.to_run(start - at));
        }
        runs.push(style.clone().highlight(*highlight).to_run(end - start));
        at = end;
    }
    if at < len {
        runs.push(style.to_run(len - at));
    }
    runs
}

impl Element for Fitted {
    type RequestLayoutState = FittedLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = style.line_height_in_pixels(window.rem_size());
        let runs = runs(self.text.len(), &style, &self.highlights);
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &runs, None);
        let width = line.width.ceil();
        let id = window.request_measured_layout(Style::default(), move |known, available, _, _| {
            let width = known.width.unwrap_or(match available.width {
                AvailableSpace::Definite(room) => width.min(room),
                _ => width,
            });
            size(width, line_height)
        });
        (
            id,
            FittedLayout {
                line,
                runs,
                style,
                font_size,
                line_height,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let room = bounds.size.width;
        if let Cut::Reveal { start, end } = self.cut {
            let line = &layout.line;
            let shift = reveal_offset(
                line.x_for_index(start),
                line.x_for_index(end),
                room,
                layout.font_size / 2.,
            );
            // Avoid leaving part of a wide letter at either edge.
            let shift = match line.index_for_x(shift) {
                Some(i) if line.x_for_index(i) < shift => line.x_for_index(i + 1),
                _ => shift,
            };
            let mut mask = bounds;
            if let Some(i) = line.index_for_x(shift + room) {
                mask.size.width = (line.x_for_index(i) - shift).max(px(0.));
            }
            let mut origin = bounds.origin;
            origin.x -= px(crate::skin::snap(window, shift.into()));
            if let Some(map) = &self.hit_test {
                *map.0.borrow_mut() = Some((origin.x, line.clone()));
            }
            window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
                let height = layout.line_height;
                let _ = line.paint_background(origin, height, TextAlign::Left, None, window, cx);
                let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
            });
            return;
        }
        if layout.line.width > room + px(SLACK) {
            if let Some(text) = self.compact.take() {
                self.text = text;
                layout.runs = runs(self.text.len(), &layout.style, &[]);
                layout.line = window.text_system().shape_line(
                    self.text.clone(),
                    layout.font_size,
                    &layout.runs,
                    None,
                );
            }
        }
        if layout.line.width <= room + px(SLACK) {
            layout.draw(&layout.line, bounds, window, cx);
            return;
        }
        if self.cut == Cut::Hide {
            return;
        }
        if self.vanishing {
            let first = self.text.chars().next().map_or(0, char::len_utf8);
            let least: SharedString = format!("{}{}", &self.text[..first], self.ellipsis).into();
            let runs = runs(least.len(), &layout.style, &[]);
            let least = window
                .text_system()
                .shape_line(least, layout.font_size, &runs, None)
                .width;
            if !shows(true, f32::from(room), f32::from(least)) {
                return;
            }
        }
        if self.cut != Cut::End {
            let ellipsis = window
                .text_system()
                .shape_line(
                    self.ellipsis.into(),
                    layout.font_size,
                    &runs(self.ellipsis.len(), &layout.style, &[]),
                    None,
                )
                .width;
            let half = f32::from(room - ellipsis) / 2.;
            let line = &layout.line;
            let (head, tail) = middle_cut(
                &self.text,
                |ix| f32::from(line.x_for_index(ix)),
                f32::from(line.width),
                half,
                self.cut,
            );
            let text: SharedString = format!(
                "{}{}{}",
                &self.text[..head],
                self.ellipsis,
                &self.text[tail..]
            )
            .into();
            let runs = runs(text.len(), &layout.style, &[]);
            let line = window
                .text_system()
                .shape_line(text, layout.font_size, &runs, None);
            layout.draw(&line, bounds, window, cx);
            return;
        }
        let mut wrapper = cx
            .text_system()
            .line_wrapper(layout.style.font(), layout.font_size);
        let (text, runs) = wrapper.truncate_line(
            self.text.clone(),
            room,
            self.ellipsis,
            &layout.runs,
            TruncateFrom::End,
        );
        let line = window
            .text_system()
            .shape_line(text, layout.font_size, &runs, None);
        layout.draw(&line, bounds, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_limited_preview_ellipsizes_wrapped_text() {
        use gpui::Styled;
        for limit in [None, Some(2), Some(3)] {
            let mut block = wrapped("npm install -g @vtsls/language-server", limit);
            let style = block.text_style();
            assert_eq!(style.white_space, Some(gpui::WhiteSpace::Normal));
            assert_eq!(style.line_clamp, limit);
            assert_eq!(
                style.text_overflow,
                limit.map(|_| gpui::TextOverflow::Truncate("…".into()))
            );
        }
    }

    #[test]
    fn reveal_moves_only_a_match_that_would_be_cut() {
        let shift = |a, b| reveal_offset(px(a), px(b), px(120.), px(6.));
        assert_eq!(shift(90., 120.), px(0.));
        assert_eq!(shift(116., 132.5), px(18.5));
        assert_eq!(shift(25., 180.), px(25.));
    }

    #[test]
    fn runs_cover_the_text_once() {
        let style = TextStyle::default();
        let bold = HighlightStyle {
            font_weight: Some(gpui::FontWeight::BOLD),
            ..Default::default()
        };
        let lens = |h: &[(Range<usize>, HighlightStyle)]| {
            runs(10, &style, h)
                .iter()
                .map(|r| r.len)
                .collect::<Vec<_>>()
        };
        assert_eq!(lens(&[]), [10]);
        assert_eq!(lens(&[(2..5, bold)]), [2, 3, 5]);
        assert_eq!(lens(&[(0..10, bold)]), [10]);
        // Past the end, empty or overlapping ranges leave no gap and no excess.
        assert_eq!(lens(&[(8..14, bold)]), [8, 2]);
        assert_eq!(lens(&[(3..3, bold), (2..6, bold), (4..7, bold)]), [2, 4, 4]);
    }

    #[test]
    fn a_middle_cut_keeps_both_ends_equally_wide() {
        // Ten wide a byte, as a monospace line.
        fn cut(text: &str, half: f32) -> (&str, &str) {
            let (head, tail) = middle_cut(
                text,
                |ix| ix as f32 * 10.,
                text.len() as f32 * 10.,
                half,
                Cut::Middle,
            );
            (&text[..head], &text[tail..])
        }
        assert_eq!(cut("~/bstore2/README.md", 30.), ("~/b", ".md"));
        assert_eq!(cut("~/bstore2/README.md", 35.), ("~/b", ".md"));
        assert_eq!(cut("~/bstore2/README.md", 5.), ("", ""));
        assert_eq!(cut("abcdef", 30.), ("abc", "def"));
        // Never the same character twice.
        assert_eq!(cut("abcde", 30.), ("abc", "de"));
        // Two-byte characters cut at their boundaries.
        let (head, tail) = middle_cut("ñaña", |ix| ix as f32 * 10., 60., 25., Cut::Middle);
        assert_eq!((head, tail), (2, 5));
    }

    #[test]
    fn branch_keeps_a_suffix_in_the_space_left_by_the_prefix() {
        let text = "ветка/ab";
        let x = |ix| text[..ix].chars().count() as f32 * 10.;
        for (room, start, end) in [
            (0., "", ""),
            (10., "", "b"),
            (30., "в", "ab"),
            (40., "ве", "ab"),
        ] {
            let (head, tail) = middle_cut(text, x, x(text.len()), room / 2., Cut::Branch);
            assert_eq!((&text[..head], &text[tail..]), (start, end));
        }
    }

    #[test]
    fn a_narrow_branch_prefix_leaves_room_for_the_last_wide_letter() {
        let text = "ii/main/W";
        let x = |ix| {
            text[..ix]
                .chars()
                .map(|c| match c {
                    'i' => 3.,
                    'W' => 12.,
                    _ => 8.,
                })
                .sum::<f32>()
        };
        let (head, tail) = middle_cut(text, x, x(text.len()), 9., Cut::Branch);
        assert_eq!((&text[..head], &text[tail..]), ("ii", "W"));
    }

    #[test]
    fn a_vanishing_label_needs_its_first_char_and_the_ellipsis() {
        assert!(shows(false, 0., 20.));
        assert!(shows(true, 19., 20.));
        assert!(!shows(true, 18.9, 20.));
        assert!(shows(true, 30., 20.));
    }
}
