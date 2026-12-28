//! Help in `pyproject.toml` and requirements files
//! (`weep_crates::Helper`, the manifest help's seam), found by the build
//! tool's name `pyproject` that Python's row gives.
//!
//! **Without the network** (the default): the version a requirement has
//! comes from the workspace's environment, else from the lock file
//! ([`crate::installed`]); what PyPI says comes from WEEP's cache of
//! earlier lookups alone. A requirement nothing is known of gets no hint
//! and no finding. **With `weep.pypi.registryLookups` on**, PyPI is asked
//! for each name it may be asked about ([`crate::registry::Indexes`]);
//! where it may not, the hint says why.
//!
//! - **Hint**, after the requirement: the version in use (installed, else
//!   locked, else the best release the specifiers admit), and `latest: x`
//!   when they do not admit PyPI's latest; with lookups on, why a name was
//!   not looked up (another index, the project's own source, a URL, a
//!   path).
//! - **Findings**: specifier text that is no PEP 440 specifier (error);
//!   an installed or locked version the specifiers refuse; specifiers no
//!   release satisfies (with the fix that updates them to the latest);
//!   specifiers that stop short of the latest (with the same fix); a match
//!   whose every release is yanked; a project PyPI does not have.
//!   `[build-system].requires` is installed apart from the environment, so
//!   no installed or locked version is said for it.
//! - **Completion**: in a name, the names installed, locked and in WEEP's
//!   cache (PyPI has no search to ask: `registry`); in a version after an
//!   operator, the releases that go on from what is typed, newest first.

use crate::installed::{self, Lock, Source};
use crate::manifest::{self, Context, Dependency, Group, Kind, Manifest};
use crate::registry::{Config, Indexes, Project, Registry};
use crate::spec::{self, normalize, Specifiers, Version};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_crates::complete::Item;
use weep_crates::survey::{Annotation, Finding, Severity, Survey};
use weep_crates::{Completion, Edit, Help, Helper, Network, Plan};

/// The help of the build tool `pyproject` (Python's row: its manifests
/// `pyproject.toml` and `requirements.txt`).
pub const HELP: Help = Help {
    build_tool: std::borrow::Cow::Borrowed("pyproject"),
    // The helper finds the lock itself: uv's, PEP 751's, Poetry's or PDM's.
    lock_file: "",
    cache: "pypi",
    lookups_key: "weep.pypi.registryLookups",
    triggers: &['"', '\'', '=', '<', '>', '~', '.', '-', '_'],
    opener: weep_crates::Opener::Native(open),
};

fn open(cache: &Path) -> Arc<dyn Helper> {
    Arc::new(PyHelp::new(Registry::new(Config::new(cache))))
}

/// What PyPI says about a project, for a survey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Info(Arc<Project>),
    /// PyPI has no such project.
    Missing,
    /// Nothing known: lookups are off and the cache has nothing, or the
    /// request failed.
    Unknown,
    /// Not asked, and why.
    Refused(String),
}

/// The interpreter whose environment a manifest's folder uses.
type Interpreter = fn(&Path) -> Option<PathBuf>;

/// `pyproject.toml` and requirements help over PyPI.
pub struct PyHelp {
    registry: Registry,
    interpreter: Interpreter,
}

impl PyHelp {
    pub fn new(registry: Registry) -> PyHelp {
        PyHelp {
            registry,
            interpreter: weep_toolchain::python::interpreter,
        }
    }

    /// With another way to find the environment's interpreter (tests).
    pub fn with_interpreter(registry: Registry, interpreter: Interpreter) -> PyHelp {
        PyHelp {
            registry,
            interpreter,
        }
    }

    fn lookup(&self, key: &str, indexes: &Indexes, network: Network) -> Lookup {
        if let Some(why) = indexes.refuses(key) {
            return Lookup::Refused(why);
        }
        match self.registry.project(key, network) {
            Ok(found) => match found.project {
                Some(p) => Lookup::Info(p),
                None => Lookup::Missing,
            },
            Err(_) => Lookup::Unknown,
        }
    }

