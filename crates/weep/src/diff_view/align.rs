use super::{change_words, expanded_text, InlineWords, Side, Tone};

fn words(line: &Option<Side>) -> Vec<&str> {
    let text = line.as_ref().map_or("", |s| s.text.as_ref());
    let mut parts: Vec<_> = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        parts.push(text.trim());
    }
    parts
}

fn similarity(a: &[&str], b: &[&str]) -> (usize, usize) {
    let pairs = a.iter().zip(b);
    let prefix = pairs.clone().take_while(|(l, r)| l == r).count();
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    (prefix, suffix.max(pairs.filter(|(l, r)| l == r).count()))
}

fn pad(short: &mut Vec<Option<Side>>, long: &[Option<Side>]) {
    const MAX_PAIRS: usize = 256 * 1024;
    let count = short.len();
    let extra = long.len() - count;
    let offsets = if count.saturating_mul(extra + 1) > MAX_PAIRS {
        vec![0, extra]
    } else {
        (0..=extra).collect()
    };
    let width = offsets.len();
    let lines: Vec<_> = long.iter().map(words).collect();
    let mut best = vec![(0, 0); width];
    let mut skip = vec![false; count * width];
    for (i, line) in short.iter().enumerate() {
        let terms = words(line);
        for (j, gap) in offsets.iter().enumerate() {
            let (prefix, shared) = similarity(&terms, &lines[i + gap]);
            best[j].0 += prefix;
            best[j].1 += shared;
            if j > 0 && best[j - 1] >= best[j] {
                best[j] = best[j - 1];
                skip[i * width + j] = true;
            }
        }
    }

    short.resize_with(long.len(), || None);
    let mut j = width - 1;
    for i in (0..count).rev() {
        while skip[i * width + j] {
            j -= 1;
        }
        short.swap(i, i + offsets[j]);
    }
}

pub(super) fn rows(
    old: &mut Vec<Option<Side>>,
    new: &mut Vec<Option<Side>>,
) -> (InlineWords, InlineWords) {
    if old.len() < new.len() {
        pad(old, new);
    } else {
        pad(new, old);
    }
    old.iter()
        .zip(new.iter())
        .map(|pair| match pair {
            (Some(a), Some(b)) => {
                let (mut l, mut r) = change_words(&[&a.text], &[&b.text]);
                (l.pop().unwrap(), r.pop().unwrap())
            }
            (None, Some(s)) => (vec![], vec![(0..expanded_text(&s.text).len(), Tone::Added)]),
            (Some(s), None) => (
                vec![(0..expanded_text(&s.text).len(), Tone::Deleted)],
                vec![],
            ),
            (None, None) => (vec![], vec![]),
        })
        .unzip()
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
    fn a_repeated_value_does_not_move_a_highlight_to_another_line() {
        for (old, new, mut expected, row, left, right) in [
            (
                "let a = false;",
                "let a = true;\nlet tmp = false;",
                vec![(1, 1), (0, 2)],
                0,
                8..13,
                8..12,
            ),
            (
                "a=1;\nb=2;",
                "log();\na=3; // b=2;\nb=4;",
                vec![(0, 1), (1, 2), (2, 3)],
                2,
                2..3,
                2..3,
            ),
            (
                "let a=1;",
                "let a=2;\nlet b=3;",
                vec![(1, 1), (0, 2)],
                0,
                6..7,
                6..7,
            ),
        ] {
            for (a, b, l, r) in [(old, new, &left, &right), (new, old, &right, &left)] {
                let rows = display(a, b, Skin::Fleet);
                assert_eq!(numbers(&rows), expected);
                let DiffRow::Pair {
                    look: Some(look), ..
                } = &rows[row]
                else {
                    panic!("expected change")
                };
                assert_eq!(look.old_words, [(l.clone(), Tone::Modified)]);
                assert_eq!(look.new_words, [(r.clone(), Tone::Modified)]);
                for (i, j) in &mut expected {
                    std::mem::swap(i, j);
                }
            }
        }
    }

    #[test]
    fn pairs_can_share_punctuation_or_a_name_inside_a_signature() {
        for (a, b) in [
            ("  }", "else block\n}"),
            (
                "pub fn read(file: File) -> Text;",
                "fn inspect(db: DB) -> DB;\nasync fn read(file: File) -> Stream;",
            ),
        ] {
            assert_eq!(numbers(&display(a, b, Skin::Fleet)), [(0, 1), (1, 2)]);
        }
    }

    #[test]
    fn one_large_insertion_keeps_the_matches_at_both_ends() {
        let old = "item: 1\n".repeat(512);
        let new = "item: 2\n".repeat(256) + &"other\n".repeat(512) + &"item: 3\n".repeat(256);
        let rows = numbers(&display(&old, &new, Skin::Fleet));
        assert_eq!(rows[255], (256, 256));
        assert!(rows[256..768].iter().all(|&(left, _)| left == 0));
        assert_eq!(rows[768], (257, 769));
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
