use super::{Difference, Level, Made, Store, Workspace};
use crate::workspace::open_files::entry_type;
use anyhow::{ensure, Context as _, Result};
use gpui::{AppContext, Context};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path};
use weep_search::edit_file::EditFile;

impl Workspace {
    pub(super) fn do_restore(&mut self, diffs: Vec<Difference>, cx: &mut Context<Self>) {
        let saved = self.take_snapshot(Some("Before restore".into()), cx);
        let prepared = cx.background_spawn(async move {
            let (store, made) = saved.await?;
            check_backup(&store, made, diffs)
        });
        cx.spawn(async move |this, cx| {
            let ready = prepared.await;
            let _ = this.update(cx, |this, cx| {
                this.refresh_snapshots(cx);
                match ready {
                    Ok((diffs, report)) => this.apply_restore(diffs, report, cx),
                    Err(e) => this.notify_error("Cannot restore snapshot", format!("{e:#}"), cx),
                }
            });
        })
        .detach();
    }

    fn apply_restore(
        &mut self,
        diffs: Vec<Difference>,
        mut report: RestoreReport,
        cx: &mut Context<Self>,
    ) {
        let open = self.open_files(cx);
        let mut closed = Vec::new();
        for d in diffs {
            let path = self.root.join(&d.path);
            if let Some(doc) = self.open_document_for(&path, cx) {
                let edit = open.check(&path).and_then(|()| {
                    doc.update(cx, |doc, cx| doc.check_file(cx));
                    self.restore_document(&path, &d, cx)
                });
                match edit {
                    Ok(()) => report.edited += 1,
                    Err(e) => report.skip(&d.path, e),
                }
            } else {
                closed.push(d);
            }
        }
        let root = self.root.clone();
        let write = cx.background_spawn(async move {
            for d in closed {
                let result = open
                    .check(&root.join(&d.path))
                    .and_then(|()| restore_on_disk(&root, &d));
                match result {
                    Ok(()) => report.written += 1,
                    Err(e) => report.skip(&d.path, e),
                }
            }
            report
        });
        cx.spawn(async move |this, cx| {
            let report = write.await;
            let _ = this.update(cx, |this, cx| {
                if report.written != 0 {
                    this.files_changed(cx);
                }
                let shown: Vec<_> = this.history.tabs.iter().map(|(id, _)| id.clone()).collect();
                for id in shown {
                    this.load_snapshot_tab(id, false, cx);
                }
                let (level, title, message) = report.summary();
                this.notify(level, title, Some(message), cx);
            });
        })
        .detach();
    }

    fn restore_document(&self, path: &Path, d: &Difference, cx: &mut Context<Self>) -> Result<()> {
        let editor = self
            .editor_for_path(path, cx)
            .context("No editable view for this file")?;
        let view = editor.read(cx);
        let doc = view.document.read(cx);
        let text = Self::editable_text(doc)?;
        ensure!(view.can_edit(cx), "File is read-only");
        ensure!(
            d.now.as_deref() == Some(doc.buffer.text_for_file().as_bytes()),
            "File changed after the preview"
        );
        ensure!(
            std::str::from_utf8(&d.old).is_ok() && !d.old.contains(&0),
            "Close the file first to restore binary data"
        );
        let edit = weep_history::restore_edit(&text, &d.old)
            .context("Close the file first to restore its original line endings")?;
        let version = view.version(cx);
        editor.update(cx, |e, cx| e.replace_ranges(vec![edit], cx));
        ensure!(
            editor.read(cx).version(cx) != version,
            "Could not edit this document"
        );
        Ok(())
    }
}

/// A snapshot can omit an ignored, unreadable or oversized file. Its prior
/// contents must be recoverable before we replace them.
fn check_backup(
    store: &Store,
    made: Made,
    diffs: Vec<Difference>,
) -> Result<(Vec<Difference>, RestoreReport)> {
    let before = match made {
        Made::Snapshot(snapshot) => snapshot,
        Made::NoChanges => store
            .list()?
            .into_iter()
            .next()
            .context("Backup not found")?,
    };
    let tree = store.tree(&before.id)?;
    let mut report = RestoreReport::default();
    let mut ready = Vec::new();
    for d in diffs {
        if let Some(now) = &d.now {
            let Ok(i) = tree.binary_search_by(|e| e.path.cmp(&d.path)) else {
                report.skip(&d.path, "File was not backed up");
                continue;
            };
            if store.read(&tree[i])? != *now {
                report.skip(&d.path, "File changed after the preview");
                continue;
            }
        }
        ready.push(d);
    }
    Ok((ready, report))
}