    /// What lies beside the manifest at `path` in the workspace on `root`.
    fn beside(&self, path: Option<&Path>, root: &Path, m: &Manifest) -> Beside {
        let dir = path.and_then(Path::parent).filter(|d| d.is_dir());
        let python = dir.and_then(self.interpreter);
        let file = path
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "the manifest".into());
        Beside {
            marker_env: python
                .as_deref()
                .map(installed::interpreter_version)
                .unwrap_or_default(),
            installed: python
                .as_deref()
                .map(installed::environment)
                .unwrap_or_default(),
            lock: dir.and_then(|d| installed::lock_for(d, root)),
            indexes: match path {
                Some(p) => Indexes::read(p, m, root, python.as_deref()),
                None => Indexes::of_manifest(m, &file),
            },
        }
    }
}

/// What lies beside a manifest: the installed versions, the lock, the
/// indexes that apply.
#[derive(Default)]
struct Beside {
    /// What a requirement's marker is told against (`spec::marker_holds`).
    marker_env: spec::MarkerEnv,
    installed: HashMap<String, String>,
    lock: Option<Lock>,
    indexes: Indexes,
}

impl Beside {
    fn resolved(&self, key: &str, specs: Option<&Specifiers>) -> Option<(Version, Source)> {
        let installed = self
            .installed
            .get(key)
            .and_then(|v| Version::parse(v))
            .map(|v| (v, Source::Installed));
        installed.or_else(|| {
            let lock = self.lock.as_ref()?;
            let v = Version::parse(lock.resolved(key, specs)?)?;
            Some((v, Source::Lock(lock.file.clone())))
        })
    }
}

/// The edit that makes a requirement admit `to`.
pub fn bump(dep: &Dependency, to: &Version) -> Option<Edit> {
    let (text, range) = dep.requirement.specifier.as_ref()?;
    Some(Edit {
        range: range.clone(),
        text: spec::bumped(text, to)?,
    })
}

