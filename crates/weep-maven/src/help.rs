//! Help in `pom.xml` (`weep_crates::Helper`, the manifest help's seam),
//! found by the build tool's name `maven` that Java's and Kotlin's rows
//! give; and the part both JVM helps share ([`survey_declared`],
//! [`version_items`]), which Gradle's (`weep-gradle`'s `help`) uses for its
//! build scripts and version catalogs.
//!
//! **How it attaches** (`pom.xml` has no language row, decision 11): a
//! manifest is found by its file name among the build tools' manifests of
//! the rows (`weep_lang::of_manifest`), not by a row of its own; Java's and
//! Kotlin's rows name `pom.xml` as Maven's, so the file gets this help
//! while a Java or Kotlin file is in the workspace (`manifest_alone` is
//! false), as plain text otherwise.
//!
//! **Without the network** (the default): what Central said comes from
//! WEEP's cache of earlier lookups alone ([`crate::central`]). **With
//! `weep.maven.registryLookups` on**, Maven Central is asked for each
//! coordinate the rules let through; where they do not, the hint says why.
//!
//! - **Hint**, after a version: `latest: x` where Central has a newer
//!   release; with lookups on, why a coordinate was not looked up.
//! - **Findings**: a newer version, with the fix that writes it (into the
//!   `<properties>` entry where the version is a `${property}` of the
//!   file); an artifact Central does not have (unless Google's repository
//!   is named too).
//! - **Completion**: in a `<version>` of a dependency, a plugin, an
//!   extension or the parent, and in a property's value that a version
//!   names, Central's versions that go on from what is typed, newest
//!   first, pre-releases only once a `-` or a letter is typed.

use crate::central::{self, Central, Lookup, MavenVersion, Repositories};
use crate::pom::{Coordinate, Place, Pom, Word};
use crate::xml;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_crates::complete::Item;
use weep_crates::survey::{Annotation, Finding, Severity, Survey};
use weep_crates::{Completion, Edit, Help, Helper, Network, Plan};

/// The help of the build tool `maven` (its manifest `pom.xml`).
pub const HELP: Help = Help {
    build_tool: std::borrow::Cow::Borrowed("maven"),
    lock_file: "",
    cache: central::CACHE,
    lookups_key: central::LOOKUPS_KEY,
    triggers: &['>', '.', '-'],
    opener: weep_crates::Opener::Native(open),
};

fn open(cache: &Path) -> Arc<dyn Helper> {
    Arc::new(PomHelp::new(central::shared(cache)))
}

/// A coordinate as a file declares it, for [`survey_declared`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub group: String,
    pub artifact: String,
    /// The version as written where the coordinate is (`${x}`, `1.0`).
    pub written: Word,
    /// The version itself and the chars a fix writes (a property's or a
    /// catalog's `[versions]` entry, else `written`'s).
    pub version: Word,
}

/// The hints and findings of a file's coordinates.
pub fn survey_declared(
    declared: &[Declared],
    repos: &Repositories,
    network: Network,
    mut lookup: impl FnMut(&Declared) -> Lookup,
) -> Survey {
    let mut out = Survey::default();
    let warn = |range: Range<usize>, message: String| Finding {
        range,
        message,
        severity: Severity::Warning,
        fix: None,
    };
    for d in declared {
        let coordinate = format!("{}:{}", d.group, d.artifact);
        let mut label = Vec::new();
        match lookup(d) {
            Lookup::Info(a) => {
                let Some(current) = MavenVersion::parse(&d.version.text) else {
                    continue;
                };
                if let Some(newest) = a.newest().filter(|n| *n > current) {
                    label.push(format!("latest: {newest}"));
                    let mut f = warn(
                        d.written.range.clone(),
                        format!("A newer version of `{coordinate}` is available: {newest}"),
                    );
                    f.fix = Some((
                        format!("Update version to {newest}"),
                        Edit {
                            range: d.version.range.clone(),
                            text: newest.to_string(),
                        },
                    ));
                    out.findings.push(f);
                }
            }
            Lookup::Missing if !repos.google => out.findings.push(warn(
                d.written.range.clone(),
                format!("No artifact `{coordinate}` on Maven Central"),
            )),
            Lookup::Missing | Lookup::Unknown => {}
            Lookup::Refused(why) => {
                if network == Network::On {
                    label.push(format!("not looked up: {why}"));
                }
            }
        }
        if !label.is_empty() {
            out.hints.push(Annotation {
                offset: d.written.range.end,
                label: label.join(", "),
            });
        }
    }
    out.findings.sort_by_key(|f| (f.range.start, f.range.end));
    out.findings
        .dedup_by(|a, b| a.range == b.range && a.message == b.message);
    out
}

