//! Paths a pack names, kept inside the folders it may reach. Symbolic
//! links and `..` are resolved by the file system before the check, so a
//! link under a root that points out of it is refused like `../x`.

use std::path::{Component, Path, PathBuf};

/// `path` resolved, if it lies under one of `roots` once both are resolved.
/// The path must exist. A relative path is taken from the first root.
pub fn confine(path: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    if path.contains('\0') {
        return Err("a path cannot hold a NUL".into());
    }
    let first = roots.first().ok_or("the workspace has no roots")?;
    let asked = Path::new(path);
    let joined = if asked.is_absolute() {
        asked.to_path_buf()
    } else {
        first.join(asked)
    };
    let real = joined.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    for root in roots {
        if let Ok(root) = root.canonicalize() {
            if real.starts_with(&root) {
                return Ok(real);
            }
        }
    }
    Err(format!("{path} is outside the workspace"))
}

/// A name inside `folder` (the pack's data folder): plain parts only, no
/// root, no `..`. When the file exists it is resolved and must still lie in
/// the folder; when it does not, its nearest existing folder must.
pub fn inside(name: &str, folder: &Path) -> Result<PathBuf, String> {
    let rel = Path::new(name);
    if name.is_empty()
        || name.contains('\0')
        || rel.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!(
            "{name:?} is not a plain name inside the data folder"
        ));
    }
    let joined = folder.join(rel);
    let Ok(base) = folder.canonicalize() else {
        // No folder yet: nothing in it can be a link.
        return Ok(joined);
    };
    let mut probe = joined.clone();
    loop {
        if let Ok(real) = probe.canonicalize() {
            if !real.starts_with(&base) {
                return Err(format!("{name} leaves the data folder"));
            }
            return Ok(if probe == joined { real } else { joined });
        }
        if !probe.pop() {
            return Ok(joined);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_stays_under_the_roots() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.txt"), "a").unwrap();
        std::fs::write(dir.path().join("secret"), "s").unwrap();
        let roots = vec![root.clone()];
        let real = root.canonicalize().unwrap();
        assert_eq!(
            confine("src/a.txt", &roots).unwrap(),
            real.join("src/a.txt")
        );
        assert_eq!(
            confine(root.join("src/../src/a.txt").to_str().unwrap(), &roots).unwrap(),
            real.join("src/a.txt")
        );
        assert!(confine("../secret", &roots)
            .unwrap_err()
            .contains("outside"));
        assert!(confine(dir.path().join("secret").to_str().unwrap(), &roots).is_err());
        assert!(confine("src/a.txt", &[]).is_err());
        assert!(confine("missing", &roots).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_roots_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(dir.path().join("secret"), "s").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret"), root.join("link")).unwrap();
        std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
        let roots = vec![root.clone()];
        assert!(confine("link", &roots).unwrap_err().contains("outside"));
        assert!(confine("up/secret", &roots)
            .unwrap_err()
            .contains("outside"));
        // A link inside the roots is followed.
        std::fs::write(root.join("real"), "r").unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("alias")).unwrap();
        assert!(confine("alias", &roots).is_ok());
    }

    #[test]
    fn a_data_name_is_plain() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        for bad in ["", "../x", "/etc/passwd", "a/../../x", "./a"] {
            assert!(inside(bad, &data).is_err(), "{bad}");
        }
        // No folder yet.
        assert_eq!(inside("a/b.json", &data).unwrap(), data.join("a/b.json"));
        std::fs::create_dir_all(&data).unwrap();
        assert!(inside("new.json", &data).is_ok());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path(), data.join("out")).unwrap();
            assert!(inside("out/x", &data).unwrap_err().contains("leaves"));
        }
    }
}
