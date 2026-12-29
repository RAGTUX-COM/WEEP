use crate::editor::selection_shape::{between, Piece, Span};
use crate::theme::{Metrics, Theme};
use crate::{editor, skin};
use gpui::{fill, point, px, Bounds, Corners, Hsla, Pixels, Window};

mod align;

pub(crate) type WordSpan = (std::ops::Range<usize>, Tone);

/// What a change is: lines only the new text has, only the old one, or
/// lines of both. The whole change takes one wash (Fleet's hunk-01: a
/// change of a line replaced by three is blue on all its rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Added,
    Deleted,
    Modified,
}

impl Tone {
    pub(crate) fn wash(self, theme: &Theme) -> Hsla {
        match self {
            Tone::Added => theme.diff_added_bg,
            Tone::Deleted => theme.diff_deleted_bg,
            Tone::Modified => theme.diff_modified_bg,
        }
    }

    pub(crate) fn word(self, theme: &Theme) -> Hsla {
        match self {
            Tone::Added => theme.diff_added_word,
            Tone::Deleted => theme.diff_deleted_word,
            Tone::Modified => theme.diff_modified_word,
        }
    }
}

pub(crate) type InlineWords = Vec<Vec<WordSpan>>;

pub(crate) fn paired_words(old: &[&str], new: &[&str]) -> (Vec<usize>, (InlineWords, InlineWords)) {
    if old.len() == new.len() {
        return (Vec::new(), source_words(old, new));
    }
    let added = old.len() < new.len();
    let (short, long) = if added { (old, new) } else { (new, old) };
    let pairs = align::pair(short, long);
    let mut before = Vec::with_capacity(old.len());
    let mut after = Vec::with_capacity(new.len());
    let mut matched = pairs.iter().copied().peekable();
    for (j, line) in long.iter().enumerate() {
        if matched.next_if_eq(&j).is_some() {
            let (l, r) = line_words(old[before.len()], new[after.len()]);
            before.push(l);
            after.push(r);
        } else if added {
            after.push(vec![(0..line.len(), Tone::Added)]);
        } else {
            before.push(vec![(0..line.len(), Tone::Deleted)]);
        }
    }
    (pairs, (before, after))
}

pub(crate) fn source_words(old: &[&str], new: &[&str]) -> (InlineWords, InlineWords) {
    if old.is_empty() || new.is_empty() {
        return (vec![Vec::new(); old.len()], vec![Vec::new(); new.len()]);
    }
    if old == new {
        let rows: Vec<_> = old
            .iter()
            .map(|line| vec![(0..line.len(), Tone::Modified)])
            .collect();
        return (rows.clone(), rows);
    }
    if old.len() == new.len() {
        let rows: Option<_> = old
            .iter()
            .zip(new)
            .map(|(a, b)| replacements(a, b))
            .collect();
        if let Some(rows) = rows {
            return rows;
        }
    }
    let (a, b) = (old.join("\n"), new.join("\n"));
    let (left, right) = word_spans(&a, &b);
    let body = a.trim_matches(align::separator);
    if old.len() == new.len()
        && body.contains('\n')
        && left.iter().any(|(r, _)| a[r.clone()].contains(body))
    {
        return old.iter().zip(new).map(|(a, b)| line_words(a, b)).unzip();
    }
    let split = |text: &str, ranges: &[WordSpan]| {
        weep_git::words::line_segments(text, ranges, |w| &w.0, |w, _, part| Some((part, w.1)))
    };
    (split(&a, &left), split(&b, &right))
}

fn line_words(a: &str, b: &str) -> (Vec<WordSpan>, Vec<WordSpan>) {
    replacements(a, b).unwrap_or_else(|| word_spans(a, b))
}

fn replacements(a: &str, b: &str) -> Option<(Vec<WordSpan>, Vec<WordSpan>)> {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    let mut anchored = true;
    let old = a.split_inclusive(align::separator);
    let new = b.split_inclusive(align::separator);
    for (x, y) in old.zip(new) {
        if x == y {
            anchored |= !x.starts_with(align::separator);
        } else {
            let p = x.trim_end_matches(align::separator).len();
            let q = y.trim_end_matches(align::separator).len();
            if !anchored || p == 0 || q == 0 || x[p..] != y[q..] {
                return None;
            }
            left.push((i..i + p, Tone::Modified));
            right.push((j..j + q, Tone::Modified));
            anchored = false;
        }
        i += x.len();
        j += y.len();
    }
    (i == a.len() && j == b.len()).then_some((left, right))
}