/// Completion items of an artifact's versions that go on from `typed`,
/// newest first, pre-releases only once a `-` or a letter is typed, no
/// SNAPSHOT; the newest release marked.
pub fn version_items(lookup: Lookup, typed: &str, replace: Range<usize>) -> Vec<Item> {
    let Lookup::Info(a) = lookup else {
        return Vec::new();
    };
    let pre = typed.contains(|c: char| c == '-' || c.is_ascii_alphabetic());
    let newest = a.newest().map(|v| v.to_string());
    a.sorted()
        .into_iter()
        .rev()
        .filter(|v| !v.is_snapshot() && (pre || v.is_release()))
        .map(|v| v.to_string())
        .filter(|v| v.starts_with(typed))
        .take(60)
        .map(|v| Item {
            label: v.clone(),
            insert: v.clone(),
            detail: (Some(&v) == newest.as_ref()).then(|| "latest".to_string()),
            replace: replace.clone(),
            then_versions: false,
        })
        .collect()
}

/// `pom.xml` help over Maven Central.
pub struct PomHelp {
    central: Central,
    /// Maven's user settings (`~/.m2/settings.xml`), read for its mirrors
    /// and repositories; `None` to read none (tests).
    settings: Option<PathBuf>,
}

impl PomHelp {
    pub fn new(central: Central) -> PomHelp {
        let settings = std::env::var_os("MAVEN_USER_HOME")
            .map(PathBuf::from)
            .or_else(|| crate::program::home_dir().map(|h| h.join(".m2")))
            .map(|m2| m2.join("settings.xml"));
        PomHelp { central, settings }
    }

    /// One that reads no user settings.
    pub fn with_central(central: Central) -> PomHelp {
        PomHelp {
            central,
            settings: None,
        }
    }

    fn repositories(&self, pom: &Pom, manifest: Option<&Path>, root: &Path) -> Repositories {
        let mut repos = Repositories::default();
        let mut add = |pom: &Pom| {
            for r in &pom.repositories {
                repos.add_url(&r.id, &r.url);
            }
        };
        add(pom);
        // The parents within the workspace (`relativePath`, `../pom.xml`).
        let mut at = manifest.map(Path::to_path_buf);
        let mut parent_path = pom.parent.as_ref().map(|_| pom.parent_path.clone());
        for _ in 0..8 {
            let (Some(file), Some(rel)) = (&at, &parent_path) else {
                break;
            };
            let rel = rel.clone().unwrap_or_else(|| "../pom.xml".into());
            if rel.is_empty() {
                break;
            }
            let mut next = file.parent().unwrap_or(Path::new("")).join(&rel);
            if next.is_dir() {
                next = next.join("pom.xml");
            }
            let Ok(next) = std::fs::canonicalize(&next) else {
                break;
            };
            if !next.starts_with(root) {
                break;
            }
            let Ok(text) = std::fs::read_to_string(&next) else {
                break;
            };
            let p = Pom::parse(&text);
            add(&p);
            parent_path = p.parent.as_ref().map(|_| p.parent_path.clone());
            at = Some(next);
        }
        if let Some(why) = self
            .settings
            .as_ref()
            .and_then(|s| std::fs::read_to_string(s).ok())
            .and_then(|t| crate::pom::settings_elsewhere(&t))
        {
            repos.add_reason(why);
        }
        repos
    }

    fn survey_in(
        &self,
        manifest: Option<&Path>,
        root: &Path,
        text: &str,
        network: Network,
    ) -> Survey {
        let pom = Pom::parse(text);
        let repos = self.repositories(&pom, manifest, root);
        let declared = declared(&pom);
        survey_declared(&declared, &repos, network, |d| {
            self.central.lookup(
                &d.group,
                &d.artifact,
                Some(&d.version.text),
                &repos,
                network,
            )
        })
    }

