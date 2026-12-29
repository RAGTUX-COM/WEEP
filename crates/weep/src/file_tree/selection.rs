use super::{FileTarget, Row};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(super) struct Selection<T = usize> {
    pub lead: Option<T>,
    pub members: Vec<T>,
    pub anchor: Option<T>,
    pub highlight: Option<T>,
}

impl<T> Selection<T> {
    fn map<U>(&self, mut lookup: impl FnMut(&T) -> Option<U>) -> Selection<U> {
        Selection {
            highlight: self.highlight.as_ref().and_then(&mut lookup),
            lead: self.lead.as_ref().and_then(&mut lookup),
            anchor: self.anchor.as_ref().and_then(&mut lookup),
            members: self.members.iter().filter_map(lookup).collect(),
        }
    }
}

/// A folded selection can reappear, but its hidden files must never be
/// targets for the clipboard, drag, delete, rename or Git.
pub(super) struct Folded {
    saved: Selection<FileTarget>,
    pub parent: usize,
}

impl Selection {
    pub fn root() -> Self {
        Self {
            lead: Some(0),
            members: vec![0],
            anchor: None,
            highlight: None,
        }
    }

    pub fn after_drop(rows: &[Row], folder: &Path, paths: &[PathBuf]) -> Option<Self> {
        let paths: HashSet<_> = paths.iter().map(PathBuf::as_path).collect();
        let mut members = Vec::new();
        let mut lead = None;
        for (ix, row) in rows.iter().enumerate() {
            // A drop can join the folder and its only child into one compact row.
            if row
                .path
                .ancestors()
                .take(row.names.len())
                .any(|p| paths.contains(p))
            {
                members.push(ix);
                if row.path.starts_with(folder) {
                    lead.get_or_insert(ix);
                }
            }
        }
        let lead = lead.or_else(|| members.first().copied())?;
        Some(Self {
            lead: Some(lead),
            members,
            anchor: Some(lead),
            highlight: Some(lead),
        })
    }

    pub fn rebind(&mut self, before: &[Row], after: &[Row], folded: &mut Option<Folded>) {
        if before.is_empty() {
            return;
        }
        let saved = match folded.take() {
            Some(hidden) => hidden.saved,
            None => self.map(|&ix| before.get(ix).map(FileTarget::from)),
        };
        let index: HashMap<_, _> = after
            .iter()
            .enumerate()
            .map(|(i, r)| (r.path.as_path(), i))
            .collect();
        let visible = |target: &FileTarget| {
            index
                .get(target.path.as_path())
                .copied()
                .filter(|&ix| after[ix].is_dir == target.is_dir)
        };
        let hidden = |target: &FileTarget| {
            target
                .path
                .ancestors()
                .skip(1)
                .find_map(|path| index.get(path).copied())
                .filter(|&ix| after[ix].is_dir && !after[ix].expanded)
        };
        *self = saved.map(visible);
        if self.lead.is_none() {
            self.lead = self.members.last().copied();
        }
        let cursor = saved.highlight.iter().chain(&saved.lead);
        if let Some(parent) = cursor
            .chain(&saved.anchor)
            .chain(&saved.members)
            .find_map(hidden)
        {
            // A second selected path may have disappeared from an open
            // folder. Never revive that one if a file takes its old name.
            let saved = saved.map(|t| visible(t).or_else(|| hidden(t)).map(|_| t.clone()));
            *folded = Some(Folded { saved, parent });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(path: &str, dir: bool, expanded: bool) -> Row {
        Row {
            path: path.into(),
            is_dir: dir,
            expanded,
            depth: 0,
            names: vec![path.rsplit('/').next().unwrap().into()],
            index: vec![],
            last: false,
            rails: vec![],
        }
    }
    fn file(path: &str) -> Row {
        row(path, false, false)
    }
    fn dir(expanded: bool) -> Row {
        row("project/src", true, expanded)
    }
    fn pick(i: usize) -> Selection {
        Selection {
            lead: Some(i),
            members: vec![i],
            anchor: Some(i),
            highlight: Some(i),
        }
    }

    #[test]
    fn a_partial_drop_keeps_the_failed_row_and_focuses_the_moved_one() {
        let rows = [file("a"), file("dst/a"), file("dst/b")];
        let selected =
            Selection::after_drop(&rows, Path::new("dst"), &["a".into(), "dst/b".into()]).unwrap();
        assert_eq!(selected.members, [0, 2]);
        assert_eq!((selected.lead, selected.highlight), (Some(2), Some(2)));
    }

    #[test]
    fn folding_hides_a_file_from_commands_and_reopening_finds_its_new_index() {
        let open = [dir(true), file("project/src/b.js"), file("project/z")];
        let closed = [dir(false), file("project/z")];
        let mut visible = pick(1);
        let mut folded = None;
        visible.rebind(&open, &closed, &mut folded);
        assert!(visible.members.is_empty());
        assert_eq!(
            (visible.lead, visible.anchor, visible.highlight),
            (None, None, None)
        );
        assert_eq!(folded.as_ref().unwrap().parent, 0);
        let changed = [
            dir(true),
            file("project/src/a.js"),
            file("project/src/b.js"),
            file("project/z"),
        ];
        visible.rebind(&closed, &changed, &mut folded);
        assert!(folded.is_none());
        assert_eq!(visible.members, [2]);
        assert_eq!(
            (visible.lead, visible.anchor, visible.highlight),
            (Some(2), Some(2), Some(2))
        );
    }

    #[test]
    fn a_refresh_keeps_the_range_anchor_and_the_independent_keyboard_cursor() {
        let old = [file("a"), file("b"), file("c")];
        let new = [file("a"), file("aa"), file("b"), file("c")];
        let mut visible = Selection {
            members: vec![0, 1],
            lead: Some(0),
            anchor: Some(1),
            highlight: Some(2),
        };
        let mut folded = None;
        visible.rebind(&old, &new, &mut folded);
        assert_eq!(visible.members, [0, 2]);
        assert_eq!(
            (visible.lead, visible.anchor, visible.highlight),
            (Some(0), Some(2), Some(3))
        );
    }

    #[test]
    fn a_fold_keeps_the_hidden_file_but_not_a_deleted_neighbour() {
        let open = [dir(true), file("project/src/b.js"), file("project/z")];
        let closed = [dir(false)];
        let mut visible = pick(1);
        visible.members.push(2);
        let mut folded = None;
        visible.rebind(&open, &closed, &mut folded);
        assert!(visible.members.is_empty());
        visible.rebind(&closed, &open, &mut folded);
        assert_eq!(visible.members, [1]);
        assert!(folded.is_none());
    }

    #[test]
    fn deletion_cannot_transfer_commands_to_a_neighbour_or_replacement_directory() {
        let old = [file("a"), file("b"), file("c")];
        for new in [
            vec![file("a"), file("c")],
            vec![file("a"), row("b", true, false), file("c")],
        ] {
            let mut visible = pick(1);
            let mut folded = None;
            visible.rebind(&old, &new, &mut folded);
            assert!(visible.members.is_empty());
            assert_eq!(visible.lead, None);
            assert!(folded.is_none());
        }
    }
}