fn restore_on_disk(root: &Path, d: &Difference) -> Result<()> {
    let name = Path::new(&d.path);
    let filename = name.file_name().context("Invalid snapshot path")?;
    ensure!(
        name.components().all(|c| matches!(c, Component::Normal(_))),
        "Invalid snapshot path"
    );
    #[cfg(windows)]
    ensure!(!d.path.contains(':'), "Invalid snapshot path");
    let mut path = root.to_path_buf();
    for part in name.parent().context("Invalid snapshot path")?.components() {
        path.push(part);
        if d.now.is_none() && !path.try_exists()? {
            fs::create_dir(&path)?;
        }
        ensure!(entry_type(&path)?.is_dir(), "Expected a folder");
    }
    path.push(filename);
    if let Some(now) = &d.now {
        ensure!(entry_type(&path)?.is_file(), "Not a regular file");
        let file = EditFile::open(&path, now.len() as u64)?;
        ensure!(file.bytes() == now, "File changed on disk");
        file.replace(&d.old)?;
    } else {
        let mut file = fs::File::create_new(&path).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                io::Error::other("File was created after the preview")
            } else {
                e
            }
        })?;
        file.write_all(&d.old)?;
    }
    Ok(())
}

#[derive(Default)]
struct RestoreReport {
    written: usize,
    edited: usize,
    skipped: usize,
    first_error: String,
}

impl RestoreReport {
    fn skip(&mut self, path: &str, error: impl std::fmt::Display) {
        self.skipped += 1;
        if self.skipped == 1 {
            self.first_error = format!("{path}: {error}");
        }
    }

    fn summary(&self) -> (Level, &'static str, String) {
        let total = self.written + self.edited;
        let (level, title) = if total == 0 {
            (Level::Error, "Nothing restored")
        } else if self.skipped > 0 {
            (Level::Warning, "Snapshot partially restored")
        } else {
            (Level::Success, "Snapshot restored")
        };
        let mut message = match total {
            0 => String::new(),
            1 => "1 file restored".into(),
            n => format!("{n} files restored"),
        };
        if self.edited > 0 {
            if self.edited == total {
                message.push_str(" in the editor");
            } else {
                message.push_str(&format!(" ({} in the editor)", self.edited));
            }
        }
        if self.skipped > 0 {
            if total > 0 {
                message.push_str(", ");
            }
            message.push_str(&format!("{} skipped\n{}", self.skipped, self.first_error));
        }
        (level, title, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use weep_history::Options;

    fn change(path: &str, now: Option<&[u8]>) -> Difference {
        Difference {
            path: path.into(),
            now: now.map(<[u8]>::to_vec),
            old: b"old".to_vec(),
        }
    }

    #[test]
    fn only_overwrite_exactly_what_was_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let file = root.join("note");
        let preview = change("note", Some(b"1234"));
        fs::write(&file, b"1235").unwrap();
        assert!(restore_on_disk(root, &preview).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"1235");
        fs::rename(&file, root.join("moved")).unwrap();
        assert!(restore_on_disk(root, &preview).is_err());
        assert!(!file.exists());
        fs::write(&file, b"1234").unwrap();
        restore_on_disk(root, &preview).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"old");
    }

    #[test]
    fn restore_a_deleted_file_without_replacing_a_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let preview = change("notes/fruit", None);
        let file = root.join("notes/fruit");
        restore_on_disk(root, &preview).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"old");
        fs::write(&file, b"pear").unwrap();
        assert!(restore_on_disk(root, &preview).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"pear");
        assert!(restore_on_disk(root, &change("notes/../other", None)).is_err());
        assert!(!root.join("other").exists());
    }

    #[test]
    fn backup_must_contain_the_current_bytes_even_when_no_new_snapshot_was_made() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("work");
        fs::create_dir(&root).unwrap();
        let store = Store::open(&dir.path().join("history"), &root);
        let opts = Options {
            exclude: &[],
            max_bytes: 32,
            label: None,
            now: 1,
            offset: 0,
            keep: 3,
        };
        fs::write(root.join("note"), b"new").unwrap();
        fs::write(root.join("large"), [b'a'; 128]).unwrap();
        let current = change("note", Some(b"new"));
        let stale = change("note", Some(b"was"));
        let missing = change("gone", None);
        let large = change("large", Some(&[b'a'; 128]));
        for _ in 0..2 {
            let made = store.make(&HashMap::new(), &opts).unwrap();
            let (diffs, report) = check_backup(
                &store,
                made,
                vec![
                    current.clone(),
                    stale.clone(),
                    missing.clone(),
                    large.clone(),
                ],
            )
            .unwrap();
            assert_eq!(diffs, [current.clone(), missing.clone()]);
            assert_eq!(report.skipped, 2);
        }
    }

    #[test]
    fn one_summary_covers_full_failure_partial_and_unsaved_edits() {
        let mut report = RestoreReport::default();
        report.skip("notes/pear", "File is read-only");
        let (level, title, detail) = report.summary();
        assert_eq!(level, Level::Error);
        assert_eq!(title, "Nothing restored");
        assert!(detail.contains("notes/pear") && detail.contains("read-only"));
        report.written = 1;
        report.edited = 1;
        let (level, title, detail) = report.summary();
        assert_eq!(level, Level::Warning);
        assert_eq!(title, "Snapshot partially restored");
        assert!(detail.contains("2 files restored") && detail.contains("1 skipped"));
        assert!(detail.contains("editor"));
        let report = RestoreReport {
            written: 1,
            ..Default::default()
        };
        assert_eq!(
            report.summary(),
            (
                Level::Success,
                "Snapshot restored",
                "1 file restored".into()
            )
        );
    }
}
