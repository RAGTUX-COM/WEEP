use super::{InlineWords, Side, Skin};

pub(super) fn words(
    old: &[&str],
    new: &[&str],
    skin: Skin,
) -> (Vec<usize>, (InlineWords, InlineWords)) {
    let (pairs, (mut before, mut after)) =
        if skin == Skin::Fleet && !old.is_empty() && !new.is_empty() {
            crate::diff_words::paired_words(old, new)
        } else {
            (Vec::new(), crate::diff_words::source_words(old, new))
        };
    for (lines, rows) in [(old, &mut before), (new, &mut after)] {
        for (line, words) in lines.iter().zip(rows) {
            crate::editor::expand_ranges(line, words.iter_mut().map(|(r, _)| r));
        }
    }
    (pairs, (before, after))
}

pub(super) fn rows(
    old: &mut Vec<Option<Side>>,
    new: &mut Vec<Option<Side>>,
    skin: Skin,
) -> (InlineWords, InlineWords) {
    fn texts(sides: &[Option<Side>]) -> Vec<&str> {
        sides
            .iter()
            .map(|s| s.as_ref().map_or("", |s| s.text.as_ref()))
            .collect()
    }
    let (pairs, (mut before, mut after)) = words(&texts(old), &texts(new), skin);
    if !pairs.is_empty() {
        let len = old.len().max(new.len());
        let (sides, rows) = if old.len() < new.len() {
            (old, &mut before)
        } else {
            (new, &mut after)
        };
        sides.resize_with(len, || None);
        rows.resize_with(len, Vec::new);
        for (i, &j) in pairs.iter().enumerate().rev() {
            sides.swap(i, j);
            rows.swap(i, j);
        }
    }
    (before, after)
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
    fn separate_insertions_between_repeated_edits_keep_their_line_numbers() {
        let old = "let price = 1;\n".repeat(600);
        let edited = "let price = 2;\n".repeat(200);
        let added = "let tax = 1;\n".repeat(300);
        let new = format!("{edited}{added}{edited}{added}{edited}");
        let forward = numbers(&display(&old, &new, Skin::Fleet));
        let reverse = numbers(&display(&new, &old, Skin::Fleet));
        for line in 1..=1200 {
            let original = match line {
                1..=200 => line,
                501..=700 => line - 300,
                1001..=1200 => line - 600,
                _ => 0,
            };
            assert_eq!(forward[line - 1], (original, line));
            assert_eq!(reverse[line - 1], (line, original));
        }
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
    fn many_replacements_preserve_unchanged_rows_and_expand_tabs() {
        let source = |value: &str| {
            let row = format!("\tlet вес = {value};\n");
            format!("{}\tconst x = 0;\n{}", row.repeat(250), row.repeat(251))
        };
        let rows = display(&source("before"), &source("after"), Skin::Fleet);
        let start = "    let вес = ".len();
        assert_eq!(rows.len(), 503);
        for (i, row) in rows.iter().take(502).enumerate() {
            let DiffRow::Pair {
                look: Some(look), ..
            } = row
            else {
                panic!("expected change at row {i}")
            };
            if i == 250 {
                assert!(look.old_words.is_empty());
                assert!(look.new_words.is_empty());
            } else {
                assert_eq!(look.old_words, [(start..start + 6, Tone::Modified)]);
                assert_eq!(look.new_words, [(start..start + 5, Tone::Modified)]);
            }
        }
    }

    #[test]
    fn several_gaps_preserve_tabs_and_the_last_line() {
        let old = "\tмука 1\n\tсоль 2\n";
        let new = "вода\n\tмука 3\n\tсахар 7\n\tсоль 4\n";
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
        let DiffRow::Pair {
            look: Some(gap), ..
        } = &rows[2]
        else {
            panic!("expected sugar")
        };
        assert_eq!(gap.new_words, [(0.."    сахар 7".len(), Tone::Added)]);
        assert!(gap.old_words.is_empty());
    }
}
