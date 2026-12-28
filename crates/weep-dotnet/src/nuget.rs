//! NuGet as files: its versions and their order, which package sources a
//! project restores from (its `NuGet.Config` chain), and what a restore
//! left on the disk (the project's `obj/project.assets.json`, the global
//! packages folder). Nothing here asks the network.

use crate::msbuild::elements;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A NuGet version: one to four numbers, then SemVer 2's prerelease
/// labels; build metadata is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    numbers: [u64; 4],
    pre: Vec<String>,
    text: String,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let core = text.split('+').next()?;
        let (numbers, pre) = match core.split_once('-') {
            Some((n, p)) => (n, Some(p)),
            None => (core, None),
        };
        let parts: Vec<&str> = numbers.split('.').collect();
        if parts.is_empty() || parts.len() > 4 {
            return None;
        }
        let mut out = [0u64; 4];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            out[i] = part.parse().ok()?;
        }
        let pre: Vec<String> = match pre {
            Some(p) => {
                let labels: Vec<String> = p.split('.').map(str::to_string).collect();
                let fine = labels.iter().all(|l| {
                    !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                });
                if !fine {
                    return None;
                }
                labels
            }
            None => Vec::new(),
        };
        Some(Version {
            numbers: out,
            pre,
            text: core.to_string(),
        })
    }

    pub fn is_release(&self) -> bool {
        self.pre.is_empty()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers.cmp(&other.numbers).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let by = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(a), Ok(b)) => a.cmp(&b),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()),
                        };
                        if by != Ordering::Equal {
                            return by;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The one version a written requirement names: `1.2.3` (NuGet's "at
/// least", which a restore resolves to that version where it exists) or
/// `[1.2.3]`. A range, a floating version (`1.*`) and a property
/// (`$(V)`) name none.
pub fn pinned(written: &str) -> Option<Version> {
    let written = written.trim();
    let inner = written
        .strip_prefix('[')
        .and_then(|w| w.strip_suffix(']'))
        .unwrap_or(written);
    Version::parse(inner)
}

/// `versions` parsed and in order, oldest first; what is no version left
/// out.
pub fn sorted<'a>(versions: impl IntoIterator<Item = &'a str>) -> Vec<Version> {
    let mut out: Vec<Version> = versions.into_iter().filter_map(Version::parse).collect();
    out.sort();
    out.dedup();
    out
}

/// The newest of `versions` to offer beside `written`: the newest
/// release, or the newest of all where `written` is itself a prerelease
/// (or there is no release).
pub fn newest(versions: &[Version], written: Option<&Version>) -> Option<Version> {
    let release = versions.iter().rev().find(|v| v.is_release());
    match (written, release) {
        (Some(w), _) if !w.is_release() => versions.last().cloned(),
        (_, Some(r)) => Some(r.clone()),
        (_, None) => versions.last().cloned(),
    }
}

/// Whether `id` is a package id as nuget.org takes them: letters,
/// digits, `.`, `_` and `-`, at most 100. Anything else (a property, a
/// half-typed tag) is never sent.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

// ---- package sources ---------------------------------------------------------------

/// Where a project's packages come from, as far as WEEP may ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feed {
    /// nuget.org alone.
    Public,
    /// Not nuget.org alone: why nothing is looked up.
    Refused(String),
}

/// Whether a source's address is nuget.org's.
fn is_public(address: &str) -> bool {
    let address = address.trim().to_ascii_lowercase();
    let rest = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))
        .unwrap_or("");
    let host = rest.split('/').next().unwrap_or("");
    matches!(host, "api.nuget.org" | "www.nuget.org" | "nuget.org")
}

/// The NuGet configuration files that speak for a project in `dir`,
/// nearest first: each `NuGet.Config` (any of NuGet's three spellings)
/// in the folder and above it, then the user's.
pub fn config_files(dir: &Path, user: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for folder in dir.ancestors() {
        for name in ["nuget.config", "NuGet.config", "NuGet.Config"] {
            let file = folder.join(name);
            if file.is_file() {
                out.push(file);
                break;
            }
        }
    }
    out.extend(user.filter(|f| f.is_file()).map(Path::to_path_buf));
    out
}

