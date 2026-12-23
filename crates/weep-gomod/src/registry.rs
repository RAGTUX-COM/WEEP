//! The Go module proxy's client for the `go.mod` help (the Go pack's rung
//! 5): a module's versions, its latest, the retractions and deprecation
//! its latest `go.mod` declares; Go's version order; the rules that keep a
//! module path from being asked.
//!
//! Every call blocks; the app runs them off the UI thread. **Nothing goes
//! out unless the caller passes [`Network::On`]**, which the app does only
//! while `weep.go.registryLookups` is true in the user's own settings (as
//! `weep.npm.registryLookups` and `weep.pypi.registryLookups`). With
//! [`Network::Off`] the answers come from WEEP's own cache of earlier
//! lookups alone.
//!
//! **What goes out**, when it does, for one module path (case-escaped:
//! `!` and the lower case letter for each capital, [`escape`]): `GET
//! <proxy>/<path>/@v/list` (the versions the proxy knows, one a line),
//! `GET <proxy>/<path>/@latest` (`{"Version": …}`, the version `go get
//! <path>@latest` would take: a pseudo-version for a module with no tag),
//! and `GET <proxy>/<path>/@v/<latest>.mod` (the latest's `go.mod`, whose
//! `retract` lines and `// Deprecated:` comment speak for the module, as
//! the `go` command reads them). The User-Agent is `weep/<version>`: no
//! user, host or contact detail; no credential is ever sent.
//!
//! **Which proxy** ([`Rules`]): the first entry of `GOPROXY` (split at `,`
//! and `|`) that is a URL, read as `go env` would from its files
//! (`weep_toolchain::go::toolchain::setting`); `off` or `direct` before
//! any URL means none is asked; unset, `https://proxy.golang.org`.
//! **What is never asked**: a path `GOPRIVATE` or `GONOPROXY` matches (Go's
//! prefix rule, [`matches_prefix_patterns`]), a path whose first element
//! has no dot (no proxy serves it: the standard library's form, a local
//! module), and a requirement the module or its `go.work` replaces (the
//! help's rule). Then even the cache is not read for the path.
//!
//! **Caching**: a small in-memory map, then one file per module under the
//! folder the caller passes, `modules/<escaped path, / as !!>.json`: a
//! header line (when it was fetched, whether it was found) and what WEEP
//! reads. An entry younger than the time-to-live (30 min, an estimate as
//! npm's and PyPI's) is used as it is; an older one is asked again; when a
//! request fails, a stale entry still answers.

use crate::modfile::ModFile;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
pub use weep_crates::{Failure, Network, Origin};

/// The Go team's module proxy, `GOPROXY`'s default.
pub const PROXY: &str = "https://proxy.golang.org";

/// The User-Agent of every request.
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

// ---- versions ---------------------------------------------------------------------

/// A Go module version: semantic versioning with a `v` (`v1.2.3`,
/// `v1.2.3-rc.1`, `v2.0.0+incompatible`); a pseudo-version
/// (`v0.0.0-20240101000000-abcdef123456`) is a pre-release by its form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoSemver {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The pre-release's dot-separated parts, empty for a release.
    pub pre: Vec<String>,
    /// `+incompatible`: a v2 or later of a path without its major suffix.
    pub incompatible: bool,
    text: String,
}

