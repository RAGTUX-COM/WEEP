//! Help in `go.mod` (`weep_crates::Helper`, the manifest help's seam),
//! found by the build tool's name `gomod` that Go's row gives.
//!
//! **Without the network** (the default): what the proxy says comes from
//! WEEP's cache of earlier lookups alone ([`crate::registry`]); what this
//! machine holds from the module cache and `go.sum` ([`crate::installed`]).
//! A requirement nothing is known of gets no hint. **With
//! `weep.go.registryLookups` on**, the module proxy is asked for each path
//! it may be asked about ([`Rules::refuses`]); where it may not, the hint
//! says why.
//!
//! - **Hint**, after a requirement's version: `latest: x` where the proxy
//!   knows a newer one ([`Module::newest`]); with lookups on, why a path
//!   was not looked up (replaced, private, `GOPROXY`, no proxy serves it).
//! - **Findings**: a version that is no canonical version (error); a
//!   version `go.sum` does not hold, where there is a `go.sum` (the `go`
//!   command refuses to build it, "missing go.sum entry"; `go mod tidy`
//!   adds it); a newer version, with the fix that writes it; a retracted
//!   version in use, with the same fix; a deprecated module; a module the
//!   proxy does not have.
//! - **Completion**: in a requirement's version, the versions the proxy
//!   lists (else those in the module cache and `go.sum`) that go on from
//!   what is typed, newest first, pre-releases and pseudo-versions only
//!   once a `-` is typed, retracted ones left out. No completion of paths:
//!   the proxy has no search.

use crate::installed;
use crate::modfile::{entries, ModFile, Require};
use crate::registry::{Config, GoSemver, Module, Registry, Rules, PROXY};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_crates::complete::Item;
use weep_crates::survey::{Annotation, Finding, Severity, Survey};
use weep_crates::{Completion, Edit, Help, Helper, Network, Plan};

/// The help of the build tool `gomod` (Go's row: its manifests `go.mod`
/// and `go.work`).
pub const HELP: Help = Help {
    build_tool: std::borrow::Cow::Borrowed("gomod"),
    lock_file: "go.sum",
    cache: "goproxy",
    lookups_key: "weep.go.registryLookups",
    triggers: &[' ', 'v', '.', '-'],
    opener: weep_crates::Opener::Native(open),
};

fn open(cache: &Path) -> Arc<dyn Helper> {
    let rules = Rules::from_settings();
    let url = rules.proxy.clone().unwrap_or_else(|| PROXY.to_string());
    Arc::new(GoHelp::new(
        Registry::new(Config::new(&url, cache)),
        rules,
        weep_toolchain::go::toolchain::module_cache(),
    ))
}

/// What the proxy says about a module, for a survey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Info(Arc<Module>),
    /// The proxy has no such module.
    Missing,
    /// Nothing known: lookups are off and the cache has nothing, or the
    /// request failed.
    Unknown,
    /// Not asked, and why.
    Refused(String),
}

/// `go.mod` help over the Go module proxy.
pub struct GoHelp {
    registry: Registry,
    rules: Rules,
    /// The module cache (`GOMODCACHE`).
    module_cache: Option<PathBuf>,
}

impl GoHelp {
    pub fn new(registry: Registry, rules: Rules, module_cache: Option<PathBuf>) -> GoHelp {
        GoHelp {
            registry,
            rules,
            module_cache,
        }
    }

    fn lookup(&self, path: &str, network: Network) -> Lookup {
        if let Some(why) = self.rules.refuses(path) {
            return Lookup::Refused(why);
        }
        match self.registry.module(path, network) {
            Ok(found) => match found.module {
                Some(m) => Lookup::Info(m),
                None => Lookup::Missing,
            },
            Err(_) => Lookup::Unknown,
        }
    }
}

/// What lies beside a manifest: the `go.work` that may replace its
/// requirements, its `go.sum`.
#[derive(Default)]
struct Beside {
    work: Option<ModFile>,
    sum: Option<String>,
}

