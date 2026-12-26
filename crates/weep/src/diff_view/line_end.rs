//! Align the editor's last empty line without changing the Git ranges.

use super::{DiffRow, Line, LineOp, RowLook, Tone};
use LineOp::*;

// The ranges used for staging and Revert already include the editor's last line.
// Pair that line separately so it can't turn a pure insertion into a replacement.
pub(super) fn align(
    ops: &mut Vec<LineOp>,
    mut end: Option<LineOp>,
    old: &[Line],
    new: &[Line],
) -> Option<LineOp> {
    let mut start = ops
        .iter()
        .rposition(|op| matches!(op, Keep(..)))
        .map_or(0, |i| i + 1);
    let tail = &ops[start..];
    let removed = tail.iter().take_while(|op| matches!(op, Remove(_))).count();
    // Git includes the previous line when its only edit was the terminator.
    if let (Some(&Remove(o)), Some(&Add(n))) = (tail.first(), tail.get(removed)) {
        if (o + 1 == old.len() || n + 1 == new.len())
            && old[o] == new[n]
            && (tail.len() > 2 || end.is_some())
        {
            ops[start] = Keep(o, n);
            ops.remove(start + removed);
            start += 1;
        }
    }

    let tail = &mut ops[start..];
    match (end, tail.first().copied()) {
        (Some(Remove(0) | Add(0)), Some(_)) => return None,
        (Some(Keep(o, _) | Remove(o)), Some(Add(i)))
            if new[i].text.is_empty() && tail.iter().all(|op| matches!(op, Add(_))) =>
        {
            tail[0] = Keep(o, i);
            end = match end {
                Some(Keep(_, n)) => Some(Add(n)),
                _ => None,
            };
        }
        (Some(Keep(_, n) | Add(n)), Some(Remove(i)))
            if old[i].text.is_empty() && tail.iter().all(|op| matches!(op, Remove(_))) =>
        {
            tail[0] = Keep(i, n);
            end = match end {
                Some(Keep(o, _)) => Some(Remove(o)),
                _ => None,
            };
        }
        _ => {}
    }
    if matches!(ops.last(), None | Some(Keep(..))) {
        ops.extend(end);
        None
    } else {
        end
    }
}

