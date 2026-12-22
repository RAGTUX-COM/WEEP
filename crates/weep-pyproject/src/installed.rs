//! The version a project has of a requirement: installed in the
//! workspace's chosen environment, else locked.
//!
//! - **Installed**: the `*.dist-info` (and older `*.egg-info`) folders in
//!   the interpreter's `site-packages`, as far as its files say
//!   (`weep_toolchain::python::site_packages`: the environment's own, and
//!   the base's where `pyvenv.cfg` includes them). The folder's name gives
//!   the name and version (the wheel spec's escaping: `_` for any run of
//!   separators in the name); nothing is run. The interpreter is the one
//!   chosen for the workspace (`weep_toolchain::python::interpreter`).
//! - **Locked**: the nearest of `uv.lock`, `pylock.toml` (PEP 751),
//!   `poetry.lock` and `pdm.lock` beside the manifest or in a folder above
//!   it up to the workspace's root, never above. All four list a table
//!   per package (`[[package]]`, PEP 751's `[[packages]]`) with its `name`
//!   and `version`; a name locked at several versions (uv's forks by
//!   marker) answers the one the requirement admits.

use crate::spec::{normalize, Specifiers, Version};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use weep_crates::toml::{self, Item, Value};

/// Where the version in use was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Installed,
    /// The lock file's name.
    Lock(String),
}

/// The name and version a `*.dist-info` or `*.egg-info` folder is named
/// by, the name PEP 503's way.
pub fn dist_info(folder: &str) -> Option<(String, String)> {
    let stem = folder
        .strip_suffix(".dist-info")
        .or_else(|| folder.strip_suffix(".egg-info"))?;
    let mut parts = stem.splitn(3, '-');
    let name = parts.next()?;
    let version = parts.next()?;
    // An egg's name may carry `-py3.12` after the version.
    Version::parse(version)?;
    Some((normalize(name), version.to_string()))
}

/// The distributions installed in these folders, by PEP 503 name; the
/// first folder that has one wins (a virtual environment's own before
/// its base's).
pub fn installed_in(dirs: &[PathBuf]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if let Some((key, version)) = dist_info(&name.to_string_lossy()) {
                out.entry(key).or_insert(version);
            }
        }
    }
    out
}

/// What the interpreter `python` has installed.
pub fn environment(python: &Path) -> HashMap<String, String> {
    installed_in(&weep_toolchain::python::site_packages(python))
}

/// The lock files read, nearest first in each folder.
pub const LOCK_FILES: [&str; 4] = ["uv.lock", "pylock.toml", "poetry.lock", "pdm.lock"];

/// A lock file's versions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    /// The file's name.
    pub file: String,
    /// Each package's versions, by PEP 503 name.
    pub versions: HashMap<String, Vec<String>>,
}

impl Lock {
    /// Reads any of [`LOCK_FILES`].
    pub fn parse(file: &str, text: &str) -> Lock {
        let mut out = Lock {
            file: file.to_string(),
            versions: HashMap::new(),
        };
        let mut in_package = false;
        let mut name: Option<String> = None;
        let mut version: Option<String> = None;
        let mut flush = |name: &mut Option<String>, version: &mut Option<String>| {
            if let (Some(n), Some(v)) = (name.take(), version.take()) {
                out.versions.entry(normalize(&n)).or_default().push(v);
            }
        };
        for item in toml::parse(text) {
            match item {
                Item::Header { key, array, .. } => {
                    let path = key.names();
                    let package = array && (path == ["package"] || path == ["packages"]);
                    if package {
                        flush(&mut name, &mut version);
                    }
                    in_package = package;
                }
                Item::Pair(pair) if in_package => {
                    let value = pair
                        .value
                        .as_ref()
                        .and_then(Value::as_str)
                        .map(|s| s.value.clone());
                    match pair.key.names().as_slice() {
                        [k] if k == "name" => name = value,
                        [k] if k == "version" => version = value,
                        _ => {}
                    }
                }
                Item::Pair(_) => {}
            }
        }
        flush(&mut name, &mut version);
        out
    }

    /// The version locked for `key` (PEP 503's name): the one `specs`
    /// admit where several are, else the first.
    pub fn resolved(&self, key: &str, specs: Option<&Specifiers>) -> Option<&str> {
        let versions = self.versions.get(key)?;
        versions
            .iter()
            .find(|v| specs.is_some_and(|s| Version::parse(v).is_some_and(|v| s.contains(&v))))
            .or(versions.first())
            .map(String::as_str)
    }
}

/// The lock that covers a manifest in `dir`, looked for up to `top` (the
/// workspace's root) and never above it.
pub fn lock_for(dir: &Path, top: &Path) -> Option<Lock> {
    for folder in dir.ancestors() {
        for file in LOCK_FILES {
            if let Ok(text) = std::fs::read_to_string(folder.join(file)) {
                return Some(Lock::parse(file, &text));
            }
        }
        if folder == top || !folder.starts_with(top) {
            break;
        }
    }
    None
}