impl Beside {
    /// The `go.work` in the manifest's folder or one above it, up to
    /// `root`; the `go.sum` beside it unless the caller gave its text.
    fn read(manifest: Option<&Path>, root: &Path, lock: Option<&str>) -> Beside {
        let dir = manifest.and_then(Path::parent);
        let work = dir.and_then(|dir| {
            dir.ancestors()
                .take_while(|d| d.starts_with(root))
                .map(|d| d.join("go.work"))
                .find(|f| f.is_file())
                .and_then(|f| std::fs::read_to_string(f).ok())
                .map(|t| ModFile::parse(&t))
        });
        let sum = lock
            .map(str::to_string)
            .or_else(|| dir.and_then(|d| std::fs::read_to_string(d.join("go.sum")).ok()));
        Beside { work, sum }
    }

    /// What replaces `r`, in words, where the module or its workspace does.
    fn replaced(&self, m: &ModFile, r: &Require) -> Option<String> {
        let version = r.version.as_ref().map(|v| v.text.as_str());
        let rep = self
            .work
            .as_ref()
            .and_then(|w| w.replacement(&r.path.text, version))
            .or_else(|| m.replacement(&r.path.text, version))?;
        Some(match &rep.new.version {
            Some(v) => format!("{} {}", rep.new.path.text, v.text),
            None => rep.new.path.text.clone(),
        })
    }
}

fn survey(
    m: &ModFile,
    beside: &Beside,
    network: Network,
    mut lookup: impl FnMut(&str) -> Lookup,
) -> Survey {
    let mut out = Survey::default();
    let mut seen: HashMap<String, Lookup> = HashMap::new();
    for r in &m.requires {
        let Some(word) = &r.version else { continue };
        let path = r.path.text.as_str();
        let warn = |range: Range<usize>, message: String| Finding {
            range,
            message,
            severity: Severity::Warning,
            fix: None,
        };
        let Some(version) = GoSemver::parse(&word.text) else {
            out.findings.push(Finding {
                severity: Severity::Error,
                ..warn(
                    word.range.clone(),
                    format!(
                        "Invalid version \"{}\": go.mod names v and three numbers",
                        word.text
                    ),
                )
            });
            continue;
        };
        let mut label: Vec<String> = Vec::new();
        if let Some(by) = beside.replaced(m, r) {
            if network == Network::On {
                label.push(format!("not looked up: replaced by {by}"));
            }
        } else {
            if let Some(sum) = &beside.sum {
                if !installed::summed(sum, path, &word.text) {
                    out.findings.push(warn(
                        word.range.clone(),
                        format!("`{path}` {version} is not in go.sum (`go mod tidy` adds it)"),
                    ));
                }
            }
            match seen
                .entry(path.to_string())
                .or_insert_with(|| lookup(path))
                .clone()
            {
                Lookup::Info(module) => {
                    let newest = module.newest();
                    let update = |to: &GoSemver| {
                        (
                            format!("Update version to {to}"),
                            Edit {
                                range: word.range.clone(),
                                text: to.to_string(),
                            },
                        )
                    };
                    let newer = newest.as_ref().filter(|n| *n > &version);
                    if let Some(n) = newer {
                        label.push(format!("latest: {n}"));
                        let mut f = warn(
                            word.range.clone(),
                            format!("A newer version of `{path}` is available: {n}"),
                        );
                        f.fix = Some(update(n));
                        out.findings.push(f);
                    }
                    if let Some(retraction) = module.retraction(&version) {
                        let why = retraction
                            .rationale
                            .as_deref()
                            .map(|w| format!(": {w}"))
                            .unwrap_or_default();
                        let mut f = warn(
                            word.range.clone(),
                            format!("{version} of `{path}` is retracted{why}"),
                        );
                        f.fix = newest.as_ref().filter(|n| *n != &version).map(update);
                        out.findings.push(f);
                    }
                    if let Some(why) = &module.deprecated {
                        out.findings.push(warn(
                            r.path.range.clone(),
                            format!("`{path}` is deprecated: {why}"),
                        ));
                    }
                }
                Lookup::Missing => out.findings.push(warn(
                    r.path.range.clone(),
                    format!("No module `{path}` on the proxy"),
                )),
                Lookup::Unknown => {}
                Lookup::Refused(why) => {
                    if network == Network::On {
                        label.push(format!("not looked up: {why}"));
                    }
                }
            }
        }
        if !label.is_empty() {
            out.hints.push(Annotation {
                offset: word.range.end,
                label: label.join(", "),
            });
        }
    }
    out.findings.sort_by_key(|f| (f.range.start, f.range.end));
    out
}