fn survey(
    m: &Manifest,
    beside: &Beside,
    network: Network,
    mut lookup: impl FnMut(&str) -> Lookup,
) -> Survey {
    let mut out = Survey::default();
    let mut seen: HashMap<String, Lookup> = HashMap::new();
    for dep in &m.dependencies {
        if !dep.closed {
            continue;
        }
        let req = &dep.requirement;
        let key = req.key();
        let mut label: Vec<String> = Vec::new();
        let installed = (!key.is_empty())
            .then(|| beside.installed.get(&key).cloned())
            .flatten();
        let not_registry = match &req.source {
            spec::Source::Registry => None,
            spec::Source::Url(_) => Some("a URL"),
            spec::Source::Path(_) => Some("a path"),
        };
        if let Some(what) = not_registry {
            label.extend(installed);
            if network == Network::On {
                label.push(format!("not looked up: {what}"));
            }
            if !label.is_empty() {
                out.hints.push(Annotation {
                    offset: dep.literal.end,
                    label: label.join(", "),
                });
            }
            continue;
        }
        if key.is_empty() {
            continue;
        }
        let spec_range = req
            .specifier
            .as_ref()
            .map_or(req.name_range.clone(), |(_, r)| r.clone());
        let warn = |message: String| Finding {
            range: spec_range.clone(),
            message,
            severity: Severity::Warning,
            fix: None,
        };
        if req.invalid_specifier() {
            let text = &req.specifier.as_ref().expect("written").0;
            out.findings.push(Finding {
                severity: Severity::Error,
                ..warn(format!("Invalid version specifier \"{text}\""))
            });
            continue;
        }
        let specs = req.specifiers();
        let spec_text = req
            .specifier
            .as_ref()
            .map(|(t, _)| t.as_str())
            .unwrap_or("");
        let info = match seen
            .entry(key.clone())
            .or_insert_with(|| lookup(&key))
            .clone()
        {
            Lookup::Info(info) => Some(info),
            Lookup::Missing => {
                out.findings.push(Finding {
                    range: req.name_range.clone(),
                    ..warn(format!("No project `{}` on PyPI", req.name))
                });
                None
            }
            Lookup::Unknown => None,
            Lookup::Refused(why) => {
                if network == Network::On {
                    label.push(format!("not looked up: {why}"));
                }
                None
            }
        };
        // A marker that leaves the workspace's interpreter out: nothing
        // installed or locked for it is checked, and the hint says why.
        let marker = match dep.group {
            Group::BuildSystem => None,
            _ => req.marker.as_deref(),
        };
        let left_out = marker.and_then(|m| spec::marker_left_out(m, &beside.marker_env));
        let excluded = left_out.is_some();
        if let Some(parts) = left_out {
            label.insert(
                0,
                not_for(&parts, beside.marker_env.python_version.as_deref()),
            );
        }
        // Build requirements go into an environment of their own.
        let resolved = (dep.group != Group::BuildSystem && !excluded)
            .then(|| beside.resolved(&key, specs.as_ref()))
            .flatten();
        if let (Some(specs), Some((version, source))) = (&specs, &resolved) {
            if !specs.contains(version) {
                let what = match source {
                    Source::Installed => "The installed version".to_string(),
                    Source::Lock(file) => format!("The version in {file}"),
                };
                out.findings.push(warn(format!(
                    "{what} of `{}`, {version}, does not match \"{spec_text}\"",
                    req.name
                )));
            }
        }
        let mut shown = resolved.as_ref().map(|(v, _)| v.clone());
        let mut outdated = None;
        if let Some(info) = &info {
            let latest = info.latest();
            let best = spec::best(specs.as_ref(), info.live());
            shown = shown.or_else(|| best.cloned());
            let update = |l: &Version| bump(dep, l).map(|e| (format!("Update version to {l}"), e));
            match (best, latest) {
                (None, _)
                    if specs
                        .as_ref()
                        .is_some_and(|s| info.releases.iter().any(|r| s.contains(&r.version))) =>
                {
                    let mut f = warn(format!(
                        "Every release of `{}` that matches \"{spec_text}\" is yanked",
                        req.name
                    ));
                    f.fix = latest.and_then(update);
                    out.findings.push(f);
                    outdated = latest.cloned();
                }
                (None, latest) => {
                    let mut f = warn(format!(
                        "No release of `{}` matches \"{spec_text}\"",
                        req.name
                    ));
                    f.fix = latest.and_then(update);
                    out.findings.push(f);
                    outdated = latest.cloned();
                }
                (Some(best), Some(l))
                    if specs.as_ref().is_some_and(|s| !s.contains(l)) && l > best =>
                {
                    let mut f = warn(format!(
                        "A newer version of `{}` is available: {l}",
                        req.name
                    ));
                    f.fix = update(l);
                    out.findings.push(f);
                    outdated = Some(l.clone());
                }
                _ => {}
            }
        }
        let mut head = match (&shown, &outdated) {
            (Some(s), Some(l)) => vec![format!("{s}, latest: {l}")],
            (Some(s), None) => vec![s.to_string()],
            (None, Some(l)) => vec![format!("latest: {l}")],
            (None, None) => Vec::new(),
        };
        head.append(&mut label);
        if !head.is_empty() {
            out.hints.push(Annotation {
                offset: dep.literal.end,
                label: head.join(", "),
            });
        }
    }
    out.findings.sort_by_key(|f| (f.range.start, f.range.end));
    out
}

/// The hint of a requirement its marker leaves out, naming what part of
/// the marker did: the interpreter ("not for Python 3.13: its marker"), the
/// system ("not for Linux: its marker"), or both ("not for Python 3.13 on
/// Linux: its marker"). Estimates, WEEP's own words.
fn not_for(parts: &[spec::MarkerPart], python_version: Option<&str>) -> String {
    let python = parts
        .contains(&spec::MarkerPart::Python)
        .then(|| match python_version {
            Some(v) => format!("Python {v}"),
            None => "this interpreter".to_string(),
        });
    let system =
        parts
            .contains(&spec::MarkerPart::Platform)
            .then_some(match std::env::consts::OS {
                "linux" => "Linux",
                "macos" => "macOS",
                "windows" => "Windows",
                other => other,
            });
    let what = match (python, system) {
        (Some(python), Some(system)) => format!("{python} on {system}"),
        (Some(python), None) => python,
        (None, Some(system)) => system.to_string(),
        (None, None) => "this machine".to_string(),
    };
    format!("not for {what}: its marker")
}