/// The interpreter's version as its files say, for markers: `pyvenv.cfg`'s
/// `version` or `version_info` (an environment's, the full version), else
/// the `lib/pythonX.Y` folder of its `site-packages` (`X.Y`). Nothing is
/// run.
pub fn interpreter_version(interpreter: &Path) -> crate::spec::MarkerEnv {
    let mut env = crate::spec::MarkerEnv::default();
    let prefix = interpreter.parent().and_then(|bin| {
        let name = bin.file_name()?.to_string_lossy().to_ascii_lowercase();
        if name == "bin" || name == "scripts" {
            bin.parent().map(Path::to_path_buf)
        } else {
            Some(bin.to_path_buf())
        }
    });
    let cfg = prefix.and_then(|p| std::fs::read_to_string(p.join("pyvenv.cfg")).ok());
    let full = cfg.as_deref().and_then(|cfg| {
        cfg.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            matches!(key.trim(), "version" | "version_info").then(|| value.trim().to_string())
        })
    });
    if let Some(full) = full.filter(|v| Version::parse(v).is_some()) {
        let short: Vec<&str> = full.split('.').take(2).collect();
        env.python_version = Some(short.join("."));
        env.python_full_version = Some(full);
        return env;
    }
    env.python_version = weep_toolchain::python::site_packages(interpreter)
        .iter()
        .filter(|d| d.is_dir())
        .find_map(|d| {
            let lib = d.parent()?.file_name()?.to_string_lossy().into_owned();
            let v = lib.strip_prefix("python")?;
            let v = v.trim_end_matches('t');
            (v.split('.').count() == 2 && Version::parse(v).is_some()).then(|| v.to_string())
        });
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dist_info_folders_name_their_distribution() {
        assert_eq!(
            dist_info("typing_extensions-4.12.2.dist-info"),
            Some(("typing-extensions".into(), "4.12.2".into()))
        );
        assert_eq!(
            dist_info("Flask-3.0.3.dist-info"),
            Some(("flask".into(), "3.0.3".into()))
        );
        assert_eq!(
            dist_info("six-1.16.0-py3.12.egg-info"),
            Some(("six".into(), "1.16.0".into()))
        );
        assert_eq!(dist_info("requests"), None);
        assert_eq!(dist_info("x-notaversion.dist-info"), None);
    }

    #[test]
    fn the_environment_first_then_its_base() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("own");
        let base = dir.path().join("base");
        for (folder, name) in [
            (&own, "requests-2.32.3.dist-info"),
            (&base, "requests-2.0.0.dist-info"),
            (&base, "Six-1.16.0.dist-info"),
            (&own, "__pycache__"),
        ] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
        }
        let found = installed_in(&[own, base]);
        assert_eq!(found.get("requests").map(String::as_str), Some("2.32.3"));
        assert_eq!(found.get("six").map(String::as_str), Some("1.16.0"));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn an_interpreters_site_packages_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let venv = dir.path().join(".venv");
        let site = venv.join("lib/python3.13/site-packages");
        std::fs::create_dir_all(site.join("rich-13.9.4.dist-info")).unwrap();
        std::fs::create_dir_all(venv.join("bin")).unwrap();
        std::fs::write(venv.join("bin/python"), "").unwrap();
        std::fs::write(
            venv.join("pyvenv.cfg"),
            "include-system-site-packages = false\n",
        )
        .unwrap();
        let found = environment(&venv.join("bin/python"));
        assert_eq!(found.get("rich").map(String::as_str), Some("13.9.4"));
    }

    const UV_LOCK: &str = r#"version = 1
requires-python = ">=3.12"

[[package]]
name = "numpy"
version = "1.26.4"
source = { registry = "https://pypi.org/simple" }
resolution-markers = ["python_full_version < '3.13'"]

[[package]]
name = "numpy"
version = "2.1.3"
source = { registry = "https://pypi.org/simple" }

[package.metadata]
requires-dist = [{ name = "other", specifier = ">=1" }]

[[package]]
name = "Typing_Extensions"
version = "4.12.2"
wheels = [
    { url = "https://files/x.whl", hash = "sha256:00" },
]
"#;

    #[test]
    fn lock_files_list_each_packages_versions() {
        let lock = Lock::parse("uv.lock", UV_LOCK);
        assert_eq!(lock.versions.len(), 2);
        assert_eq!(lock.resolved("typing-extensions", None), Some("4.12.2"));
        assert_eq!(lock.resolved("numpy", None), Some("1.26.4"));
        let two = Specifiers::parse(">=2").unwrap();
        assert_eq!(lock.resolved("numpy", Some(&two)), Some("2.1.3"));
        assert_eq!(lock.resolved("other", None), None);
        let pylock = Lock::parse(
            "pylock.toml",
            "lock-version = \"1.0\"\n[[packages]]\nname = \"attrs\"\nversion = \"25.1.0\"\n",
        );
        assert_eq!(pylock.resolved("attrs", None), Some("25.1.0"));
    }

    #[test]
    fn the_nearest_lock_up_to_the_root_and_no_further() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        let member = root.join("packages/a");
        std::fs::create_dir_all(&member).unwrap();
        std::fs::write(dir.path().join("uv.lock"), UV_LOCK).unwrap();
        assert_eq!(lock_for(&member, &root), None);
        std::fs::write(
            root.join("poetry.lock"),
            "[[package]]\nname = \"a\"\nversion = \"1\"\n",
        )
        .unwrap();
        assert_eq!(lock_for(&member, &root).unwrap().file, "poetry.lock");
        std::fs::write(member.join("uv.lock"), UV_LOCK).unwrap();
        assert_eq!(lock_for(&member, &root).unwrap().file, "uv.lock");
    }
}