/// Where the caret stands in a requirement's version: the module's path,
/// what is typed of the version, the chars an item replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionContext {
    pub path: String,
    pub typed: String,
    pub replace: Range<usize>,
}

/// The requirement version the caret at `caret` (a char offset) is in or
/// after: on a `require` line, past its path and a blank.
pub fn context(text: &str, caret: usize) -> Option<VersionContext> {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let line = chars[..caret].iter().filter(|c| **c == '\n').count();
    let entry = entries(text)
        .into_iter()
        .find(|e| e.line == line && e.verb == "require")?;
    let path = entry.args.first()?;
    // The directive's own word (`require x`) is no path.
    if path.range.end >= caret {
        return None;
    }
    let (typed, replace) = match entry.args.get(1) {
        Some(v) if v.range.start <= caret && caret <= v.range.end => (
            chars[v.range.start..caret].iter().collect(),
            v.range.clone(),
        ),
        Some(v) if caret > v.range.end => return None,
        _ => (String::new(), caret..caret),
    };
    Some(VersionContext {
        path: path.text.clone(),
        typed,
        replace,
    })
}

/// Version candidates for what is typed: those that go on from it,
/// newest first, pre-releases (pseudo-versions among them) only once a
/// `-` is typed.
fn candidates(
    versions: &[GoSemver],
    typed: &str,
    retracted: &dyn Fn(&GoSemver) -> bool,
) -> Vec<String> {
    let pre = typed.contains('-');
    versions
        .iter()
        .rev()
        .filter(|v| pre || v.is_release())
        .filter(|v| !retracted(v))
        .map(GoSemver::to_string)
        .filter(|v| v.starts_with(typed))
        .take(60)
        .collect()
}

impl GoHelp {
    fn survey_in(
        &self,
        manifest: Option<&Path>,
        root: &Path,
        text: &str,
        lock: Option<&str>,
        network: Network,
    ) -> Survey {
        let m = ModFile::parse(text);
        let beside = Beside::read(manifest, root, lock);
        survey(&m, &beside, network, |path| self.lookup(path, network))
    }

    fn complete_in(&self, text: &str, caret: usize, network: Network) -> Completion {
        let Some(ctx) = context(text, caret) else {
            return Completion::default();
        };
        let item = |text: String, detail: Option<String>| Item {
            label: text.clone(),
            insert: text,
            detail,
            replace: ctx.replace.clone(),
            then_versions: false,
        };
        let items = match self.lookup(&ctx.path, network) {
            Lookup::Info(module) => {
                let newest = module.newest().map(|v| v.to_string());
                candidates(&module.sorted(), &ctx.typed, &|v| {
                    module.retraction(v).is_some()
                })
                .into_iter()
                .map(|v| {
                    let detail = (Some(&v) == newest.as_ref()).then(|| "latest".to_string());
                    item(v, detail)
                })
                .collect()
            }
            // Nothing of the proxy's: what this machine holds.
            _ => {
                let mut held: Vec<GoSemver> = self
                    .module_cache
                    .as_deref()
                    .map(|c| installed::cached_versions(c, &ctx.path))
                    .unwrap_or_default();
                held.sort();
                held.dedup();
                candidates(&held, &ctx.typed, &|_| false)
                    .into_iter()
                    .map(|v| item(v, Some("in the module cache".into())))
                    .collect()
            }
        };
        Completion {
            typed: String::new(),
            items,
        }
    }
}

impl Helper for GoHelp {
    fn survey(&self, text: &str, lock: Option<&str>, network: Network) -> Survey {
        self.survey_in(None, Path::new("/"), text, lock, network)
    }

    fn survey_at(
        &self,
        manifest: &Path,
        root: &Path,
        text: &str,
        lock: Option<&str>,
        network: Network,
    ) -> Survey {
        self.survey_in(Some(manifest), root, text, lock, network)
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