impl GoSemver {
    /// A version as the `go` command writes one (`v` and three numbers;
    /// `v1` or `v1.2` are queries, not versions, and are refused).
    pub fn parse(text: &str) -> Option<GoSemver> {
        let rest = text.strip_prefix('v')?;
        let (rest, build) = match rest.split_once('+') {
            Some((r, b)) => (r, Some(b)),
            None => (rest, None),
        };
        let (core, pre) = match rest.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (rest, None),
        };
        let nums: Vec<u64> = core
            .split('.')
            .map(|p| {
                (!p.is_empty() && (p == "0" || !p.starts_with('0')))
                    .then(|| p.parse().ok())
                    .flatten()
            })
            .collect::<Option<_>>()?;
        let [major, minor, patch] = nums.as_slice() else {
            return None;
        };
        let pre: Vec<String> = match pre {
            Some(p) if p.is_empty() || p.split('.').any(str::is_empty) => return None,
            Some(p) => p.split('.').map(str::to_string).collect(),
            None => Vec::new(),
        };
        Some(GoSemver {
            major: *major,
            minor: *minor,
            patch: *patch,
            pre,
            incompatible: build == Some("incompatible"),
            text: text.to_string(),
        })
    }

    /// No pre-release (a pseudo-version is one).
    pub fn is_release(&self) -> bool {
        self.pre.is_empty()
    }

    /// Whether it is a pseudo-version (a commit's, not a tag's).
    pub fn is_pseudo(&self) -> bool {
        self.pre
            .iter()
            .any(|p| p.len() == 14 && p.bytes().all(|b| b.is_ascii_digit()))
            || self
                .pre
                .last()
                .is_some_and(|p| p.len() >= 27 && p.as_bytes()[14] == b'-')
    }
}

impl std::fmt::Display for GoSemver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

fn pre_part(a: &str, b: &str) -> Ordering {
    let num = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse::<u64>().ok())
    };
    match (num(a).flatten(), num(b).flatten()) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

impl Ord for GoSemver {
    /// Semantic versioning's order; build metadata (`+incompatible`) left
    /// out, as the `go` command's `semver.Compare` does.
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = pre_part(a, b);
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for GoSemver {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `versions` parsed and sorted ascending, what is no version left out.
pub fn sorted(versions: impl IntoIterator<Item = String>) -> Vec<GoSemver> {
    let mut out: Vec<GoSemver> = versions
        .into_iter()
        .filter_map(|v| GoSemver::parse(v.trim()))
        .collect();
    out.sort();
    out.dedup_by(|a, b| a.text == b.text);
    out
}

// ---- paths and the rules --------------------------------------------------------

/// A module path or version in the proxy's form: each capital letter as
/// `!` and its lower case (the module cache's folders are named so too).
pub fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if c.is_ascii_uppercase() {
            out.push('!');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// One element of `path.Match`: `*` any run of chars but `/`, `?` one,
/// `[…]` a class (ranges, `^` negating), `\` escaping the next.
fn glob(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|i| glob(&p[1..], &s[i..])),
        Some('?') => !s.is_empty() && glob(&p[1..], &s[1..]),
        Some('[') => {
            let Some(c) = s.first() else { return false };
            let Some(close) = p.iter().skip(2).position(|x| *x == ']').map(|i| i + 2) else {
                return false;
            };
            let mut class = &p[1..close];
            let negate = class.first() == Some(&'^');
            if negate {
                class = &class[1..];
            }
            let mut hit = false;
            let mut i = 0;
            while i < class.len() {
                if i + 2 < class.len() && class[i + 1] == '-' {
                    hit |= class[i] <= *c && *c <= class[i + 2];
                    i += 3;
                } else {
                    hit |= class[i] == *c;
                    i += 1;
                }
            }
            hit != negate && glob(&p[close + 1..], &s[1..])
        }
        Some('\\') if p.len() > 1 => s.first() == Some(&p[1]) && glob(&p[2..], &s[1..]),
        Some(x) => s.first() == Some(x) && glob(&p[1..], &s[1..]),
    }
}

/// Go's `module.MatchPrefixPatterns`: whether any of the comma-separated
/// glob patterns matches a leading run of `path`'s elements (a pattern of
/// n elements against the path's first n). Empty patterns are skipped.
pub fn matches_prefix_patterns(patterns: &str, path: &str) -> bool {
    patterns.split(',').map(str::trim).any(|pattern| {
        if pattern.is_empty() {
            return false;
        }
        let n = pattern.split('/').count();
        let elements: Vec<&str> = path.split('/').collect();
        if elements.len() < n {
            return false;
        }
        let pattern_elements: Vec<&str> = pattern.split('/').collect();
        pattern_elements.iter().zip(&elements).all(|(p, e)| {
            let p: Vec<char> = p.chars().collect();
            let e: Vec<char> = e.chars().collect();
            glob(&p, &e)
        })
    })
}

/// Which proxy is asked, and which paths it may be asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// The proxy's URL, without a closing `/`; `None`: none may be asked.
    pub proxy: Option<String>,
    /// Why none may be asked, in words, where `proxy` is `None`.
    pub why: Option<String>,
    /// `GOPRIVATE`'s and `GONOPROXY`'s patterns.
    pub private: Vec<String>,
}

