//! The empty line below a terminal newline belongs to the editor.
//! It can carry the end of a wash, but cannot own a Git action.

use super::{DiffRow, Line, LineOp, RowLook, Tone};

/// A blank followed by more text at EOF lines up with the other
/// editor's final empty line. Keep the original hunk for Git and
/// change only the operations used to paint it.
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
    if tail.len() < 2 {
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
    // A one-sided tail after alignment already ends in a wash.
    if look.is_some() {
        *changed = false;
        return;
    }
    if let Some(DiffRow::Pair {
        look: Some(prev), ..
    }) = rest.last_mut()
    {
        if prev.tone == Tone::Modified {
            prev.last = false;
            *look = Some(RowLook {
                tone: prev.tone,
                change: prev.change,
                first: false,
                last: true,
                old_words: Vec::new(),
                new_words: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{build_rows, lines, phantom};
    use super::*;
    use LineOp::*;

    fn display(mut ops: Vec<LineOp>, old: &str, new: &str) -> Vec<DiffRow> {
        let with_tail = |t: &str| {
            let mut rows = lines(t);
            rows.push(phantom(t).unwrap());
            rows
        };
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
    fn a_single_blank_still_has_a_real_hunk() {
        let rows = display(vec![Keep(0, 0), Add(1)], "a\n", "a\n\n");
        assert!(matches!(
            rows[1],
            DiffRow::Pair {
                hunk: Some(0),
                changed: true,
                ..
            }
        ));
        assert!(matches!(
            rows[2],
            DiffRow::Pair {
                look: None,
                changed: false,
                ..
            }
        ));
    }

    #[test]
    fn only_paint_continues_after_a_replacement() {
        let rows = display(vec![Remove(0), Add(0)], "a\n", "b\n");
        assert!(matches!(
            rows.as_slice(),
            [
                DiffRow::Pair {
                    hunk: Some(0),
                    look: Some(RowLook { last: false, .. }),
                    ..
                },
                DiffRow::Pair {
                    hunk: None,
                    changed: false,
                    look: Some(RowLook { last: true, .. }),
                    ..
                }
            ]
        ));
    }
}
