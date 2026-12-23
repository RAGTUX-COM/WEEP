//! Help in Gradle's build scripts and version catalogs
//! (`weep_crates::Helper`), found by the build tool's name `gradle`;
//! Maven Central's versions through `weep-maven`'s client and rules, behind
//! the one key both build tools share, `weep.maven.registryLookups`
//! (decision 8, `docs/java.md`).
//!
//! What is read, as text (nothing evaluated): a build script's dependency
//! notations (`'g:a:v'`, `group: 'g', name: 'a', version: 'v'` and
//! Kotlin's named arguments), a catalog's `[libraries]` with their own
//! versions or their `[versions]` entries. A version made by code
//! (`"g:a:$v"`), a dynamic one (`1.+`) or a rich one (`strictly`) is passed
//! over. The repositories that stop the lookups are those the file, the
//! build's settings script and its root build script name (but
//! `pluginManagement`'s).
//!
//! Hints, findings, fixes and completion as `pom.xml`'s
//! ([`weep_maven::help`]); a library whose version is a `[versions]`
//! entry gets its hint where it names the entry, and its fix writes the
//! entry.

use crate::catalog::{self, Catalog};
use crate::lex::{self, Kind};
use crate::project::{build_root, BUILDS, SETTINGS};
use crate::script;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use weep_crates::survey::Survey;
use weep_crates::{Completion, Help, Helper, Network, Plan};
use weep_maven::central::{self, Central, Repositories};
use weep_maven::help::{survey_declared, version_items, Declared};
use weep_maven::pom::Word;

/// The help of the build tool `gradle` (its manifests: the build and
/// settings scripts, `libs.versions.toml`).
pub const HELP: Help = Help {
    build_tool: std::borrow::Cow::Borrowed("gradle"),
    lock_file: "",
    cache: central::CACHE,
    lookups_key: central::LOOKUPS_KEY,
    triggers: &[':', '.', '-', '"', '\''],
    opener: weep_crates::Opener::Native(open),
};

fn open(cache: &Path) -> Arc<dyn Helper> {
    Arc::new(GradleHelp::new(central::shared(cache)))
}

/// Gradle files' help over Maven Central.
pub struct GradleHelp {
    central: Central,
}

/// A text's kind: a catalog's TOML, else a script.
fn is_catalog(text: &str) -> bool {
    text.lines().any(|l| {
        let t = l.trim();
        t == "[versions]" || t == "[libraries]" || t == "[plugins]" || t == "[bundles]"
    })
}

/// The coordinates of a script or a catalog with their versions.
pub fn declared(text: &str) -> Vec<Declared> {
    if is_catalog(text) {
        let c = catalog::parse(text);
        return catalog_declared(&c);
    }
    script::dependencies(text)
        .into_iter()
        .filter_map(|d| {
            let v = d.version?;
            Some(Declared {
                group: d.group,
                artifact: d.artifact,
                written: v.clone(),
                version: v,
            })
        })
        .collect()
}

fn catalog_declared(c: &Catalog) -> Vec<Declared> {
    c.libraries
        .iter()
        .filter_map(|l| {
            let (written, version) = match (&l.version, &l.version_ref) {
                (Some(v), _) => (v.clone(), v.clone()),
                (None, Some(r)) => (r.clone(), c.version(&r.text)?.clone()),
                (None, None) => return None,
            };
            Some(Declared {
                group: l.group.clone(),
                artifact: l.artifact.clone(),
                written,
                version,
            })
        })
        .collect()
}