fn word_spans(a: &str, b: &str) -> (Vec<WordSpan>, Vec<WordSpan>) {
    use weep_git::WordChange;
    use Tone::*;
    let changes = weep_git::words::inline_diff(a, b);
    let horizontal = |s: &str| s.bytes().all(|c| matches!(c, b' ' | b'\t'));
    let spacing = |c: &WordChange| horizontal(&a[c.old.clone()]) && horizontal(&b[c.new.clone()]);
    let groups = changes.chunk_by(|first, last| {
        let between = &a[first.old.end..last.old.start];
        let op = between.trim_matches([' ', '\t']);
        !op.is_empty()
            && op.bytes().all(|c| c.is_ascii_punctuation() && c != b'_')
            && spacing(first)
            && spacing(last)
    });
    let mut left = Vec::new();
    let mut right = Vec::new();
    for group in groups {
        let (first, last) = (&group[0], &group[group.len() - 1]);
        let (before, after) = match group {
            [c] if !c.old.is_empty() && !c.new.is_empty() => (Modified, Modified),
            _ => (Deleted, Added),
        };
        left.push((first.old.start..last.old.end, before));
        right.push((first.new.start..last.new.end, after));
    }
    (left, right)
}

#[derive(Clone, Copy)]
pub(crate) struct Word {
    change: usize,
    tone: Tone,
    color: Hsla,
    span: Span,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Radii {
    outer: f32,
    inner: f32,
}

impl From<&Metrics> for Radii {
    fn from(m: &Metrics) -> Self {
        Self {
            outer: m.diff_word_corner,
            inner: m.diff_word_radius,
        }
    }
}

impl Word {
    pub(crate) fn at(
        change: usize,
        tone: Tone,
        color: Hsla,
        rect: Bounds<Pixels>,
        window: &Window,
    ) -> Option<Self> {
        let snap = |p| skin::snap(window, f32::from(p));
        let left = snap(rect.left());
        let right = snap(rect.right());
        (left < right).then(|| Self {
            change,
            tone,
            color,
            span: Span { left, right },
            top: snap(rect.top()),
            bottom: snap(rect.bottom()),
        })
    }

    pub(crate) fn continue_at(&self, change: usize, top: f32, bottom: f32) -> Option<Self> {
        (self.change == change && self.bottom == top).then_some(Self {
            top,
            bottom,
            ..*self
        })
    }

    pub(crate) fn paint_row(lines: &[Vec<Word>], index: usize, radii: Radii, window: &mut Window) {
        let clip = window.content_mask().bounds;
        for word in &lines[index] {
            if px(word.top) < clip.bottom() && px(word.bottom) > clip.top() {
                word.paint(word.piece(lines, index, radii), window);
            }
        }
    }

    fn paint(&self, piece: Piece, window: &mut Window) {
        if piece.concave == [0.; 4] {
            let bounds = Bounds::from_corners(
                point(px(piece.left), px(self.top)),
                point(px(piece.right), px(self.bottom)),
            );
            let [top_left, top_right, bottom_right, bottom_left] = piece.convex.map(px);
            window.paint_quad(fill(bounds, self.color).corner_radii(Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            }));
        } else {
            editor::paint_selection_piece(
                &piece,
                px(self.top),
                px(self.bottom - self.top),
                self.color,
                window,
            );
        }
    }

