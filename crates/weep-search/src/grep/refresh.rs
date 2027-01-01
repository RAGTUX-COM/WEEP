use super::{read_text, search_root, FileMatches, Results};
use crate::files::listed_file;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

impl Results {
    /// Only read changed buffers. When a page boundary moves, a fresh walk
    /// supplies hits that were beyond the previous limit.
    pub fn refresh_with(
        &self,
        root: &Path,
        changed: &HashSet<PathBuf>,
        open: &dyn Fn(&Path) -> Option<String>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Self>, String> {
        let Some(query) = self.query() else {
            return Ok(Some(self.clone()));
        };
        let rescan = || Self::search_with(query.clone(), root, open, cancelled);
        if self.truncated() {
            return rescan();
        }
        let start = search_root(root, query.options.path.trim())?;
        let kept = self
            .files
            .iter()
            .filter(|file| !changed.contains(&file.path));
        let kept_count: usize = kept.clone().map(FileMatches::count).sum();
        let mut remaining = query.capacity() - kept_count;
        let mut fresh = Vec::new();
        for path in changed {
            if cancelled() {
                return Ok(None);
            }
            if !path.starts_with(&start) || !query.accepts_file(root, &start, path) {
                continue;
            }
            let Some(file) = listed_file(&start, &query.options.exclude, path) else {
                continue;
            };
            let Some(text) = read_text(&file, query.options.search_big_files, open) else {
                continue;
            };
            let Some((lines, more)) = query.scan_text(&text, &mut remaining, cancelled) else {
                return Ok(None);
            };
            if more {
                return rescan();
            }
            if !lines.is_empty() {
                fresh.push(FileMatches {
                    path: path.clone(),
                    lines,
                });
            }
        }
        fresh.sort_by(|a, b| a.path.cmp(&b.path));
        if fresh.iter().eq(self
            .files
            .iter()
            .filter(|file| changed.contains(&file.path)))
        {
            return Ok(Some(self.clone()));
        }
        fresh.extend(kept.cloned());
        fresh.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Some(Self {
            count: query.capacity() - remaining,
            files: fresh.into(),
            ..self.clone()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GrepOptions, GrepQuery};
    use std::collections::HashMap;
    use std::fs;

    #[test]
    fn an_edit_can_add_or_remove_matches_without_reading_the_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let src = root.join("src");
        fs::create_dir_all(src.join("inner")).unwrap();
        for path in [
            "a.rs",
            "b.rs",
            "c.rs",
            "test.txt",
            "skip.rs",
            "inner/hidden.rs",
        ] {
            fs::write(src.join(path), if path == "b.rs" { "" } else { "hit" }).unwrap();
        }
        fs::write(src.join("inner/.gitignore"), "hidden.rs\n").unwrap();
        fs::write(root.join("other.rs"), "hit").unwrap();
        let options = GrepOptions {
            context: 2,
            mask: "*.rs".into(),
            path: "src".into(),
            exclude: vec!["skip.rs".into()],
            ..Default::default()
        };
        let query = GrepQuery::new("hit", options).unwrap();
        let original = Results::search(query.clone(), root, &[]);
        assert_eq!(original.count(), 2);
        let edits = HashMap::from([
            (src.join("a.rs"), ""),
            (src.join("b.rs"), "one\nhit hit\ntwo"),
            (src.join("test.txt"), "hit"),
            (src.join("skip.rs"), "hit"),
            (src.join("inner/hidden.rs"), "hit"),
            (root.join("other.rs"), "hit"),
        ]);
        let changed = edits.keys().cloned().collect();
        let get = |path: &Path| {
            assert!(path == src.join("a.rs") || path == src.join("b.rs"));
            Some(edits[path].to_owned())
        };
        let next = original
            .refresh_with(root, &changed, &get, &|| false)
            .unwrap()
            .unwrap();
        let all = Results::search_with(
            query,
            root,
            &|p| edits.get(p).map(|s| s.to_string()),
            &|| false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(next.files(), all.files());
        assert_eq!(next.count(), 3);
        assert!(next.can_replace_all());
        assert!(next
            .refresh_with(root, &changed, &get, &|| true)
            .unwrap()
            .is_none());
    }

    #[test]
    fn editing_across_the_limit_refills_the_page_in_path_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = root.join("a");
        fs::write(&first, "hit").unwrap();
        fs::write(root.join("b"), "hit").unwrap();
        let options = GrepOptions {
            limit: 2,
            ..Default::default()
        };
        let query = GrepQuery::new("hit", options).unwrap();
        let mut page = Results::search(query.clone(), root, &[]);
        let changed = HashSet::from([first.clone()]);
        for text in ["hit hit hit", "hit", "", "hit hit"] {
            page = page
                .refresh_with(
                    root,
                    &changed,
                    &|path| (path == first).then(|| text.into()),
                    &|| false,
                )
                .unwrap()
                .unwrap();
            let exact = Results::search(query.clone(), root, &[(first.clone(), text.into())]);
            assert_eq!(page.files(), exact.files());
            assert_eq!(page.count(), exact.count());
            assert_eq!(page.truncated(), exact.truncated());
        }
        let later = HashSet::from([root.join("b")]);
        let complete = page
            .refresh_with(
                root,
                &later,
                &|p| Some(if p == first { "hit hit" } else { "" }.into()),
                &|| false,
            )
            .unwrap()
            .unwrap();
        assert_eq!(complete.files(), page.files());
        assert!(complete.can_replace_all());
    }
}