    fn complete_in(&self, text: &str, caret: usize, network: Network) -> Completion {
        let Some(ctx) = context(text, caret) else {
            return Completion::default();
        };
        let pom = Pom::parse(text);
        let repos = self.repositories(&pom, None, Path::new("/"));
        let lookup = self
            .central
            .lookup(&ctx.group, &ctx.artifact, None, &repos, network);
        Completion {
            typed: String::new(),
            items: version_items(lookup, &ctx.typed, ctx.replace),
        }
    }
}

/// The file's coordinates with a version, a `${property}` of its own
/// followed to its value.
pub fn declared(pom: &Pom) -> Vec<Declared> {
    pom.coordinates
        .iter()
        .filter_map(|c| {
            let written = c.version.clone()?;
            let version = match Pom::reference(&written.text) {
                Some(name) => pom.property(name)?.clone(),
                None => written.clone(),
            };
            let group = group_of(c)?;
            Some(Declared {
                group,
                artifact: c.artifact.text.clone(),
                written,
                version,
            })
        })
        .collect()
}

fn group_of(c: &Coordinate) -> Option<String> {
    match (&c.group, c.place) {
        (Some(g), _) => Some(g.text.clone()),
        (None, Place::Plugin | Place::ManagedPlugin) => Some("org.apache.maven.plugins".into()),
        (None, _) => None,
    }
}

/// Where the caret is in a version: the coordinate, what is typed, the
/// chars an item replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionContext {
    pub group: String,
    pub artifact: String,
    pub typed: String,
    pub replace: Range<usize>,
}

/// The version the caret at `caret` (a char offset) is in: a `<version>`
/// of a dependency, plugin, extension or parent, or a property's value a
/// version of the file names.
pub fn context(text: &str, caret: usize) -> Option<VersionContext> {
    let root = xml::root(text)?;
    let path = root.path_to(caret);
    let here = *path.last()?;
    // Inside the element's text, not its tags.
    let start_tag_end = here.text_range.start.min(here.range.end);
    let inside = (here.text_range.start <= caret && caret <= here.text_range.end)
        || (here.text_range.is_empty() && caret == start_tag_end);
    if !inside {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let typed: String = chars[here.text_range.start..caret.min(chars.len())]
        .iter()
        .collect();
    let replace = here.text_range.clone();
    if here.name == "version" {
        let owner = path.get(path.len().checked_sub(2)?)?;
        let place = match owner.name.as_str() {
            "dependency" => Place::Dependency,
            "plugin" => Place::Plugin,
            "extension" => Place::Extension,
            "parent" => Place::Parent,
            _ => return None,
        };
        let group = owner
            .child_text("groupId")
            .map(str::to_string)
            .or_else(|| (place == Place::Plugin).then(|| "org.apache.maven.plugins".into()))?;
        let artifact = owner.child_text("artifactId")?.to_string();
        return Some(VersionContext {
            group,
            artifact,
            typed,
            replace,
        });
    }
    // A property's value: the first coordinate whose version names it.
    let parent = path.get(path.len().checked_sub(2)?)?;
    if parent.name != "properties" {
        return None;
    }
    let pom = Pom::parse(text);
    let c = pom.coordinates.iter().find(|c| {
        c.version.as_ref().and_then(|v| Pom::reference(&v.text)) == Some(here.name.as_str())
    })?;
    Some(VersionContext {
        group: group_of(c)?,
        artifact: c.artifact.text.clone(),
        typed,
        replace,
    })
}

impl Helper for PomHelp {
    fn survey(&self, text: &str, _lock: Option<&str>, network: Network) -> Survey {
        self.survey_in(None, Path::new("/"), text, network)
    }

    fn survey_at(
        &self,
        manifest: &Path,
        root: &Path,
        text: &str,
        _lock: Option<&str>,
        network: Network,
    ) -> Survey {
        self.survey_in(Some(manifest), root, text, network)
    }

    fn plan(&self, text: &str, caret: usize) -> Option<Plan> {
        context(text, caret).map(|_| Plan {
            incomplete: false,
            searches: false,
        })
    }

    fn complete(&self, text: &str, caret: usize, network: Network, _search: bool) -> Completion {
        self.complete_in(text, caret, network)
    }
}

#[cfg(test)]
mod tests;