pub(super) fn finish(rows: &mut [DiffRow]) {
    let Some((DiffRow::Pair { old, new, look, .. }, rest)) = rows.split_last_mut() else {
        return;
    };
    let Some(DiffRow::Pair {
        look: Some(prev), ..
    }) = rest.last_mut()
    else {
        return;
    };
    let last_old = prev.last_old && old.is_some() && prev.tone != Tone::Added;
    let last_new = prev.last_new && new.is_some() && prev.tone != Tone::Deleted;
    if !last_old && !last_new {
        return;
    }
    prev.last_old &= !last_old;
    prev.last_new &= !last_new;
    *look = Some(RowLook {
        tone: prev.tone,
        change: prev.change,
        first: false,
        last_old,
        last_new,
        old_words: Vec::new(),
        new_words: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::super::{DiffView, Skin};
    use super::*;
    use weep_git::{parse_hunks, revert_change};

    fn display(old: &str, new: &str, patch: &str) -> Vec<DiffRow> {
        let hunks = parse_hunks(patch);
        let (rows, changes) = DiffView::split_rows(
            Some(old),
            Some(new),
            (!patch.is_empty()).then_some(&hunks[..]),
            vec![],
            vec![],
            Skin::Fleet,
        );
        let actions = rows.paired.iter().filter_map(|row| match row {
            DiffRow::Pair { hunk, .. } => *hunk,
            _ => None,
        });
        assert!(actions.eq(0..changes.len()), "{old:?} -> {new:?}");
        if let [change] = changes.as_slice() {
            assert_eq!(revert_change(old, new, change), old.replace("\r\n", "\n"));
        }
        rows.paired
    }

    fn cells(rows: &[DiffRow]) -> Vec<(usize, usize, Option<Tone>)> {
        rows.iter()
            .filter_map(|row| match row {
                DiffRow::Pair { old, new, look, .. } => Some((
                    old.as_ref().map_or(0, |s| s.number),
                    new.as_ref().map_or(0, |s| s.number),
                    look.as_ref().map(|l| l.tone),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_prefix_is_marked_on_its_own_line() {
        for (old, new) in [("abc\nmap", "abc\nnew map"), ("abc\nnew map", "abc\nmap")] {
            let rows = display(old, new, "");
            assert!(matches!(&rows[0], DiffRow::Pair { look: None, .. }));
            let DiffRow::Pair {
                look: Some(look), ..
            } = &rows[1]
            else {
                panic!("missing prefix")
            };
            let (left, right) = if old.len() < new.len() {
                (0..0, 0..4)
            } else {
                (0..4, 0..0)
            };
            assert_eq!(look.old_words, [(left, Tone::Deleted)]);
            assert_eq!(look.new_words, [(right, Tone::Added)]);
        }
    }

    #[test]
    fn shorter_column_stops_at_its_last_replacement() {
        for (old, new, last_old, last_new) in [
            ("red\nblue\ngreen\nsame", "violet\nsame", false, true),
            ("violet\nsame", "red\nblue\ngreen\nsame", true, false),
        ] {
            let rows = display(old, new, "");
            let DiffRow::Pair {
                look: Some(look), ..
            } = &rows[0]
            else {
                panic!("missing replacement")
            };
            assert_eq!((look.last_old, look.last_new), (last_old, last_new));
        }
    }

    #[test]
    fn a_staged_change_undone_on_the_last_line_keeps_its_action() {
        for text in ["last", "last\n", "last\r\n"] {
            let rows = display(text, text, "@@ -1 +1 @@\n-last\n+last\n");
            let DiffRow::Pair {
                hunk: Some(0),
                look: Some(look),
                ..
            } = &rows[0]
            else {
                panic!("missing staged change")
            };
            assert_eq!(look.tone, Tone::Modified);
            assert_eq!(look.old_words, [(0..4, Tone::Modified)]);
            assert_eq!(look.new_words, look.old_words);
        }
    }

    #[test]
    fn small_edits_keep_their_actions_and_order() {
        let cases = [
            "",
            "\n",
            "a",
            "a\n",
            "\na",
            "a\n\r",
            "a\nb",
            "a\nb\n",
            "a\n\nb",
            "a\n\n",
            "\n\n",
            "b\na",
            "a\r\nb\r\n",
        ];
        for old in cases {
            for new in cases {
                let rows = display(old, new, "");
                for (left, text) in [(true, old), (false, new)] {
                    if text.is_empty() {
                        continue;
                    }
                    let numbers = rows.iter().filter_map(|row| match row {
                        DiffRow::Pair { old, new, .. } => {
                            if left { old } else { new }.as_ref().map(|s| s.number)
                        }
                        _ => None,
                    });
                    assert!(
                        numbers.eq(1..=text.split('\n').count()),
                        "{old:?} -> {new:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_final_unterminated_line_does_not_replace_a_blank() {
        use Tone::*;
        for (old, new) in [("a\n", "a\nb"), ("a\r\n", "a\r\nb")] {
            let added = display(old, new, "");
            assert_eq!(
                cells(&added),
                [(1, 1, None), (0, 2, Some(Added)), (2, 0, None)]
            );
            let removed = display(new, old, "");
            assert_eq!(
                cells(&removed),
                [(1, 1, None), (2, 0, Some(Deleted)), (0, 2, None)]
            );
        }
        assert_eq!(cells(&display("", "b", "")), [(0, 1, Some(Added))]);
        assert_eq!(cells(&display("b", "", "")), [(1, 0, Some(Deleted))]);
        assert_eq!(
            cells(&display("a\n", "a\n\nb", "")),
            [(1, 1, None), (2, 2, None), (0, 3, Some(Added))]
        );
    }

    #[test]
    fn git_includes_the_unchanged_word_when_only_its_terminator_changes() {
        use Tone::*;
        for patch in ["", "@@ -2 +2 @@\n-b\n+b"] {
            assert_eq!(
                cells(&display("a\nb", "a\nb\n", patch)),
                [(1, 1, None), (2, 2, None), (0, 3, Some(Added))]
            );
            assert_eq!(
                cells(&display("a\nb\n", "a\nb", patch)),
                [(1, 1, None), (2, 2, None), (3, 0, Some(Deleted))]
            );
        }
        let rows = display("a\nb", "a\nb\nc\n", "@@ -2 +2,2 @@\n-b\n+b\n+c");
        assert_eq!(
            cells(&rows),
            [
                (1, 1, None),
                (2, 2, None),
                (0, 3, Some(Added)),
                (0, 4, Some(Added))
            ]
        );
        assert!(matches!(rows[2], DiffRow::Pair { hunk: Some(0), .. }));
    }

    #[test]
    fn final_unpaired_blank_does_not_displace_a_real_edit() {
        let rows = display("a\nb\n", "a\nc", "");
        assert_eq!(
            cells(&rows),
            [
                (1, 1, None),
                (2, 2, Some(Tone::Modified)),
                (3, 0, Some(Tone::Modified))
            ]
        );
        assert!(matches!(rows[2], DiffRow::Pair { changed: false, .. }));
        let rows = display(
            "x\na\n",
            "y\na\nb",
            "@@ -1 +1 @@\n-x\n+y\n@@ -2,0 +3 @@\n+b",
        );
        assert!(matches!(
            rows.as_slice(),
            [
                DiffRow::Pair { hunk: Some(0), .. },
                _,
                DiffRow::Pair {
                    hunk: Some(1),
                    look: Some(RowLook {
                        tone: Tone::Added,
                        ..
                    }),
                    ..
                },
                DiffRow::Pair {
                    hunk: None,
                    changed: false,
                    ..
                }
            ]
        ));
    }

    #[test]
    fn control_moves_past_a_blank_without_adding_a_second_action() {
        let old = "a\r\n";
        let new = "a\r\n\r\nb\r\n";
        for rows in [display(old, new, ""), display(new, old, "")] {
            assert!(matches!(
                rows.as_slice(),
                [
                    _,
                    DiffRow::Pair {
                        look: None,
                        changed: false,
                        ..
                    },
                    DiffRow::Pair {
                        hunk: Some(0),
                        changed: true,
                        ..
                    },
                    DiffRow::Pair {
                        hunk: None,
                        changed: false,
                        look: Some(_),
                        ..
                    }
                ]
            ));
        }
    }

    #[test]
    fn a_single_blank_keeps_its_action_on_the_unpaired_line() {
        for rows in [display("a\n", "a\n\n", ""), display("a\n\n", "a\n", "")] {
            assert!(matches!(
                rows[1],
                DiffRow::Pair {
                    hunk: None,
                    changed: false,
                    ..
                }
            ));
            assert!(matches!(
                rows[2],
                DiffRow::Pair {
                    hunk: Some(0),
                    changed: true,
                    ..
                }
            ));
        }
    }

    #[test]
    fn the_final_wash_does_not_add_a_second_action() {
        for (old, new, tone) in [
            ("a\n", "a\nb\n", Tone::Added),
            ("a\nb\n", "a\n", Tone::Deleted),
        ] {
            let rows = display(old, new, "");
            let DiffRow::Pair {
                hunk: Some(0),
                changed: true,
                look: Some(first),
                ..
            } = &rows[1]
            else {
                panic!("missing change");
            };
            assert_eq!(first.last_old, tone == Tone::Added);
            assert_eq!(first.last_new, tone == Tone::Deleted);
            assert!(matches!(&rows[2], DiffRow::Pair {
                hunk: None, changed: false, look: Some(last), ..
            } if last.tone == tone));
        }
    }

    #[test]
    fn terminal_fill_cannot_resume_after_a_gap() {
        for (old, new, left, right) in [
            ("a\nb\n", "c\n", true, false),
            ("a\n", "b\nc\n", false, true),
        ] {
            let rows = display(old, new, "");
            let Some(DiffRow::Pair {
                look: Some(tail), ..
            }) = rows.last()
            else {
                panic!("missing terminator")
            };
            assert_eq!((tail.last_old, tail.last_new), (left, right));
        }
    }

    #[test]
    fn only_paint_continues_after_a_replacement() {
        let rows = display("a\n", "b\n", "");
        assert!(matches!(
            rows.as_slice(),
            [
                DiffRow::Pair {
                    hunk: Some(0),
                    look: Some(RowLook {
                        last_old: false,
                        last_new: false,
                        ..
                    }),
                    ..
                },
                DiffRow::Pair {
                    hunk: None,
                    changed: false,
                    look: Some(RowLook {
                        last_old: true,
                        last_new: true,
                        ..
                    }),
                    ..
                }
            ]
        ));
    }
}