/// The user's own NuGet configuration file. `dotnet` takes
/// `DOTNET_CLI_HOME` for its home before `HOME` (`dotnet nuget config
/// paths` of SDK 10.0.404 names the file under it).
pub fn user_config() -> Option<PathBuf> {
    user_config_from(|name| std::env::var_os(name))
}

fn user_config_from(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty());
    if cfg!(windows) {
        return var("APPDATA").map(|d| PathBuf::from(d).join("NuGet").join("NuGet.Config"));
    }
    if let Some(home) = var("DOTNET_CLI_HOME").map(PathBuf::from) {
        return Some(home.join(".nuget").join("NuGet").join("NuGet.Config"));
    }
    let home = var("HOME").map(PathBuf::from)?;
    let classic = home.join(".nuget").join("NuGet").join("NuGet.Config");
    if classic.is_file() {
        return Some(classic);
    }
    Some(
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("NuGet")
            .join("NuGet.Config"),
    )
}

/// The feed of the configuration files' texts, nearest first: every
/// source they add (a `<clear />` ends the walk outward), less the
/// disabled ones. A source's address is never said, only its key: an
/// address may carry a secret.
pub fn feed_of(configs: &[String]) -> Feed {
    let mut sources: Vec<(String, String)> = Vec::new();
    let mut disabled: Vec<String> = Vec::new();
    let mut cleared = false;
    for text in configs {
        let all = elements(text);
        let mut clears = false;
        for e in &all {
            let Some(parent) = e.parent.map(|p| &all[p]) else {
                continue;
            };
            if parent.is("packageSources") && !cleared {
                if e.is("clear") {
                    clears = true;
                } else if e.is("add") {
                    let key = e
                        .attr("key")
                        .map(|a| a.value.text.clone())
                        .unwrap_or_default();
                    let value = e
                        .attr("value")
                        .map(|a| a.value.text.clone())
                        .unwrap_or_default();
                    if !sources.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)) {
                        sources.push((key, value));
                    }
                }
            } else if parent.is("disabledPackageSources") && e.is("add") {
                let on = e
                    .attr("value")
                    .is_some_and(|a| a.value.text.trim().eq_ignore_ascii_case("true"));
                if let (true, Some(key)) = (on, e.attr("key")) {
                    disabled.push(key.value.text.clone());
                }
            }
        }
        cleared |= clears;
    }
    // No file names a source: NuGet's default, nuget.org.
    if sources.is_empty() && !cleared {
        return Feed::Public;
    }
    sources.retain(|(key, _)| !disabled.iter().any(|d| d.eq_ignore_ascii_case(key)));
    if let Some((key, _)) = sources.iter().find(|(_, address)| !is_public(address)) {
        return Feed::Refused(format!("NuGet.Config names another package source ({key})"));
    }
    if sources.is_empty() {
        return Feed::Refused("nuget.org is not among NuGet.Config's package sources".into());
    }
    Feed::Public
}

/// The feed of a project in `dir`, read from the disk.
pub fn feed(dir: &Path, user: Option<&Path>) -> Feed {
    let texts: Vec<String> = config_files(dir, user)
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .collect();
    feed_of(&texts)
}

// ---- what a restore left -----------------------------------------------------------