/// Version candidates for what is typed after an operator: the releases
/// not yanked that go on from it, newest first, pre-releases only once
/// one is being typed.
fn version_candidates(info: &Project, typed: &str) -> Vec<String> {
    let pre = typed.bytes().any(|b| b.is_ascii_alphabetic());
    info.live()
        .rev()
        .map(Version::to_string)
        .filter(|v| v.starts_with(typed))
        .filter(|v| pre || Version::parse(v).is_some_and(|v| !v.is_pre()))
        .collect()
}

impl PyHelp {
    fn survey_in(&self, path: Option<&Path>, root: &Path, text: &str, network: Network) -> Survey {
        let kind = path.map_or_else(|| Kind::guess(text), Kind::of_path);
        let m = Manifest::parse(kind, text);
        let beside = self.beside(path, root, &m);
        survey(&m, &beside, network, |key| {
            self.lookup(key, &beside.indexes, network)
        })
    }

    fn complete_in(
        &self,
        path: Option<&Path>,
        root: &Path,
        text: &str,
        caret: usize,
        network: Network,
    ) -> Completion {
        let kind = path.map_or_else(|| Kind::guess(text), Kind::of_path);
        let Some(context) = manifest::context(kind, text, caret) else {
            return Completion::default();
        };
        let m = Manifest::parse(kind, text);
        let beside = self.beside(path, root, &m);
        match context {
            Context::Name {
                group,
                prefix,
                replace,
            } => {
                let present: Vec<String> = m
                    .dependencies
                    .iter()
                    .filter(|d| d.group == group && d.requirement.name_range != replace)
                    .map(|d| d.requirement.key())
                    .collect();
                let typed = normalize(&prefix);
                let mut names: Vec<(String, Option<String>)> = Vec::new();
                let mut add = |name: String, detail: Option<String>| {
                    let key = normalize(&name);
                    if key.contains(&typed)
                        && !present.contains(&key)
                        && !names.iter().any(|(n, _)| normalize(n) == key)
                    {
                        names.push((name, detail));
                    }
                };
                for (name, v) in &beside.installed {
                    add(name.clone(), Some(format!("{v} installed")));
                }
                if let Some(lock) = &beside.lock {
                    for (name, versions) in &lock.versions {
                        let v = versions.first().cloned().unwrap_or_default();
                        add(name.clone(), Some(format!("{v} in {}", lock.file)));
                    }
                }
                for name in self.registry.cached_names() {
                    add(name, None);
                }
                // What starts with the typed text leads.
                names.sort_by_key(|(n, _)| (!normalize(n).starts_with(&typed), normalize(n)));
                names.truncate(60);
                Completion {
                    typed: prefix,
                    items: names
                        .into_iter()
                        .map(|(name, detail)| Item {
                            insert: name.clone(),
                            label: name,
                            detail,
                            replace: replace.clone(),
                            then_versions: false,
                        })
                        .collect(),
                }
            }
            Context::Version {
                name,
                prefix,
                replace,
                ..
            } => {
                let key = normalize(&name);
                let used = beside.resolved(&key, None).map(|(v, _)| v.to_string());
                let item = |text: String, detail: Option<String>| Item {
                    label: text.clone(),
                    insert: text,
                    detail,
                    replace: replace.clone(),
                    then_versions: false,
                };
                let items = match self.lookup(&key, &beside.indexes, network) {
                    Lookup::Info(info) => {
                        let latest = info.latest().map(Version::to_string);
                        version_candidates(&info, &prefix)
                            .into_iter()
                            .map(|v| {
                                let detail = if Some(&v) == latest.as_ref() {
                                    Some("latest".to_string())
                                } else if Some(&v) == used.as_ref() {
                                    Some("in use".to_string())
                                } else {
                                    None
                                };
                                item(v, detail)
                            })
                            .collect()
                    }
                    // Nothing known of PyPI's: the version in use.
                    _ => used
                        .filter(|v| v.starts_with(&prefix))
                        .map(|v| vec![item(v, Some("in use".into()))])
                        .unwrap_or_default(),
                };
                Completion {
                    typed: String::new(),
                    items,
                }
            }
        }
    }
}