impl Rules {
    /// The rules of a `GOPROXY`, `GOPRIVATE` and `GONOPROXY` value each.
    pub fn new(goproxy: Option<&str>, goprivate: Option<&str>, gonoproxy: Option<&str>) -> Rules {
        let (proxy, why) = match goproxy.map(str::trim).filter(|p| !p.is_empty()) {
            None => (Some(PROXY.to_string()), None),
            Some(list) => {
                let first = list
                    .split([',', '|'])
                    .map(str::trim)
                    .find(|e| !e.is_empty())
                    .unwrap_or("");
                if first.starts_with("https://") || first.starts_with("http://") {
                    (Some(first.trim_end_matches('/').to_string()), None)
                } else if first == "off" {
                    (None, Some("GOPROXY=off".to_string()))
                } else if first == "direct" {
                    (None, Some("GOPROXY=direct".to_string()))
                } else {
                    // `file://` or an unknown form: nothing WEEP asks.
                    (None, Some(format!("GOPROXY={first}")))
                }
            }
        };
        let private = [goprivate, gonoproxy]
            .into_iter()
            .flatten()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        Rules {
            proxy,
            why,
            private,
        }
    }

    /// The rules from Go's settings, as `go env` reads them from its files
    /// (the process's variables, the user's `go/env`, `$GOROOT/go.env`).
    pub fn from_settings() -> Rules {
        let s = |name| weep_toolchain::go::toolchain::setting(name, None);
        Rules::new(
            s("GOPROXY").as_deref(),
            s("GOPRIVATE").as_deref(),
            s("GONOPROXY").as_deref(),
        )
    }

    /// Why `path` is not asked about (in words), or `None` where it may be.
    pub fn refuses(&self, path: &str) -> Option<String> {
        let first = path.split('/').next().unwrap_or("");
        if !first.contains('.') {
            return Some("no proxy serves it".into());
        }
        if let Some(why) = &self.why {
            return Some(why.clone());
        }
        if let Some(p) = self
            .private
            .iter()
            .find(|p| matches_prefix_patterns(p, path))
        {
            return Some(format!("private ({p})"));
        }
        None
    }
}

// ---- the client -------------------------------------------------------------------

/// A retracted range of versions, as a `retract` line says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Retraction {
    pub low: String,
    pub high: String,
    pub rationale: Option<String>,
}

impl Retraction {
    /// Whether `version` lies in it.
    pub fn holds(&self, version: &GoSemver) -> bool {
        match (GoSemver::parse(&self.low), GoSemver::parse(&self.high)) {
            (Some(lo), Some(hi)) => &lo <= version && version <= &hi,
            _ => false,
        }
    }
}

/// What the proxy says of a module.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    pub path: String,
    /// `@v/list`, as given.
    pub versions: Vec<String>,
    /// `@latest`'s version.
    pub latest: Option<String>,
    /// The latest `go.mod`'s `retract` lines.
    pub retracted: Vec<Retraction>,
    /// The latest `go.mod`'s deprecation.
    pub deprecated: Option<String>,
}

impl Module {
    /// Its versions, ascending.
    pub fn sorted(&self) -> Vec<GoSemver> {
        sorted(self.versions.iter().cloned())
    }

    /// The retraction holding `version`, if one does.
    pub fn retraction(&self, version: &GoSemver) -> Option<&Retraction> {
        self.retracted.iter().find(|r| r.holds(version))
    }

