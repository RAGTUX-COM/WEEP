//! Align the editor's last empty line without changing the Git ranges.

use super::{DiffRow, Line, LineOp, RowLook, Tone};

/// A blank at the start of the change lines up with the other file's final line.
pub(super) fn align(ops: &mut [LineOp], old: &[Line], new: &[Line]) {
    use LineOp::*;
    let Some((last, rest)) = ops.split_last_mut() else {
        return;
    };
    let Keep(o, n) = *last else { return };
    let Some(prefix) = rest.iter().rposition(|op| matches!(op, Keep(..))) else {
        return;
    };
    let tail = &mut rest[prefix + 1..];
    if tail.is_empty() {
        return;
    }
    match tail[0] {
        Add(i) if new[i].text.is_empty() && tail.iter().all(|op| matches!(op, Add(_))) => {
            tail[0] = Keep(o, i);
            *last = Add(n);
        }
        Remove(i) if old[i].text.is_empty() && tail.iter().all(|op| matches!(op, Remove(_))) => {
            tail[0] = Keep(i, n);
            *last = Remove(o);
        }
        _ => {}
    }
}

pub(super) fn finish(rows: &mut [DiffRow]) {
    let Some((DiffRow::Pair { look, changed, .. }, rest)) = rows.split_last_mut() else {
        return;
    };
    let Some(DiffRow::Pair {
        look: Some(prev), ..
    }) = rest.last_mut()
    else {
        return;
    };
    prev.last_old = prev.tone == Tone::Added;
    prev.last_new = prev.tone == Tone::Deleted;
    *changed = false;
    *look = Some(RowLook {
        tone: prev.tone,
        change: prev.change,
        first: false,
        last_old: true,
        last_new: true,
        old_words: Vec::new(),
        new_words: Vec::new(),
    });
}

#[cfg(test)]
mod tests {
    use super::super::{build_rows, lines, phantom};
    use super::*;
    use LineOp::*;

    fn display(mut ops: Vec<LineOp>, old: &str, new: &str) -> Vec<DiffRow> {
        fn with_tail(t: &str) -> Vec<Line<'_>> {
            let mut rows = lines(t);
            rows.push(phantom(t).unwrap());
            rows
        }
        let (old, new) = (with_tail(old), with_tail(new));
        ops.push(Keep(old.len() - 1, new.len() - 1));
        align(&mut ops, &old, &new);
        let mut rows = build_rows(&ops, |_| (None, None));
        finish(&mut rows);
        rows
    }

    #[test]
    fn control_moves_past_a_blank_without_adding_a_second_action() {
        let old = "a\r\n";
        let new = "a\r\n\r\nb\r\n";
        for rows in [
            display(vec![Keep(0, 0), Add(1), Add(2)], old, new),
            display(vec![Keep(0, 0), Remove(1), Remove(2)], new, old),
        ] {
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
        for rows in [
            display(vec![Keep(0, 0), Add(1)], "a\n", "a\n\n"),
            display(vec![Keep(0, 0), Remove(1)], "a\n\n", "a\n"),
        ] {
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
        for (ops, old, new, tone) in [
            (vec![Keep(0, 0), Add(1)], "a\n", "a\nb\n", Tone::Added),
            (vec![Keep(0, 0), Remove(1)], "a\nb\n", "a\n", Tone::Deleted),
        ] {
            let rows = display(ops, old, new);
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
    fn only_paint_continues_after_a_replacement() {
        let rows = display(vec![Remove(0), Add(0)], "a\n", "b\n");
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