impl Helper for PyHelp {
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
        Some(match manifest::context(Kind::guess(text), text, caret)? {
            // PyPI has no search: the names come from what is here.
            Context::Name { .. } => Plan {
                incomplete: true,
                searches: false,
            },
            Context::Version { .. } => Plan {
                incomplete: false,
                searches: false,
            },
        })
    }

    fn complete(&self, text: &str, caret: usize, network: Network, _search: bool) -> Completion {
        self.complete_in(None, Path::new("/"), text, caret, network)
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
        self.complete_in(Some(manifest), root, text, caret, network)
    }

    /// `typing_ext` must find `typing-extensions`: PEP 503 reads `-`,
    /// `_` and `.` alike, and case not at all.
    fn filter_text(&self, label: &str, typed: &str) -> String {
        let n = typed.chars().count();
        let head: String = label.chars().take(n).collect();
        if head.chars().count() == n && normalize(&head) == normalize(typed) {
            format!("{typed}{}", label.chars().skip(n).collect::<String>())
        } else {
            label.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::{config, Server, REQUESTS};

    fn cut(text: &str, r: &std::ops::Range<usize>) -> String {
        text.chars().skip(r.start).take(r.len()).collect()
    }

    fn project(name: &str, versions: &[&str]) -> Lookup {
        let listed: Vec<String> = versions
            .iter()
            .map(|v| format!("\"{}\"", v.trim_end_matches('!')))
            .collect();
        let yanked: Vec<String> = versions
            .iter()
            .filter_map(|v| v.strip_suffix('!'))
            .map(|v| format!("\"{v}\""))
            .collect();
        let text = format!(
            r#"{{"name": "{name}", "versions": [{}], "yanked": [{}]}}"#,
            listed.join(", "),
            yanked.join(", ")
        );
        Lookup::Info(Arc::new(Project::parse(&text).unwrap()))
    }

    const TEXT: &str = r#"[build-system]
requires = ["hatchling>=1.20"]

[project]
name = "fixture"
dependencies = [
    "fresh>=2.1",
    "old==1.2.3",
    "capped>=1,<2",
    "none>=7",
    "gone",
    "broken>>1",
    "dead<1",
    "pip @ https://example.com/pip.zip",
    "local",
    "typing
]
"#;

    fn lookups(key: &str) -> Lookup {
        match key {
            "fresh" => project("fresh", &["2.1.0", "2.3.0", "3.0rc1"]),
            "old" | "capped" | "none" => project(key, &["1.0", "1.2.3", "1.9", "3.0.1"]),
            "dead" => project("dead", &["0.9!", "0.9.1!", "1.0"]),
            "hatchling" => project("hatchling", &["1.25.0"]),
            "gone" => Lookup::Missing,
            "local" => Lookup::Refused("the project's own source".into()),
            _ => Lookup::Unknown,
        }
    }

    fn beside_with(installed: &[(&str, &str)]) -> Beside {
        Beside {
            installed: installed
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            ..Beside::default()
        }
    }

    /// Each hint by the requirement it follows.
    fn hints(text: &str, s: &Survey) -> Vec<(String, String)> {
        s.hints
            .iter()
            .map(|h| {
                let before: String = text.chars().take(h.offset).collect();
                let line = before.rsplit('\n').next().unwrap().trim().to_string();
                (line, h.label.clone())
            })
            .collect()
    }

    /// 2026-12-22: a requirement whose marker leaves the interpreter out is
    /// said so, and no installed or locked version is held against it.
    #[test]
    fn a_marker_that_excludes_the_interpreter_is_said() {
        let text = "[project]\ndependencies = [\n    \"old==1.2.3; python_version < '3.8'\",\n    \"capped>=1,<2 ; python_version >= '3.8'\",\n    \"fresh; extra == 'x'\",\n]\n";
        let m = Manifest::parse(Kind::Pyproject, text);
        let mut beside = beside_with(&[("old", "3.0.1"), ("capped", "2.5")]);
        beside.marker_env = spec::MarkerEnv {
            python_version: Some("3.13".into()),
            python_full_version: Some("3.13.1".into()),
        };
        let s = survey(&m, &beside, Network::Off, lookups);
        let labels: Vec<String> = hints(text, &s).into_iter().map(|(_, l)| l).collect();
        assert_eq!(
            labels,
            [
                "1.2.3, latest: 3.0.1, not for Python 3.13: its marker",
                "2.5, latest: 3.0.1",
                "2.3.0",
            ]
        );
        // The installed 3.0.1 of `old` is not held against `==1.2.3`; the
        // installed 2.5 of `capped`, whose marker holds, is.
        let messages: Vec<&str> = s.findings.iter().map(|f| f.message.as_str()).collect();
        assert!(
            !messages.iter().any(|m| m.contains("`old`, 3.0.1")),
            "{messages:?}"
        );
        assert!(
            messages.iter().any(|m| m.contains("`capped`, 2.5")),
            "{messages:?}"
        );
    }

    /// 2026-12-24: the hint names what part of the marker left the
    /// requirement out, the system as well as the interpreter.
    #[test]
    fn a_marker_hint_names_what_left_the_requirement_out() {
        let system = match std::env::consts::OS {
            "linux" => "Linux",
            "macos" => "macOS",
            "windows" => "Windows",
            other => other,
        };
        let text = "[project]\ndependencies = [\n    \"old; sys_platform == 'cygwin'\",\n    \"capped; python_version < '3.8' and sys_platform == 'cygwin'\",\n    \"fresh; python_version >= '3.8' and platform_system == 'Plan9'\",\n]\n";
        let m = Manifest::parse(Kind::Pyproject, text);
        let mut beside = beside_with(&[]);
        beside.marker_env = spec::MarkerEnv {
            python_version: Some("3.13".into()),
            python_full_version: Some("3.13.1".into()),
        };
        let s = survey(&m, &beside, Network::Off, lookups);
        let labels: Vec<String> = hints(text, &s).into_iter().map(|(_, l)| l).collect();
        assert_eq!(
            labels,
            [
                format!("3.0.1, not for {system}: its marker"),
                format!("3.0.1, not for Python 3.13 on {system}: its marker"),
                format!("2.3.0, not for {system}: its marker"),
            ]
        );
    }

    /// The interpreter's version read from its environment's files.
    #[test]
    fn the_interpreters_version_comes_from_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let venv = dir.path().join(".venv");
        std::fs::create_dir_all(venv.join("bin")).unwrap();
        std::fs::create_dir_all(venv.join("lib/python3.12/site-packages")).unwrap();
        let python = venv.join("bin/python");
        assert_eq!(
            installed::interpreter_version(&python)
                .python_version
                .as_deref(),
            Some("3.12")
        );
        std::fs::write(
            venv.join("pyvenv.cfg"),
            "home = /usr/bin\nversion_info = 3.12.7\n",
        )
        .unwrap();
        let env = installed::interpreter_version(&python);
        assert_eq!(env.python_full_version.as_deref(), Some("3.12.7"));
        assert_eq!(env.python_version.as_deref(), Some("3.12"));
    }

    #[test]
    fn hints_and_findings_from_what_pypi_says() {
        let m = Manifest::parse(Kind::Pyproject, TEXT);
        let beside = beside_with(&[("old", "1.2.3"), ("capped", "2.5"), ("hatchling", "0.1")]);
        let s = survey(&m, &beside, Network::Off, lookups);
        let row = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            hints(TEXT, &s),
            [
                row("requires = [\"hatchling>=1.20\"", "1.25.0"),
                row("\"fresh>=2.1\"", "2.3.0"),
                row("\"old==1.2.3\"", "1.2.3, latest: 3.0.1"),
                row("\"capped>=1,<2\"", "2.5, latest: 3.0.1"),
                row("\"none>=7\"", "latest: 3.0.1"),
                row("\"dead<1\"", "latest: 1.0"),
            ]
        );
        let findings: Vec<(String, String, Severity, Option<String>)> = s
            .findings
            .iter()
            .map(|f| {
                (
                    cut(TEXT, &f.range),
                    f.message.clone(),
                    f.severity,
                    f.fix.as_ref().map(|(t, e)| format!("{t} -> {}", e.text)),
                )
            })
            .collect();
        let w = Severity::Warning;
        let f = |a: &str, b: &str, s, fix: Option<&str>| {
            (a.to_string(), b.to_string(), s, fix.map(str::to_string))
        };
        assert_eq!(
            findings,
            [
                f(
                    "==1.2.3",
                    "A newer version of `old` is available: 3.0.1",
                    w,
                    Some("Update version to 3.0.1 -> ==3.0.1")
                ),
                f(
                    ">=1,<2",
                    "The installed version of `capped`, 2.5, does not match \">=1,<2\"",
                    w,
                    None
                ),
                f(
                    ">=1,<2",
                    "A newer version of `capped` is available: 3.0.1",
                    w,
                    Some("Update version to 3.0.1 -> >=1,<4")
                ),
                f(
                    ">=7",
                    "No release of `none` matches \">=7\"",
                    w,
                    Some("Update version to 3.0.1 -> >=3")
                ),
                f("gone", "No project `gone` on PyPI", w, None),
                f(
                    ">>1",
                    "Invalid version specifier \">>1\"",
                    Severity::Error,
                    None
                ),
                f(
                    "<1",
                    "Every release of `dead` that matches \"<1\" is yanked",
                    w,
                    Some("Update version to 1.0 -> <2")
                ),
            ]
        );
        // With lookups on, why a name was not asked is said.
        let on = survey(&m, &beside, Network::On, lookups);
        let said: Vec<(String, String)> = hints(TEXT, &on)
            .into_iter()
            .filter(|(_, l)| l.contains("not looked up"))
            .collect();
        assert_eq!(
            said,
            [
                row(
                    "\"pip @ https://example.com/pip.zip\"",
                    "not looked up: a URL"
                ),
                row("\"local\"", "not looked up: the project's own source"),
            ]
        );
    }

    #[test]
    fn requirements_files_get_the_same_help() {
        let text = "requests==2.0.0\nrequests>=2.31  # again\n./vendored\n";
        let m = Manifest::parse(Kind::Requirements, text);
        let info = Lookup::Info(Arc::new(Project::parse(REQUESTS).unwrap()));
        let s = survey(&m, &Beside::default(), Network::Off, |_| info.clone());
        assert_eq!(
            hints(text, &s),
            [
                ("requests==2.0.0".to_string(), "latest: 2.32.3".to_string()),
                ("requests>=2.31".to_string(), "2.32.3".to_string()),
            ]
        );
        assert_eq!(
            s.findings[0].message,
            "Every release of `requests` that matches \"==2.0.0\" is yanked"
        );
    }

    fn helper(server: &Server, cache: &Path) -> PyHelp {
        PyHelp::with_interpreter(Registry::new(config(&server.url, cache)), |_| None)
    }

    #[test]
    fn through_the_seam_against_a_local_index() {
        let server = Server::start();
        server.route("/simple/requests/", 200, &[], REQUESTS);
        let cache = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let root = work.path();
        let path = root.join("requirements.txt");
        let text = "requests>=2.31\nprivate-thing\n";
        std::fs::write(&path, text).unwrap();
        let help = helper(&server, cache.path());

        // Off: nothing asked, nothing known.
        let s = help.survey_at(&path, root, text, None, Network::Off);
        assert!(s.hints.is_empty() && s.findings.is_empty());
        assert_eq!(server.count(), 0);

        // On: PyPI asked for both names.
        let s = help.survey_at(&path, root, text, None, Network::On);
        assert_eq!(s.hints[0].label, "2.32.3");
        assert_eq!(s.findings[0].message, "No project `private-thing` on PyPI");
        assert_eq!(server.count(), 2);

        // Another index named: no name is sent, and the hint says why.
        let named = "--index-url https://corp.example/simple\nrequests>=2.31\nsecret-pkg\n";
        let before = server.count();
        let s = help.survey_at(&path, root, named, None, Network::On);
        assert_eq!(server.count(), before);
        assert!(s.findings.is_empty());
        assert_eq!(
            s.hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
            [
                "not looked up: --index-url in requirements.txt",
                "not looked up: --index-url in requirements.txt"
            ]
        );
        let paths: Vec<String> = server
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        assert!(!paths.iter().any(|p| p.contains("secret")));

        // Completion of versions after an operator, from the cache.
        let typing = "requests>=2.3";
        let done = help.complete_at(&path, root, typing, typing.len(), Network::Off, false);
        let labels: Vec<&str> = done.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["2.32.3", "2.31.0"]);
        assert_eq!(done.items[0].replace, 10..13);
        assert_eq!(done.items[0].detail.as_deref(), Some("latest"));
        // Names from the cache (a missing one is not offered).
        let names = help.complete_at(&path, root, "req", 3, Network::Off, false);
        assert_eq!(names.typed, "req");
        assert_eq!(
            names
                .items
                .iter()
                .map(|i| i.label.as_str())
                .collect::<Vec<_>>(),
            ["requests"]
        );
        assert_eq!(
            help.plan("req", 3),
            Some(Plan {
                incomplete: true,
                searches: false
            })
        );
        assert_eq!(help.plan("[project]\nname = \"x\"\n", 5), None);
        assert_eq!(
            help.filter_text("typing-extensions", "Typing_Ext"),
            "Typing_Extensions"
        );
        assert_eq!(help.filter_text("rich", "typ"), "rich");
    }

    #[test]
    fn installed_and_locked_versions_beside_the_manifest() {
        let server = Server::start();
        let cache = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let root = work.path().to_path_buf();
        let venv = root.join(".venv");
        let site = venv.join("lib/python3.13/site-packages");
        std::fs::create_dir_all(site.join("Rich-13.9.4.dist-info")).unwrap();
        std::fs::create_dir_all(venv.join("bin")).unwrap();
        std::fs::write(venv.join("bin/python"), "").unwrap();
        std::fs::write(
            venv.join("pyvenv.cfg"),
            "include-system-site-packages = false\n",
        )
        .unwrap();
        std::fs::write(
            root.join("uv.lock"),
            "version = 1\n[[package]]\nname = \"attrs\"\nversion = \"25.1.0\"\n",
        )
        .unwrap();
        let path = root.join("pyproject.toml");
        let text = "[project]\ndependencies = [\"rich>=14\", \"attrs\", \"at\"]\n";
        std::fs::write(&path, text).unwrap();
        fn venv_python(dir: &Path) -> Option<PathBuf> {
            Some(dir.join(".venv/bin/python"))
        }
        let help = PyHelp::with_interpreter(
            Registry::new(config(&server.url, cache.path())),
            venv_python,
        );
        let s = help.survey_at(&path, &root, text, None, Network::Off);
        let labels: Vec<&str> = s.hints.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(labels, ["13.9.4", "25.1.0"]);
        assert_eq!(
            s.findings[0].message,
            "The installed version of `rich`, 13.9.4, does not match \">=14\""
        );
        // Names from the environment and the lock; the one present left out.
        let caret = text.find("at\"]").unwrap() + 2;
        let names = help.complete_at(&path, &root, text, caret, Network::Off, false);
        let rows: Vec<(&str, Option<&str>)> = names
            .items
            .iter()
            .map(|i| (i.label.as_str(), i.detail.as_deref()))
            .collect();
        assert_eq!(rows, []);
        let caret = text.find("ri").unwrap() + 2;
        let names = help.complete_at(&path, &root, text, caret, Network::Off, false);
        // The name being typed is not counted as present.
        assert_eq!(names.items[0].label, "rich");
        assert_eq!(names.items.len(), 1);
        let other = "[dependency-groups]\ndev = [\"r\"]\n";
        let names = help.complete_at(
            &path,
            &root,
            other,
            other.find("r\"").unwrap() + 1,
            Network::Off,
            false,
        );
        let rows: Vec<(&str, Option<&str>)> = names
            .items
            .iter()
            .map(|i| (i.label.as_str(), i.detail.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("rich", Some("13.9.4 installed")),
                ("attrs", Some("25.1.0 in uv.lock"))
            ]
        );
        // A version without PyPI: the one in use.
        let v = "[project]\ndependencies = [\"rich==\"]\n";
        let done = help.complete_at(
            &path,
            &root,
            v,
            v.find("==").unwrap() + 2,
            Network::Off,
            false,
        );
        assert_eq!(done.items[0].label, "13.9.4");
        assert_eq!(server.count(), 0);
    }

    #[test]
    fn found_by_the_build_tools_name() {
        assert_eq!(HELP.build_tool, "pyproject");
        assert_eq!(HELP.lookups_key, "weep.pypi.registryLookups");
        assert_eq!(HELP.cache, "pypi");
    }
}