    /// The newest version `go get <path>@latest` would take, as WEEP
    /// offers it: the newest release not retracted (one compatible with the
    /// path's major version before a `+incompatible` one), else the newest
    /// pre-release not retracted, else `@latest`'s answer.
    pub fn newest(&self) -> Option<GoSemver> {
        let all: Vec<GoSemver> = self
            .sorted()
            .into_iter()
            .filter(|v| self.retraction(v).is_none())
            .collect();
        let release = |compatible: bool| {
            all.iter()
                .rev()
                .find(|v| v.is_release() && (!compatible || !v.incompatible))
                .cloned()
        };
        release(true)
            .or_else(|| release(false))
            .or_else(|| all.last().cloned())
            .or_else(|| self.latest.as_deref().and_then(GoSemver::parse))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// `None`: the proxy has no such module.
    pub module: Option<Arc<Module>>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The proxy's URL, without a closing `/`.
    pub url: String,
    /// WEEP's cache folder.
    pub cache_dir: PathBuf,
    /// How long a fetched module is used without asking again.
    pub ttl: Duration,
    /// For one request, from connecting to the last byte.
    pub timeout: Duration,
}

impl Config {
    /// `url`, cached under `cache_dir`.
    pub fn new(url: &str, cache_dir: impl Into<PathBuf>) -> Config {
        Config {
            url: url.trim_end_matches('/').to_string(),
            cache_dir: cache_dir.into(),
            ttl: Duration::from_secs(30 * 60),
            timeout: Duration::from_secs(10),
        }
    }
}

/// How many modules the memory keeps.
const MEMORY: usize = 256;
/// The largest answer read (a module's version list, a `go.mod`).
const MAX_BODY: u64 = 4 << 20;

struct Remembered {
    found: Found,
    checked: Option<Instant>,
}

struct Inner {
    config: Config,
    agent: ureq::Agent,
    memory: Mutex<HashMap<String, Remembered>>,
}

/// The client. Cheap to clone.
#[derive(Clone)]
pub struct Registry {
    inner: Arc<Inner>,
}

/// The header line of a cached module.
#[derive(Serialize, Deserialize, Default)]
struct Meta {
    /// Seconds since the epoch.
    fetched: u64,
    /// `false` when the proxy answered that there is no such module.
    found: bool,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

enum Got {
    Body(String),
    Missing,
}

impl Registry {
    pub fn new(config: Config) -> Registry {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(config.timeout))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .into();
        Registry {
            inner: Arc::new(Inner {
                config,
                agent,
                memory: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn config(&self) -> &Config {
        &self.inner.config
    }

    /// What the proxy says of the module `path`. The caller has asked
    /// [`Rules::refuses`] first.
    pub fn module(&self, path: &str, network: Network) -> Result<Found, Failure> {
        let ttl = self.inner.config.ttl;
        if let Some(r) = self.inner.memory.lock().unwrap().get(path) {
            let fresh = r.checked.is_some_and(|t| t.elapsed() < ttl);
            if fresh || network == Network::Off {
                return Ok(r.found.clone());
            }
        }
        let disk = self.read_disk(path);
        if let Some((meta, module)) = &disk {
            let age = now_secs().saturating_sub(meta.fetched);
            let fresh = age < ttl.as_secs();
            if fresh || network == Network::Off {
                let found = Found {
                    module: module.clone().map(Arc::new),
                    origin: if fresh { Origin::Index } else { Origin::Stale },
                };
                let checked = fresh
                    .then(|| Instant::now().checked_sub(Duration::from_secs(age)))
                    .flatten();
                self.remember(path, found.clone(), checked);
                return Ok(found);
            }
        }
        if network == Network::Off {
            return Err(Failure::Offline);
        }
        let module = match self.fetch(path) {
            Ok(module) => module,
            Err(message) => {
                return match disk {
                    Some((_, module)) => Ok(Found {
                        module: module.map(Arc::new),
                        origin: Origin::Stale,
                    }),
                    None => Err(Failure::Request(message)),
                };
            }
        };
        let meta = Meta {
            fetched: now_secs(),
            found: module.is_some(),
        };
        self.write_disk(path, &meta, module.as_ref());
        let found = Found {
            module: module.map(Arc::new),
            origin: Origin::Index,
        };
        self.remember(path, found.clone(), Some(Instant::now()));
        Ok(found)
    }

    fn get(&self, url: &str) -> Result<Got, String> {
        let mut res = self
            .inner
            .agent
            .get(url)
            .call()
            .map_err(|e| e.to_string())?;
        match res.status().as_u16() {
            200 => res
                .body_mut()
                .with_config()
                .limit(MAX_BODY)
                .read_to_string()
                .map(Got::Body)
                .map_err(|e| e.to_string()),
            404 | 410 => Ok(Got::Missing),
            s => Err(format!("{url}: HTTP {s}")),
        }
    }

    /// The three requests; `None`: the proxy has no such module (neither
    /// a list nor a latest).
    fn fetch(&self, path: &str) -> Result<Option<Module>, String> {
        let base = format!("{}/{}", self.inner.config.url, escape(path));
        let versions: Vec<String> = match self.get(&format!("{base}/@v/list"))? {
            Got::Body(text) => text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect(),
            Got::Missing => Vec::new(),
        };
        let latest = match self.get(&format!("{base}/@latest"))? {
            Got::Body(text) => serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("Version")?.as_str().map(str::to_string)),
            Got::Missing => None,
        };
        if versions.is_empty() && latest.is_none() {
            return Ok(None);
        }
        let mut module = Module {
            path: path.to_string(),
            versions,
            latest,
            ..Module::default()
        };
        // The newest version's `go.mod` speaks for the module.
        let newest = module
            .sorted()
            .last()
            .map(|v| v.to_string())
            .or_else(|| module.latest.clone());
        if let Some(v) = newest {
            if let Got::Body(text) = self.get(&format!("{base}/@v/{}.mod", escape(&v)))? {
                let file = ModFile::parse(&text);
                module.retracted = file
                    .retracts
                    .iter()
                    .map(|r| Retraction {
                        low: r.low.clone(),
                        high: r.high.clone(),
                        rationale: r.rationale.clone(),
                    })
                    .collect();
                module.deprecated = file.deprecated;
            }
        }
        Ok(Some(module))
    }

    fn remember(&self, key: &str, found: Found, checked: Option<Instant>) {
        let mut memory = self.inner.memory.lock().unwrap();
        if memory.len() >= MEMORY && !memory.contains_key(key) {
            if let Some(old) = memory
                .iter()
                .min_by_key(|(_, r)| r.checked)
                .map(|(k, _)| k.clone())
            {
                memory.remove(&old);
            }
        }
        memory.insert(key.to_string(), Remembered { found, checked });
    }

    fn disk_folder(&self) -> PathBuf {
        self.inner.config.cache_dir.join("modules")
    }

    fn disk_path(&self, path: &str) -> PathBuf {
        self.disk_folder()
            .join(format!("{}.json", escape(path).replace('/', "!!")))
    }

    fn read_disk(&self, path: &str) -> Option<(Meta, Option<Module>)> {
        let text = std::fs::read_to_string(self.disk_path(path)).ok()?;
        let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
        let meta: Meta = serde_json::from_str(head).ok()?;
        let module = if meta.found {
            Some(serde_json::from_str(body).ok()?)
        } else {
            None
        };
        Some((meta, module))
    }

    /// Best effort: a cache that cannot be written only costs a later
    /// request.
    fn write_disk(&self, path: &str, meta: &Meta, module: Option<&Module>) {
        let file = self.disk_path(path);
        if std::fs::create_dir_all(self.disk_folder()).is_err() {
            return;
        }
        let (Ok(head), Ok(body)) = (serde_json::to_string(meta), serde_json::to_string(&module))
        else {
            return;
        };
        let body = if module.is_some() {
            body
        } else {
            String::new()
        };
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, format!("{head}\n{body}")).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
pub(crate) mod tests;