    fn piece(&self, lines: &[Vec<Word>], index: usize, radii: Radii) -> Piece {
        let neighbour = |y, edge: fn(&Word) -> f32, lines: &[Vec<Word>]| {
            let mut extent: Option<Span> = None;
            for line in lines {
                let start = line.partition_point(|w| {
                    edge(w) < y || (edge(w) == y && w.span.right < self.span.left)
                });
                for w in &line[start..] {
                    if edge(w) != y || w.span.left > self.span.right {
                        break;
                    }
                    if w.change == self.change && w.tone == self.tone {
                        extent.get_or_insert(w.span).right = w.span.right;
                    }
                }
            }
            extent
        };
        let above = neighbour(
            self.top,
            |w| w.bottom,
            &lines[index.saturating_sub(1)..=index],
        );
        let below = neighbour(
            self.bottom,
            |w| w.top,
            &lines[index..lines.len().min(index + 2)],
        );
        let mut piece = between(self.span, above, below, radii.inner, self.bottom - self.top);
        piece.convex = piece.convex.map(|r| r.min(radii.outer));
        piece
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RADII: Radii = Radii {
        outer: 3.,
        inner: 4.,
    };

    fn word(left: f32, right: f32, row: u32) -> Word {
        let top = row as f32 * 28.;
        Word {
            change: 0,
            tone: Tone::Modified,
            color: Hsla::default(),
            span: Span { left, right },
            top,
            bottom: top + 28.,
        }
    }

    #[test]
    fn replacing_repeated_words_keeps_the_next_occurrences() {
        let (old, new) = source_words(&["a a and b b"], &["x a and y b"]);
        assert_eq!(old[0], [(0..1, Tone::Modified), (8..9, Tone::Modified)]);
        assert_eq!(new[0], old[0]);
        let (old, new) = source_words(&["red + green"], &["blue + lime"]);
        assert_eq!(old[0], [(0..11, Tone::Modified)]);
        assert_eq!(new[0], old[0]);
    }

    #[test]
    fn wrapping_arguments_does_not_mark_the_name_as_replaced() {
        let (old, new) = source_words(
            &["let total = add(foo,", "    bar);"],
            &["let total = add(", "    foo, bar);"],
        );
        assert_eq!(old[0], [(16..16, Tone::Deleted), (20..20, Tone::Deleted)]);
        assert_eq!(new[1], [(0..4, Tone::Added), (8..8, Tone::Added)]);
    }

    #[test]
    fn a_changed_indent_does_not_hide_matching_words_in_large_blocks() {
        let old = ["\t// let вес = before;"; 501];
        let new = ["  // let вес = after;"; 501];
        let (left, right) = source_words(&old, &new);
        for (a, b) in left.iter().zip(right) {
            assert_eq!(a, &[(0..1, Tone::Modified), (17..23, Tone::Modified)]);
            assert_eq!(b, [(0..2, Tone::Modified), (18..23, Tone::Modified)]);
        }
    }

    #[test]
    fn diagonal_digits_join_in_either_direction() {
        let lines = [
            vec![word(10., 20., 0)],
            vec![word(0., 10., 1)],
            vec![word(10., 20., 2)],
        ];
        let first = lines[0][0].piece(&lines, 0, RADII);
        let middle = lines[1][0].piece(&lines, 1, RADII);
        let last = lines[2][0].piece(&lines, 2, RADII);
        assert_eq!(first.concave, [0., 0., 0., 4.]);
        assert_eq!(middle.convex, [3., 0., 0., 3.]);
        assert_eq!(middle.concave, [0., 4., 4., 0.]);
        assert_eq!(last.concave, [4., 0., 0., 0.]);
    }

    #[test]
    fn separate_changes_gaps_and_other_tones_do_not_join() {
        for next in [
            word(0., 9., 1),
            word(10., 20., 2),
            Word {
                change: 1,
                ..word(10., 20., 1)
            },
            Word {
                tone: Tone::Added,
                ..word(10., 20., 1)
            },
        ] {
            let lines = [vec![word(10., 20., 0)], vec![next]];
            for (i, line) in lines.iter().enumerate() {
                assert_eq!(line[0].piece(&lines, i, RADII).convex, [3.; 4]);
            }
        }
    }

    #[test]
    fn a_wrapped_range_meets_the_next_line_only_at_its_last_row() {
        let lines = [
            vec![word(20., 60., 0), word(0., 40., 1)],
            vec![word(0., 10., 2), word(30., 40., 2)],
        ];
        let middle = lines[0][1].piece(&lines, 0, RADII);
        assert_eq!(middle.convex, [3., 0., 0., 0.]);
        assert_eq!(middle.concave, [0., 4., 0., 0.]);
        assert_eq!(
            lines[1][0].piece(&lines, 1, RADII).concave,
            [0., 4., 0., 0.]
        );
        assert_eq!(
            lines[1][1].piece(&lines, 1, RADII).concave,
            [4., 0., 0., 0.]
        );
    }
}
