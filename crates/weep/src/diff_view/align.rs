use super::{change_words, expanded_text, InlineWords, Side, Tone};

fn kept<'a>(sides: &'a [Option<Side>], words: &'a InlineWords) -> impl Iterator<Item = usize> + 'a {
    sides
        .iter()
        .zip(words)
        .enumerate()
        .flat_map(|(i, (side, changes))| {
            let line = side.as_ref().map_or("", |s| s.text.as_ref());
            let display;
            let line = if line.contains('\t') {
                display = expanded_text(line);
                &display
            } else {
                line
            };
            let letters = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
            let mut start = 0;
            let mut count = 0;
            for (range, _) in changes {
                count += letters(&line[start..range.start]);
                start = range.end;
            }
            std::iter::repeat_n(i, count + letters(&line[start..]))
        })
}

fn pad(
    short: &mut Vec<Option<Side>>,
    long: &[Option<Side>],
    words: &mut InlineWords,
    other: &InlineWords,
) -> bool {
    let spare = long.len() - short.len();
    let mut pairs = kept(short, words).zip(kept(long, other)).peekable();
    let mut slots = Vec::with_capacity(short.len());
    let mut next = 0;
    for row in 0..short.len() {
        let (mut slot, mut best) = (next, 0);
        while let Some(&(i, j)) = pairs.peek() {
            if i != row {
                break;
            }
            let mut score = 0;
            while pairs.next_if_eq(&(i, j)).is_some() {
                score += 1;
            }
            if !(next..=row + spare).contains(&j) {
                continue;
            }
            if let (Some(a), Some(b)) = (&short[i], &long[j]) {
                let prefix = a
                    .text
                    .chars()
                    .zip(b.text.chars())
                    .take_while(|(a, b)| a == b)
                    .filter(|(c, _)| c.is_alphanumeric())
                    .count();
                score = score.max(prefix);
            }
            if score > best {
                (slot, best) = (j, score);
            }
        }
        slots.push(slot);
        next = slot + 1;
    }
    if next == short.len() {
        return false;
    }
    drop(pairs);
    short.resize_with(long.len(), || None);
    words.resize_with(long.len(), Vec::new);
    for (row, slot) in slots.into_iter().enumerate().rev() {
        short.swap(row, slot);
        words.swap(row, slot);
    }
    true
}

pub(super) fn rows(
    old: &mut Vec<Option<Side>>,
    new: &mut Vec<Option<Side>>,
    left: &mut InlineWords,
    right: &mut InlineWords,
) {
    let shifted = if old.len() < new.len() {
        pad(old, new, left, right)
    } else {
        pad(new, old, right, left)
    };
    if !shifted {
        return;
    }
    let gap = |i: usize| old[i].is_none() || new[i].is_none();
    for i in 0..old.len() {
        match (&old[i], &new[i]) {
            (None, Some(s)) => right[i] = vec![(0..expanded_text(&s.text).len(), Tone::Added)],
            (Some(s), None) => left[i] = vec![(0..expanded_text(&s.text).len(), Tone::Deleted)],
            (Some(a), Some(b)) if (i > 0 && gap(i - 1)) || (i + 1 < old.len() && gap(i + 1)) => {
                let (mut l, mut r) = change_words(&[&a.text], &[&b.text]);
                left[i] = l.pop().unwrap();
                right[i] = r.pop().unwrap();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DiffRow, DiffView, Skin, Tone};

    fn display(old: &str, new: &str, skin: Skin) -> Vec<DiffRow> {
        let (rows, changes) =
            DiffView::split_rows(Some(old), Some(new), None, vec![], vec![], skin);
        assert_eq!(changes.len(), 1);
        rows.paired
    }

    fn numbers(rows: &[DiffRow]) -> Vec<(usize, usize)> {
        rows.iter()
            .map(|row| {
                let DiffRow::Pair { old, new, .. } = row else {
                    panic!("unexpected fold")
                };
                (
                    old.as_ref().map_or(0, |s| s.number),
                    new.as_ref().map_or(0, |s| s.number),
                )
            })
            .collect()
    }

    #[test]
    fn an_inserted_line_keeps_its_own_highlight_between_edits() {
        let old = "invoice\n  const price = 15;\n  const fruits = [\"melon\"];\n  const total = price;\nend";
        let new = "invoice\n  const price = 29;\n  const fee = 1;\n  const fruits = [\"lemon\"];\n  const total = price + fee;\nend";
        for (a, b, inserted) in [(old, new, true), (new, old, false)] {
            let rows = display(a, b, Skin::Fleet);
            let mut expected = [(1, 1), (2, 2), (0, 3), (3, 4), (4, 5), (5, 6)];
            if !inserted {
                for (left, right) in &mut expected {
                    std::mem::swap(left, right);
                }
            }
            assert_eq!(numbers(&rows), expected);
            let look = |i: usize| {
                let DiffRow::Pair {
                    look: Some(l),
                    hunk,
                    ..
                } = &rows[i]
                else {
                    panic!("expected change")
                };
                assert_eq!(*hunk, (i == 1).then_some(0));
                assert_eq!((l.last_old, l.last_new), (i == 4, i == 4));
                l
            };
            let gap = look(2);
            let (full, empty, tone) = if inserted {
                (&gap.new_words, &gap.old_words, Tone::Added)
            } else {
                (&gap.old_words, &gap.new_words, Tone::Deleted)
            };
            assert_eq!(*full, [(0.."  const fee = 1;".len(), tone)]);
            assert!(empty.is_empty());
            let start = "  const fruits = [\"".len();
            assert_eq!(look(3).old_words, [(start..start + 5, Tone::Modified)]);
            assert_eq!(look(3).new_words, look(3).old_words);
            assert!(look(1).first);
            assert!(!look(4).first);
        }
        assert_eq!(
            numbers(&display(old, new, Skin::Tui)),
            [(1, 1), (2, 2), (3, 3), (4, 4), (0, 5), (5, 6)]
        );
    }

    #[test]
    fn a_short_name_breaks_a_shared_declaration_prefix() {
        let old = "let a = 1;\nlet b = 2;\nlet c = 3;";
        let new = "let a = 4;\nlet fee = 5;\nlet b = 6;\nlet c = 7;";
        assert_eq!(
            numbers(&display(old, new, Skin::Fleet)),
            [(1, 1), (0, 2), (2, 3), (3, 4)]
        );
    }

    #[test]
    fn several_gaps_preserve_tabs_and_the_last_line() {
        let old = "\tмука 1\n\tсоль 2\n";
        let new = "вода\n\tмука 3\nсахар\n\tсоль 4\n";
        let rows = display(old, new, Skin::Fleet);
        assert_eq!(numbers(&rows), [(0, 1), (1, 2), (0, 3), (2, 4), (3, 5)]);
        let DiffRow::Pair {
            old: Some(side),
            look: Some(look),
            ..
        } = &rows[1]
        else {
            panic!("expected flour")
        };
        assert_eq!(&*side.text, "\tмука 1");
        let start = "    мука ".len();
        assert_eq!(look.old_words, [(start..start + 1, Tone::Modified)]);
        assert_eq!(look.new_words, look.old_words);
    }
}