/// The repositories the help's rule reads for a file of the build at
/// `root` (the file's own text, the settings script's, the root build
/// script's).
fn repositories(text: &str, manifest: Option<&Path>, root: Option<&Path>) -> Repositories {
    let mut repos = Repositories::default();
    if !is_catalog(text) {
        script::repositories(text, &mut repos);
    }
    let Some(manifest) = manifest else {
        return repos;
    };
    let dir = manifest.parent().unwrap_or(Path::new(""));
    let dir = if dir.file_name().is_some_and(|n| n == "gradle") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    let build = build_root(dir);
    if root.is_some_and(|r| !build.starts_with(r)) {
        return repos;
    }
    for name in SETTINGS.iter().chain(BUILDS.iter()) {
        let f = build.join(name);
        if f == manifest {
            continue;
        }
        if let Ok(t) = std::fs::read_to_string(&f) {
            script::repositories(&t, &mut repos);
        }
    }
    repos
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

fn slice(chars: &[char], r: Range<usize>) -> String {
    chars[r.start.min(chars.len())..r.end.min(chars.len())]
        .iter()
        .collect()
}

/// The version the caret at `caret` (a char offset) is in: a notation's
/// third part (`'g:a:<caret>`), a script's `version:` beside `group:` and
/// `name:`, a catalog library's `version = "…"` or the `[versions]` entry
/// a library names.
pub fn context(text: &str, caret: usize) -> Option<VersionContext> {
    let chars: Vec<char> = text.chars().collect();
    if is_catalog(text) {
        let c = catalog::parse(text);
        let inside = |w: &Word| w.range.start <= caret && caret <= w.range.end;
        let make = |group: &str, artifact: &str, w: &Word| VersionContext {
            group: group.to_string(),
            artifact: artifact.to_string(),
            typed: slice(&chars, w.range.start..caret),
            replace: w.range.clone(),
        };
        for l in &c.libraries {
            if let Some(v) = l.version.as_ref().filter(|v| inside(v)) {
                return Some(make(&l.group, &l.artifact, v));
            }
        }
        let (name, w) = c.versions.iter().find(|(_, w)| inside(w))?;
        let l = c
            .libraries
            .iter()
            .find(|l| l.version_ref.as_ref().is_some_and(|r| &r.text == name))?;
        return Some(make(&l.group, &l.artifact, w));
    }
    let tokens = lex::tokens(text);
    let ix = tokens
        .iter()
        .position(|t| t.kind == Kind::Str && t.range.start <= caret && caret <= t.range.end)?;
    let tok = &tokens[ix];
    let before = slice(&chars, tok.range.start..caret);
    let parts: Vec<&str> = before.split(':').collect();
    if parts.len() == 3 && !parts[0].is_empty() && !parts[1].is_empty() {
        // The version runs to the next `:` or `@`, else to the string's end.
        let start = tok.range.start + parts[0].chars().count() + parts[1].chars().count() + 2;
        let rest = slice(&chars, start..tok.range.end);
        let len = rest
            .find([':', '@'])
            .map_or(rest.chars().count(), |b| rest[..b].chars().count());
        return Some(VersionContext {
            group: parts[0].into(),
            artifact: parts[1].into(),
            typed: parts[2].into(),
            replace: start..start + len,
        });
    }
    // A map notation's `version`: its `group` and `name` on the line.
    let key = tokens.get(ix.checked_sub(2)?)?;
    if !key.is_word("version") {
        return None;
    }
    let line = key.line;
    let value = |name: &str| {
        tokens
            .windows(3)
            .find(|w| {
                w[0].line == line
                    && w[0].is_word(name)
                    && (w[1].is_punct(":") || w[1].is_punct("="))
                    && w[2].is_plain_str()
            })
            .map(|w| w[2].text.clone())
    };
    Some(VersionContext {
        group: value("group")?,
        artifact: value("name")?,
        typed: before,
        replace: tok.range.clone(),
    })
}

impl GradleHelp {
    pub fn new(central: Central) -> GradleHelp {
        GradleHelp { central }
    }

    fn survey_in(
        &self,
        manifest: Option<&Path>,
        root: Option<&Path>,
        text: &str,
        network: Network,
    ) -> Survey {
        let repos = repositories(text, manifest, root);
        let declared = declared(text);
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

    fn complete_in(
        &self,
        manifest: Option<&Path>,
        root: Option<&Path>,
        text: &str,
        caret: usize,
        network: Network,
    ) -> Completion {
        let Some(ctx) = context(text, caret) else {
            return Completion::default();
        };
        let repos = repositories(text, manifest, root);
        let lookup = self
            .central
            .lookup(&ctx.group, &ctx.artifact, None, &repos, network);
        Completion {
            typed: String::new(),
            items: version_items(lookup, &ctx.typed, ctx.replace),
        }
    }
}

impl Helper for GradleHelp {
    fn survey(&self, text: &str, _lock: Option<&str>, network: Network) -> Survey {
        self.survey_in(None, None, text, network)
    }

    fn survey_at(
        &self,
        manifest: &Path,
        root: &Path,
        text: &str,
        _lock: Option<&str>,
        network: Network,
    ) -> Survey {
        self.survey_in(Some(manifest), Some(root), text, network)
    }

    fn plan(&self, text: &str, caret: usize) -> Option<Plan> {
        context(text, caret).map(|_| Plan {
            incomplete: false,
            searches: false,
        })
    }

    fn complete(&self, text: &str, caret: usize, network: Network, _search: bool) -> Completion {
        self.complete_in(None, None, text, caret, network)
    }

    fn complete_at(
        &self,
        manifest: &Path,
        root: &Path,
        text: &str,
        caret: usize,
        network: Network,
        _search: bool,
    ) -> Completion {
        self.complete_in(Some(manifest), Some(root), text, caret, network)
    }
}

#[cfg(test)]
mod tests;