/// The package versions a restore resolved for the project in `dir`: its
/// `obj/project.assets.json`'s libraries, by lower-case id.
pub fn resolved(dir: &Path) -> HashMap<String, String> {
    let Some(json) = std::fs::read_to_string(dir.join("obj").join("project.assets.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return HashMap::new();
    };
    json.get("libraries")
        .and_then(|l| l.as_object())
        .into_iter()
        .flatten()
        .filter(|(_, v)| v.get("type").and_then(|t| t.as_str()) == Some("package"))
        .filter_map(|(key, _)| {
            let (id, version) = key.split_once('/')?;
            Some((id.to_ascii_lowercase(), version.to_string()))
        })
        .collect()
}

/// The versions of `id` in the global packages folder `packages`: what
/// can be offered with no network.
pub fn cached_versions(packages: &Path, id: &str) -> Vec<String> {
    if !valid_id(id) {
        return Vec::new();
    }
    std::fs::read_dir(packages.join(id.to_ascii_lowercase()))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The ids in the global packages folder that start with `prefix`
/// (lower case, as the folder keeps them), at most `limit`.
pub fn cached_ids(packages: &Path, prefix: &str, limit: usize) -> Vec<String> {
    let prefix = prefix.to_ascii_lowercase();
    let mut out: Vec<String> = std::fs::read_dir(packages)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(&prefix) && valid_id(name))
        .collect();
    out.sort();
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nugets_version_order() {
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-Beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.0.1",
            "1.0.1",
            "1.9.0.1566",
            "2.0.0-alpha-build1611",
            "2",
            "2.0.1",
            "10.0.0",
        ];
        let parsed: Vec<Version> = order.iter().map(|v| Version::parse(v).unwrap()).collect();
        for pair in parsed.windows(2) {
            assert!(pair[0] < pair[1], "{} < {}", pair[0], pair[1]);
        }
        assert_eq!(Version::parse("1.0"), Version::parse("1.0").clone());
        assert_eq!(
            Version::parse("1.0")
                .unwrap()
                .cmp(&Version::parse("1.0.0.0").unwrap()),
            Ordering::Equal
        );
        assert_eq!(
            Version::parse("1.2.3+build.5").unwrap().to_string(),
            "1.2.3"
        );
        for bad in [
            "",
            "v1.0",
            "1.*",
            "1..2",
            "1.2.3.4.5",
            "$(V)",
            "1.0-",
            "[1.0,2.0)",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(pinned(" [2.9.3] ").unwrap().to_string(), "2.9.3");
        assert_eq!(pinned("2.9.3").unwrap().to_string(), "2.9.3");
        assert!(pinned("[1.0,2.0)").is_none() && pinned("1.*").is_none());

        let all = sorted(["2.0.0-rc.1", "1.0.0", "1.5.0", "junk", "1.5.0"]);
        let texts: Vec<String> = all.iter().map(|v| v.to_string()).collect();
        assert_eq!(texts, ["1.0.0", "1.5.0", "2.0.0-rc.1"]);
        assert_eq!(newest(&all, None).unwrap().to_string(), "1.5.0");
        let pre = Version::parse("1.6.0-beta").unwrap();
        assert_eq!(newest(&all, Some(&pre)).unwrap().to_string(), "2.0.0-rc.1");
        let only_pre = sorted(["0.1.0-a", "0.1.0-b"]);
        assert_eq!(newest(&only_pre, None).unwrap().to_string(), "0.1.0-b");
        assert!(valid_id("Newtonsoft.Json") && valid_id("a_b-c.1"));
        assert!(!valid_id("$(Name)") && !valid_id("") && !valid_id("a b") && !valid_id("a/b"));
    }

    #[test]
    fn a_projects_feed_from_its_configuration_files() {
        let feed =
            |texts: &[&str]| feed_of(&texts.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(feed(&[]), Feed::Public);
        assert_eq!(feed(&["<configuration></configuration>"]), Feed::Public);
        let org = r#"<configuration><packageSources>
            <add key="nuget.org" value="https://api.nuget.org/v3/index.json" protocolVersion="3" />
        </packageSources></configuration>"#;
        assert_eq!(feed(&[org]), Feed::Public);
        let other = r#"<configuration><packageSources>
            <add key="corp" value="https://user:secret@pkgs.example.test/v3/index.json" />
        </packageSources></configuration>"#;
        // Another source beside nuget.org's: nothing asked, its key said
        // and never its address.
        let refused = feed(&[other, org]);
        assert_eq!(
            refused,
            Feed::Refused("NuGet.Config names another package source (corp)".into())
        );
        // A local folder is another source too.
        let local = r#"<configuration><packageSources><add key="local" value="../packages" /></packageSources></configuration>"#;
        assert!(matches!(feed(&[local]), Feed::Refused(_)));
        // Cleared with nothing after: no nuget.org.
        let clear = r#"<configuration><packageSources><clear /></packageSources></configuration>"#;
        assert_eq!(
            feed(&[clear, other]),
            Feed::Refused("nuget.org is not among NuGet.Config's package sources".into())
        );
        // Cleared, then nuget.org alone: the outer file's source is gone.
        let clear_org = r#"<configuration><packageSources><clear />
            <add key="nuget.org" value="https://api.nuget.org/v3/index.json" /></packageSources></configuration>"#;
        assert_eq!(feed(&[clear_org, other]), Feed::Public);
        // The other source disabled: nuget.org alone again.
        let disable = r#"<configuration><disabledPackageSources><add key="CORP" value="true" /></disabledPackageSources></configuration>"#;
        assert_eq!(feed(&[disable, other, org]), Feed::Public);
        let disable_org = r#"<configuration><disabledPackageSources><add key="nuget.org" value="true" /></disabledPackageSources></configuration>"#;
        assert!(matches!(feed(&[disable_org, org]), Feed::Refused(_)));
    }

    #[test]
    fn the_configuration_files_of_a_folder_and_what_a_restore_left() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("a/b/obj")).unwrap();
        std::fs::write(root.join("a/nuget.config"), "<configuration />").unwrap();
        std::fs::write(root.join("user.config"), "<configuration />").unwrap();
        let files = config_files(&root.join("a/b"), Some(&root.join("user.config")));
        assert_eq!(files.first(), Some(&root.join("a/nuget.config")));
        assert_eq!(files.last(), Some(&root.join("user.config")));
        assert_eq!(feed(&root.join("a/b"), None), Feed::Public);

        std::fs::write(
            root.join("a/b/obj/project.assets.json"),
            r#"{"version": 3, "libraries": {
                "xunit/2.9.3": {"type": "package", "path": "xunit/2.9.3"},
                "Lib/1.0.0": {"type": "project", "path": "../Lib/Lib.csproj"}}}"#,
        )
        .unwrap();
        let resolved = resolved(&root.join("a/b"));
        assert_eq!(resolved.get("xunit").map(String::as_str), Some("2.9.3"));
        assert_eq!(resolved.len(), 1);
        assert!(super::resolved(&root.join("a")).is_empty());

        std::fs::create_dir_all(root.join("pk/xunit/2.9.3")).unwrap();
        std::fs::create_dir_all(root.join("pk/xunit/2.4.2")).unwrap();
        std::fs::create_dir_all(root.join("pk/xunit.core/2.9.3")).unwrap();
        let mut cached = cached_versions(&root.join("pk"), "XUnit");
        cached.sort();
        assert_eq!(cached, ["2.4.2", "2.9.3"]);
        assert_eq!(
            cached_ids(&root.join("pk"), "Xu", 10),
            ["xunit", "xunit.core"]
        );
        assert!(cached_versions(&root.join("pk"), "../etc").is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn the_user_config_follows_dotnets_own_home() {
        let at = |vars: &[(&str, &str)]| {
            user_config_from(|name| {
                vars.iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| std::ffi::OsString::from(v))
            })
        };
        let file = |home: &str| Some(PathBuf::from(home).join("NuGet/NuGet.Config"));
        assert_eq!(at(&[("HOME", "/no/such/h")]), file("/no/such/h/.config"));
        let both = [("HOME", "/no/such/h"), ("DOTNET_CLI_HOME", "/no/such/c")];
        assert_eq!(at(&both), file("/no/such/c/.nuget"));
        let empty = [("HOME", "/no/such/h"), ("DOTNET_CLI_HOME", "")];
        assert_eq!(at(&empty), file("/no/such/h/.config"));
        assert_eq!(at(&[]), None);
    }

    /// Windows: the user's file is `%APPDATA%\NuGet\NuGet.Config`, as
    /// `dotnet nuget config paths` names it.
    #[cfg(windows)]
    #[test]
    fn the_windows_user_config_is_under_appdata() {
        let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) else {
            return;
        };
        assert_eq!(
            user_config(),
            Some(PathBuf::from(appdata).join("NuGet").join("NuGet.Config"))
        );
    }
}
