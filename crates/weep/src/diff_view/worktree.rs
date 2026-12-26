use super::*;

#[derive(PartialEq, Eq)]
pub(super) struct Stamp {
    modified: Option<std::time::SystemTime>,
    len: u64,
}

fn stamps(repo: &Repo, diff: &RevisionDiff, commit: bool) -> Vec<Option<Stamp>> {
    diff.entries
        .iter()
        .map(|entry| {
            let meta = repo.revision_edit_metadata(&entry.path).ok().or_else(|| {
                if commit && entry.status == Status::Renamed {
                    repo.revision_edit_metadata(entry.old_path.as_deref()?).ok()
                } else {
                    None
                }
            })?;
            Some(Stamp {
                modified: meta.modified().ok(),
                len: meta.len(),
            })
        })
        .collect()
}

impl DiffView {
    pub(super) fn scan_revision(&mut self, initial: bool, cx: &mut Context<Self>) {
        let Some(cards) = &self.revision else { return };
        let previous = cards.diff.clone();
        let commit = matches!(cards.title, RevisionTitle::Commit(_));
        if !initial && previous.target_id.is_some() {
            return;
        }
        let repo = cards.repo.clone();
        self.refreshing = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut diff = previous;
                    if !initial {
                        let base = diff
                            .source_id
                            .as_deref()
                            .ok_or_else(|| anyhow::anyhow!("Missing base commit"))?;
                        let current = repo.compare_worktree(base)?;
                        if current != *diff {
                            diff = Arc::new(current);
                        }
                    }
                    let disk = stamps(&repo, &diff, commit);
                    Ok::<_, anyhow::Error>((diff, disk))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.refreshing = false;
                match result {
                    Ok((diff, disk)) => this.show_scan(diff, disk, initial, cx),
                    Err(error) => {
                        if let Some(cards) = &mut this.revision {
                            cards.refresh_error =
                                Some(format!("Cannot refresh comparison: {error:#}"));
                            cx.notify();
                        }
                    }
                }
                if std::mem::take(&mut this.refresh_again) {
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn show_scan(
        &mut self,
        diff: Arc<RevisionDiff>,
        disk: Vec<Option<Stamp>>,
        initial: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cards) = &mut self.revision else {
            return;
        };
        let changed = !Arc::ptr_eq(&cards.diff, &diff);
        let recovered = cards.refresh_error.take().is_some();
        if !initial && !changed && !recovered && cards.disk == disk {
            return;
        }
        let previous = std::mem::replace(&mut cards.disk, disk);
        if changed {
            cards.diff = diff;
            cards.reads.clear();
            cards.errors.clear();
            let sources = cards.sources();
            self.replace_sources(sources);
            self.rows.retain(|key, _| self.expanded.contains(key));
        }
        let cards = self.revision.as_ref().unwrap();
        let mut reload = Vec::new();
        for (ix, (source, entry)) in self.sources.iter_mut().zip(&cards.diff.entries).enumerate() {
            // The first scan can finish after File History bound a new name.
            source.path = (cards.disk[ix].is_some()
                || cards.history_files.contains_key(&entry.path))
            .then(|| entry.path.clone());
            if !initial
                && self.expanded.contains(&source.key)
                && (changed || previous.get(ix) != cards.disk.get(ix))
            {
                reload.push(source.key.clone());
            }
        }
        for key in reload {
            self.sync_revision_card(key, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_commit_can_offer_edit_on_the_other_side_of_a_rename() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo {
            root: dir.path().into(),
        };
        let old = dir.path().join("old");
        std::fs::write(&old, "still on main").unwrap();
        let diff = RevisionDiff {
            source_id: Some("before".into()),
            target_id: Some("after".into()),
            entries: vec![StatusEntry {
                path: dir.path().join("new"),
                old_path: Some(old),
                status: Status::Renamed,
                staged: false,
                unstaged: false,
            }],
        };
        assert!(stamps(&repo, &diff, true)[0].is_some());
        assert!(stamps(&repo, &diff, false)[0].is_none());
    }

    #[test]
    fn a_second_save_can_change_an_open_file_without_changing_git_status() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo {
            root: dir.path().into(),
        };
        let path = dir.path().join("a");
        let diff = RevisionDiff {
            source_id: Some("abc".into()),
            target_id: None,
            entries: vec![StatusEntry {
                path: path.clone(),
                status: Status::Modified,
                staged: false,
                unstaged: true,
                old_path: None,
            }],
        };
        assert!(stamps(&repo, &diff, false)[0].is_none());
        std::fs::write(&path, "first").unwrap();
        let before = stamps(&repo, &diff, false);
        std::fs::write(&path, "second version").unwrap();
        let after = stamps(&repo, &diff, false);
        assert!(before[0].is_some() && after[0].is_some() && after != before);
        assert!(after == stamps(&repo, &diff, false));
    }
}
