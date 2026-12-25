//! The last commit contributes a read-only tail to Changed Files.
//! A working file always keeps its normal key, checkbox and live document.

use super::*;
use crate::git_tool::{amend_only, GitTool};

pub(super) struct AmendCards {
    pub diff: Arc<RevisionDiff>,
    first: usize,
    indices: Vec<usize>,
}

impl AmendCards {
    fn append(&mut self, root: &Path, sources: &mut Vec<DiffSource>) {
        self.first = sources.len();
        self.indices = amend_only(&self.diff, sources.iter().filter_map(|s| s.entry.as_ref()));
        for &ix in &self.indices {
            let entry = &self.diff.entries[ix];
            let mut source = DiffSource::file(root, &entry.path);
            // Never reuse a previous working card's expanded state or cached
            // rows for the committed version of the same path.
            source.key = format!(
                "{}:{}",
                self.diff.target_id.as_deref().unwrap_or_default(),
                source.key
            );
            if entry.status != Status::Deleted {
                source.path = Some(entry.path.clone());
            }
            sources.push(source);
        }
    }

    pub fn index(&self, card: usize) -> Option<usize> {
        self.indices.get(card.checked_sub(self.first)?).copied()
    }

    pub fn entry(&self, card: usize) -> Option<&StatusEntry> {
        self.diff.entries.get(self.index(card)?)
    }
}

impl DiffView {
    pub(crate) fn follow_amend(&mut self, tool: &gpui::Entity<GitTool>, cx: &mut Context<Self>) {
        let initial = tool.read(cx).amend_diff().cloned();
        self.sync_amend(initial, cx);
        cx.observe(tool, |view, tool, cx| {
            let diff = tool.read(cx).amend_diff().cloned();
            view.sync_amend(diff, cx);
        })
        .detach();
    }

    fn sync_amend(&mut self, diff: Option<Arc<RevisionDiff>>, cx: &mut Context<Self>) {
        match (&self.amend, &diff) {
            (None, None) => return,
            (Some(cards), Some(diff)) if Arc::ptr_eq(&cards.diff, diff) => return,
            _ => {}
        }
        let live = self
            .sources
            .iter()
            .filter(|s| s.entry.is_some())
            .cloned()
            .collect();
        for s in self.sources.iter().filter(|s| s.entry.is_none()) {
            self.loaded.remove(&s.key);
        }
        self.amend = diff.map(|diff| AmendCards {
            diff,
            first: 0,
            indices: Vec::new(),
        });
        self.replace_live(live);
        self.schedule_cards(false, cx);
    }

    pub(super) fn replace_live(&mut self, mut live: Vec<DiffSource>) {
        if let (Some(cards), Some(repo)) = (&mut self.amend, &self.repo) {
            cards.append(&repo.root, &mut live);
        }
        self.replace_sources(live);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, status: Status) -> StatusEntry {
        StatusEntry {
            path: Path::new("root").join(name),
            old_path: None,
            staged: false,
            unstaged: false,
            status,
        }
    }

    #[test]
    fn only_live_cards_contribute_to_staging_and_revert() {
        let root = Path::new("root");
        let work = entry("a", Status::Modified);
        let mut live = DiffSource::file(root, &work.path);
        live.path = Some(work.path.clone());
        live.entry = Some(work.clone());
        let mut sources = vec![live];
        let mut cards = AmendCards {
            diff: Arc::new(RevisionDiff {
                source_id: Some("base".into()),
                target_id: Some("head".into()),
                entries: vec![
                    work,
                    entry("b", Status::Modified),
                    entry("gone", Status::Deleted),
                ],
            }),
            first: 0,
            indices: Vec::new(),
        };
        cards.append(root, &mut sources);
        assert_eq!(sources.len(), 3);
        assert!(cards.entry(0).is_none());
        assert_eq!(cards.entry(1).unwrap().path, root.join("b"));
        assert_eq!(cards.entry(2).unwrap().status, Status::Deleted);
        assert!(sources[0].revert_entry().is_some());
        assert!(sources[1..]
            .iter()
            .all(|s| s.entry.is_none() && s.revert_entry().is_none()));
        assert!(sources[1].edit_path().is_some());
        assert!(sources[2].edit_path().is_none());
        // A disappearing working change reveals the original on refresh.
        let old_key = sources[0].key.clone();
        sources.clear();
        cards.append(root, &mut sources);
        assert_eq!(sources.len(), 3);
        assert_ne!(old_key, sources[0].key);
        assert_eq!(cards.entry(0).unwrap().path, root.join("a"));
    }
}
