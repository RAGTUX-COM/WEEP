use std::collections::HashMap;
use std::path::Path;

pub(crate) fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Keep only folders that tell namesakes apart, e.g. desktop/…/index.ts
/// and mobile/…/index.ts for two copies of the same source tree.
pub(crate) fn labels<'a>(
    root: &Path,
    paths: impl Iterator<Item = &'a Path>,
) -> HashMap<&'a Path, String> {
    let paths: Vec<_> = paths.map(|path| (path, relative(root, path))).collect();
    let mut counts = HashMap::new();
    for (_, path) in &paths {
        for suffix in suffixes(path) {
            *counts.entry(suffix).or_insert(0) += 1;
        }
    }
    paths
        .iter()
        .map(|(path, rel)| (*path, label(rel, &counts)))
        .collect()
}

fn suffixes(path: &str) -> impl Iterator<Item = &str> {
    path.rmatch_indices('/')
        .map(|(i, _)| &path[i + 1..])
        .chain(std::iter::once(path))
}

/// When the full directory won't fit in a file row, keep the parent
/// that distinguishes the file from others with the same name.
pub(super) fn folders(
    root: &Path,
    files: &[weep_search::FileMatches],
) -> Vec<Option<gpui::SharedString>> {
    let paths = files.iter().map(|f| f.path.as_path());
    let names = labels(root, paths.clone());
    paths
        .map(|path| {
            let (dir, _) = names[path].rsplit_once('/')?;
            Some(dir.strip_suffix("/…").unwrap_or(dir).to_owned().into())
        })
        .collect()
}

fn label(path: &str, counts: &HashMap<&str, usize>) -> String {
    let mut parts = Vec::new();
    let mut skipped = false;
    let mut previous = usize::MAX;
    for suffix in suffixes(path) {
        let count = counts[suffix];
        if count == previous {
            skipped = true;
            continue;
        }
        if skipped {
            parts.push("…");
            skipped = false;
        }
        parts.push(suffix.split('/').next().unwrap());
        if count == 1 {
            break;
        }
        previous = count;
    }
    parts.reverse();
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_folders_do_not_take_space_away_from_the_match() {
        let paths = [
            "app/src/desktop/lib/view/index.ts",
            "app/src/mobile/lib/view/index.ts",
            "app/src/mobile/app.ts",
            "app/кафе/index.ts",
            "app/index.ts",
        ]
        .map(Path::new);
        let result = labels(Path::new("app"), paths.into_iter());
        assert_eq!(
            paths.map(|p| result[p].as_str()),
            [
                "desktop/…/view/index.ts",
                "mobile/…/view/index.ts",
                "app.ts",
                "кафе/index.ts",
                "index.ts"
            ]
        );
    }

    #[test]
    fn narrow_headers_keep_the_different_folders() {
        let files = [
            "apps/desktop/src/stock/index.ts",
            "apps/mobile/src/stock/index.ts",
            "apps/mobile/src/stock/total.ts",
        ]
        .map(|path| weep_search::FileMatches {
            path: path.into(),
            lines: Vec::new(),
        });
        let dir = folders(Path::new("apps"), &files);
        assert_eq!(dir[0].as_deref(), Some("desktop"));
        assert_eq!(dir[1].as_deref(), Some("mobile"));
        assert!(dir[2].is_none());
    }

    #[test]
    fn the_nearest_distinct_parent_is_enough() {
        let paths = ["desktop/src/view/mod.rs", "mobile/src/view/mod.rs"].map(Path::new);
        let result = labels(Path::new(""), paths.into_iter());
        assert_eq!(result[paths[0]], "desktop/…/mod.rs");
        assert_eq!(result[paths[1]], "mobile/…/mod.rs");
    }
}
