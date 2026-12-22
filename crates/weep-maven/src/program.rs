//! Which program a JVM build tool's rows start, and what both build tools
//! share for it: a program on `PATH`, the home folder, WEEP's cache, a
//! wrapper's properties.
//!
//! **The wrapper first** (decision 6, `docs/java.md`): the project's own
//! `mvnw` or `gradlew` is the program when its distribution is already
//! downloaded; else the build tool found on this machine (Maven: Fleet's
//! `maven.home`, then `mvn` on `PATH`; Gradle: `gradle` on `PATH`); else
//! the wrapper all the same, which downloads its distribution on the
//! user's click (decision 10: what a click starts runs as the user's own
//! shell would). **Trusting a wrapper**: it is a script of the project's
//! and runs what its `distributionUrl` names; a URL whose host is not the
//! build tool's own (Maven Central, `services.gradle.org`) is said in the
//! tree's notes before anything is clicked, and a wrapper is never started
//! by WEEP itself (nothing here runs; a row is what the user starts).

use std::path::{Path, PathBuf};

/// The program `name` (`mvn`, `gradle`) on `PATH`, the platform's
/// extensions tried on Windows.
pub fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &[".cmd", ".bat", ".exe", ""]
    } else {
        &[""]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| exts.iter().map(move |e| dir.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
}

/// The user's home folder (`HOME`, else `USERPROFILE`), as the wrappers'
/// scripts find it. WEEP never moves it: a JVM's own `user.home` is the
/// account's, which the wrappers' shell scripts do not read.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// WEEP's cache folder: `weep` under `%LOCALAPPDATA%` on Windows,
/// `~/Library/Caches` on macOS, else `$XDG_CACHE_HOME` or `~/.cache`
/// (as the app's manifest help finds it).
pub fn cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(home_dir)?
    } else if cfg!(target_os = "macos") {
        home_dir()?.join("Library").join("Caches")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home_dir().map(|h| h.join(".cache")))?
    };
    Some(base.join("weep"))
}

/// A Java `.properties` file's value of `key` (`distributionUrl`), its
/// escapes (`https\://`) read.
pub fn property(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let line = line.trim_start();
        if line.starts_with(['#', '!']) {
            return None;
        }
        let at = line.find(['=', ':'])?;
        let (k, v) = (line[..at].trim(), line[at + 1..].trim());
        (k == key).then(|| {
            v.replace("\\:", ":")
                .replace("\\=", "=")
                .replace("\\\\", "\\")
        })
    })
}

/// A URL's host (`services.gradle.org`).
pub fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    Some(host.split(':').next().unwrap_or(host)).filter(|h| !h.is_empty())
}

/// The file name a distribution URL ends in, without `.zip`
/// (`apache-maven-3.9.9-bin`, `gradle-8.14.4-bin`).
pub fn distribution_name(url: &str) -> Option<String> {
    let last = url.trim_end_matches('/').rsplit('/').next()?;
    let name = last.strip_suffix(".zip").unwrap_or(last);
    (!name.is_empty()).then(|| name.to_string())
}

/// A program file in `dir` or a folder one or two below it (a wrapper's
/// downloaded distribution: `<hash>/bin/mvn`, `<hash>/gradle-8.14.4/bin/
/// gradle`). The first by name where several are.
pub fn installed_below(dir: &Path, program: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut found = Vec::new();
    for hash in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
        let direct = hash.join("bin").join(program);
        if direct.is_file() {
            found.push(direct);
            continue;
        }
        for inner in std::fs::read_dir(&hash).into_iter().flatten().flatten() {
            let p = inner.path().join("bin").join(program);
            if p.is_file() {
                found.push(p);
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrappers_properties_read() {
        let text = "#Gradle\ndistributionBase=GRADLE_USER_HOME\ndistributionUrl=https\\://services.gradle.org/distributions/gradle-8.14.4-bin.zip\n";
        let url = property(text, "distributionUrl").unwrap();
        assert_eq!(
            url,
            "https://services.gradle.org/distributions/gradle-8.14.4-bin.zip"
        );
        assert_eq!(host(&url), Some("services.gradle.org"));
        assert_eq!(
            distribution_name(&url).as_deref(),
            Some("gradle-8.14.4-bin")
        );
        assert_eq!(
            host("https://user@nexus.corp.example:8443/x"),
            Some("nexus.corp.example")
        );
        assert!(property("# distributionUrl=x", "distributionUrl").is_none());
    }

    #[test]
    fn a_downloaded_distribution_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let dists = dir.path().join("gradle-8.14.4-bin");
        assert!(installed_below(&dists, "gradle").is_none());
        let bin = dists.join("abc123").join("gradle-8.14.4").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("gradle"), "").unwrap();
        assert_eq!(installed_below(&dists, "gradle"), Some(bin.join("gradle")));
        let m = dir.path().join("apache-maven-3.9.9").join("h1").join("bin");
        std::fs::create_dir_all(&m).unwrap();
        std::fs::write(m.join("mvn"), "").unwrap();
        assert_eq!(
            installed_below(&dir.path().join("apache-maven-3.9.9"), "mvn"),
            Some(m.join("mvn"))
        );
    }
}
