//! What this machine already holds of a module, for the `go.mod` help (the
//! Go pack's rung 5), read from files alone: the versions in the module
//! cache (`<GOMODCACHE>/cache/download/<escaped path>/@v/`: its `list`, and
//! each `<version>.info` or `.mod` the `go` command wrote), and the
//! versions a `go.sum` (or a `go.work.sum`) names. Nothing runs, nothing
//! is written.

use crate::registry::{escape, sorted, GoSemver};
use std::path::{Path, PathBuf};

/// The folder of a module's downloads in the module cache.
pub fn download_dir(cache: &Path, path: &str) -> PathBuf {
    let mut dir = cache.join("cache").join("download");
    for part in escape(path).split('/') {
        dir.push(part);
    }
    dir.join("@v")
}

/// The versions of `path` in the module cache `cache`, ascending: the
/// `list` file's lines and the versions of its `.info` and `.mod` files.
pub fn cached_versions(cache: &Path, path: &str) -> Vec<GoSemver> {
    let dir = download_dir(cache, path);
    let mut found: Vec<String> = std::fs::read_to_string(dir.join("list"))
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(v) = name
            .strip_suffix(".info")
            .or_else(|| name.strip_suffix(".mod"))
        {
            // A file's name is the escaped version: capitals as `!x`.
            found.push(unescape(v));
        }
    }
    sorted(found)
}

/// A path or version in its escaped form back (`!x` is `X`).
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '!' => out.extend(chars.next().map(|n| n.to_ascii_uppercase())),
            c => out.push(c),
        }
    }
    out
}

/// The versions of `path` a `go.sum`'s text names (`<path> <version>[/go.mod]
/// h1:…` a line), each once, ascending.
pub fn sum_versions(text: &str, path: &str) -> Vec<GoSemver> {
    sorted(text.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == path).then_some(())?;
        let v = words.next()?;
        Some(v.strip_suffix("/go.mod").unwrap_or(v).to_string())
    }))
}

/// Whether a `go.sum`'s text holds `version` of `path` (its content's line
/// or its `go.mod`'s).
pub fn summed(text: &str, path: &str, version: &str) -> bool {
    text.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some(path)
            && words
                .next()
                .is_some_and(|v| v.strip_suffix("/go.mod").unwrap_or(v) == version)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_cache_and_go_sum_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        let v = download_dir(cache, "github.com/BurntSushi/toml");
        assert!(v.ends_with("cache/download/github.com/!burnt!sushi/toml/@v"));
        std::fs::create_dir_all(&v).unwrap();
        std::fs::write(v.join("list"), "v1.3.2\nv1.4.0\n").unwrap();
        std::fs::write(v.join("v1.2.0.info"), "{}").unwrap();
        std::fs::write(v.join("v1.4.0.mod"), "module x").unwrap();
        std::fs::write(v.join("v1.4.0.zip"), "").unwrap();
        let got: Vec<String> = cached_versions(cache, "github.com/BurntSushi/toml")
            .iter()
            .map(|v| v.to_string())
            .collect();
        assert_eq!(got, ["v1.2.0", "v1.3.2", "v1.4.0"]);
        assert!(cached_versions(cache, "example.com/none").is_empty());
        assert_eq!(unescape("github.com/!burnt!sushi"), "github.com/BurntSushi");

        let sum = "golang.org/x/text v0.21.0 h1:abc=\ngolang.org/x/text v0.21.0/go.mod h1:def=\ngolang.org/x/text v0.20.0/go.mod h1:x=\nexample.com/a v1.0.0 h1:y=\n";
        let got: Vec<String> = sum_versions(sum, "golang.org/x/text")
            .iter()
            .map(|v| v.to_string())
            .collect();
        assert_eq!(got, ["v0.20.0", "v0.21.0"]);
        assert!(summed(sum, "golang.org/x/text", "v0.20.0"));
        assert!(!summed(sum, "golang.org/x/text", "v0.19.0"));
        assert!(!summed(sum, "golang.org/x/tex", "v0.21.0"));
    }
}
