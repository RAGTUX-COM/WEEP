use super::{Hunk, HunkKind, IndexDiff};

impl IndexDiff {
    /// Combine the two patches in index coordinates. A direct HEAD-to-disk
    /// diff drops staged lines that were changed back in the working copy.
    pub fn combined_hunks(&self, head: &str, disk: &str) -> Option<Vec<Hunk>> {
        let staged = &self.staged.as_ref()?.hunks;
        let unstaged = &self.unstaged.as_ref()?.hunks;
        if staged.is_empty() || unstaged.is_empty() {
            return None;
        }
        let mut edits = staged
            .iter()
            .map(|h| (h.new_rows(), h.old_len as isize - h.new_len as isize, 0))
            .chain(
                unstaged
                    .iter()
                    .map(|h| (h.old_rows(), 0, h.new_len as isize - h.old_len as isize)),
            )
            .collect::<Vec<_>>();
        edits.sort_unstable_by_key(|(rows, ..)| rows.start);
        let mut edits = edits.into_iter().peekable();
        let mut old = head.lines();
        let mut new = disk.lines();
        let (mut index, mut row) = (0, 0);
        let mut hunks = Vec::new();
        while let Some((mut span, mut to_head, mut to_disk)) = edits.next() {
            while let Some((more, a, b)) = edits.next_if(|(r, ..)| r.start <= span.end) {
                span.end = span.end.max(more.end);
                to_head += a;
                to_disk += b;
            }
            let gap = span.start - index;
            for _ in 0..gap {
                if old.next()? != new.next()? {
                    return None;
                }
            }
            row += gap;
            index = span.end;
            let removed = span.len().checked_add_signed(to_head)?;
            let rows = span.len().checked_add_signed(to_disk)?;
            let before = old
                .by_ref()
                .take(removed)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if before.len() != removed || new.by_ref().take(rows).count() != rows {
                return None;
            }
            let kind = match (removed, rows) {
                (0, 0) => continue,
                (0, _) => HunkKind::Added,
                (_, 0) => HunkKind::Deleted,
                _ => HunkKind::Modified,
            };
            hunks.push(Hunk {
                row,
                rows,
                kind,
                old: before,
            });
            row += rows;
        }
        old.eq(new).then_some(hunks)
    }
}
