//! PyPI's client: a project's releases from the simple API's JSON form,
//! with a disk cache; and the rules that keep a name from being asked.
//!
//! Every call blocks; the app runs them off the UI thread. **Nothing goes
//! out unless the caller passes [`Network::On`]**, which the app does only
//! while `weep.pypi.registryLookups` is true in the user's own settings
//! (as `weep.npm.registryLookups` and `weep.cargo.registryLookups`). With
//! [`Network::Off`] the answers come from WEEP's own cache of earlier
//! lookups alone.
//!
//! **What goes out**, when it does: `GET https://pypi.org/simple/<name>/`
//! with `Accept: application/vnd.pypi.simple.v1+json` (PEP 691's JSON form
//! of the index pip and uv install from; PEP 700's `versions` list when
//! the index gives it, else the versions read from the files' names). The
//! simple API was chosen over the Warehouse JSON API
//! (`/pypi/<name>/json`): it is the standard every index speaks, it
//! carries what WEEP reads (the versions, which files are yanked), and it
//! is served from PyPI's CDN with an `ETag`. It carries no summary, so a
//! completion row has none. The User-Agent is `weep/<version>`: no user,
//! host or contact detail; no credential is ever sent.
//!
//! **Name search**: PyPI has none to ask (its XML-RPC `search` is gone,
//! and the search page is HTML to scrape; the simple index's root lists
//! every project, tens of megabytes). So completion of names is from what
//! is installed, locked and in WEEP's cache ([`Registry::cached_names`]),
//! and nothing is sent for it.
//!
//! **What is never asked** ([`Indexes`]): any name of a project that
//! names another index anywhere pip, uv, Poetry or PDM would read it; a
//! name a `[tool.uv.sources]` gives a source of its own; the project's own
//! name; a requirement that is a URL or a path. Then even the cache is not
//! read for the name: what PyPI says of a name is not what the project's
//! index has under it.
//!
//! **Caching**: a small in-memory map, then one file per project under
//! the folder the caller passes, `simple/<name>.json`: a header line
//! (`ETag`, `Last-Modified`, when it was fetched, whether it was found)
//! and only what WEEP reads (the versions and which are yanked). An entry
//! younger than the time-to-live (30 min, an estimate as npm's) is used as
//! it is; an older one is revalidated, so an unchanged project costs a
//! `304`. When a request fails, a stale entry still answers.

use crate::manifest::{toml_indexes, Kind, Manifest};
use crate::spec::{normalize, valid_name, Version};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
pub use weep_crates::{Failure, Network};

/// PyPI's simple index.
pub const PYPI: &str = "https://pypi.org/simple/";

/// Whether `url` is PyPI's own index (with or without the closing `/`,
/// and its old host).
pub fn is_pypi(url: &str) -> bool {
    let u = url.trim().trim_end_matches('/').to_ascii_lowercase();
    matches!(
        u.as_str(),
        "https://pypi.org/simple" | "https://pypi.python.org/simple"
    )
}

/// One release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// Every file of it is yanked (PEP 592).
    pub yanked: bool,
}

/// What the index says of a project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    /// Every release, ascending.
    pub releases: Vec<Release>,
}

/// The version in a distribution file's name: a wheel's second part, an
/// sdist's after its last `-`.
fn file_version(filename: &str) -> Option<Version> {
    if let Some(stem) = filename.strip_suffix(".whl") {
        return Version::parse(stem.split('-').nth(1)?);
    }
    let stem = [".tar.gz", ".zip", ".tar.bz2", ".tgz", ".tar.xz", ".tar"]
        .iter()
        .find_map(|ext| filename.strip_suffix(ext))?;
    Version::parse(stem.rsplit_once('-')?.1)
}

impl Project {
    /// Reads a simple API JSON page (PEP 691, with PEP 700's `versions`
    /// when there), or WEEP's own kept form. `None` for anything else.
    pub fn parse(text: &str) -> Option<Project> {
        let json: Value = serde_json::from_str(text).ok()?;
        let name = json.get("name")?.as_str()?.to_string();
        let mut files: HashMap<String, (bool, bool)> = HashMap::new(); // any, all yanked
        for file in json
            .get("files")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(version) = file
                .get("filename")
                .and_then(Value::as_str)
                .and_then(file_version)
            else {
                continue;
            };
            let yanked = match file.get("yanked") {
                Some(Value::Bool(b)) => *b,
                Some(Value::String(_)) => true,
                _ => false,
            };
            let e = files.entry(version.to_string()).or_insert((false, true));
            e.0 = true;
            e.1 &= yanked;
        }
        let kept_yanked: Vec<&str> = json
            .get("yanked")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let mut versions: Vec<Version> = match json.get("versions").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(|v| Version::parse(v.as_str()?))
                .collect(),
            None => files.keys().filter_map(|v| Version::parse(v)).collect(),
        };
        versions.sort();
        versions.dedup();
        let releases = versions
            .into_iter()
            .map(|version| {
                let shown = version.to_string();
                let yanked = files.get(&shown).is_some_and(|(any, all)| *any && *all)
                    || kept_yanked.contains(&shown.as_str());
                Release { version, yanked }
            })
            .collect();
        Some(Project { name, releases })
    }

    /// What WEEP keeps of it, as text [`Project::parse`] reads.
    fn to_text(&self) -> String {
        let versions: Vec<String> = self
            .releases
            .iter()
            .map(|r| r.version.to_string())
            .collect();
        let yanked: Vec<String> = self
            .releases
            .iter()
            .filter(|r| r.yanked)
            .map(|r| r.version.to_string())
            .collect();
        serde_json::json!({"name": self.name, "versions": versions, "yanked": yanked}).to_string()
    }

    /// The releases not yanked, ascending.
    pub fn live(&self) -> impl DoubleEndedIterator<Item = &Version> + Clone {
        self.releases
            .iter()
            .filter(|r| !r.yanked)
            .map(|r| &r.version)
    }

    /// The highest release that is neither yanked nor a pre-release, else
    /// the highest not yanked.
    pub fn latest(&self) -> Option<&Version> {
        self.live()
            .rev()
            .find(|v| !v.is_pre())
            .or_else(|| self.live().next_back())
    }

    pub fn has(&self, version: &Version) -> bool {
        self.releases.iter().any(|r| &r.version == version)
    }
}

/// Where an answer came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The index, in this call or within the time-to-live.
    Index,
    /// WEEP's cache, older than the time-to-live.
    Stale,
}

/// A project, or `None` when the index has no such project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub project: Option<Arc<Project>>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The simple index, ending in `/`.
    pub url: String,
    /// WEEP's cache folder.
    pub cache_dir: PathBuf,
    /// How long a fetched project is used without asking again.
    pub ttl: Duration,
    /// For one request, from connecting to the last byte.
    pub timeout: Duration,
}

impl Config {
    /// PyPI, cached under `cache_dir`.
    pub fn new(cache_dir: impl Into<PathBuf>) -> Config {
        Config {
            url: PYPI.into(),
            cache_dir: cache_dir.into(),
            ttl: Duration::from_secs(30 * 60),
            timeout: Duration::from_secs(10),
        }
    }
}

/// The User-Agent of every request.
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

/// How many projects the memory keeps.
const MEMORY: usize = 256;
/// The largest page read (a project of many files is megabytes).
const MAX_BODY: u64 = 64 << 20;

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

/// The header line of a cached project.
#[derive(Serialize, Deserialize, Default)]
struct Meta {
    etag: Option<String>,
    last_modified: Option<String>,
    /// Seconds since the epoch.
    fetched: u64,
    /// `false` when the index answered that there is no such project.
    found: bool,
}

enum Fetched {
    Body(String, Meta),
    NotModified,
    Missing,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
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

    /// A project's releases, by any spelling of its name. A name no
    /// index can have is answered as not found, without a request.
    pub fn project(&self, name: &str, network: Network) -> Result<Found, Failure> {
        if !valid_name(name) {
            return Ok(Found {
                project: None,
                origin: Origin::Index,
            });
        }
        let key = normalize(name);
        let ttl = self.inner.config.ttl;
        if let Some(r) = self.inner.memory.lock().unwrap().get(&key) {
            let fresh = r.checked.is_some_and(|t| t.elapsed() < ttl);
            if fresh || network == Network::Off {
                return Ok(r.found.clone());
            }
        }
        let disk = self.read_disk(&key);
        if let Some((meta, project)) = &disk {
            let age = now_secs().saturating_sub(meta.fetched);
            let fresh = age < ttl.as_secs();
            if fresh || network == Network::Off {
                let found = Found {
                    project: project.clone().map(Arc::new),
                    origin: if fresh { Origin::Index } else { Origin::Stale },
                };
                let checked = fresh
                    .then(|| Instant::now().checked_sub(Duration::from_secs(age)))
                    .flatten();
                self.remember(&key, found.clone(), checked);
                return Ok(found);
            }
        }
        if network == Network::Off {
            return Err(Failure::Offline);
        }
        let found = match self.fetch(&key, disk.as_ref().map(|(m, _)| m)) {
            Ok(Fetched::Body(text, mut meta)) => {
                let project = Project::parse(&text);
                meta.found = project.is_some();
                let kept = project.as_ref().map(Project::to_text).unwrap_or_default();
                self.write_disk(&key, &meta, &kept);
                project
            }
            Ok(Fetched::NotModified) => {
                let (mut meta, project) = disk.expect("a 304 answers a conditional request");
                meta.fetched = now_secs();
                let kept = project.as_ref().map(Project::to_text).unwrap_or_default();
                self.write_disk(&key, &meta, &kept);
                project
            }
            Ok(Fetched::Missing) => {
                let meta = Meta {
                    fetched: now_secs(),
                    ..Meta::default()
                };
                self.write_disk(&key, &meta, "");
                None
            }
            Err(message) => {
                return match disk {
                    Some((_, project)) => Ok(Found {
                        project: project.map(Arc::new),
                        origin: Origin::Stale,
                    }),
                    None => Err(Failure::Request(message)),
                };
            }
        };
        let found = Found {
            project: found.map(Arc::new),
            origin: Origin::Index,
        };
        self.remember(&key, found.clone(), Some(Instant::now()));
        Ok(found)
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
        self.inner.config.cache_dir.join("simple")
    }

    fn disk_path(&self, key: &str) -> PathBuf {
        self.disk_folder().join(format!("{key}.json"))
    }

    fn read_disk(&self, key: &str) -> Option<(Meta, Option<Project>)> {
        let text = std::fs::read_to_string(self.disk_path(key)).ok()?;
        let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
        let meta: Meta = serde_json::from_str(head).ok()?;
        let project = if meta.found {
            Some(Project::parse(body)?)
        } else {
            None
        };
        Some((meta, project))
    }

    /// Best effort: a cache that cannot be written only costs a later
    /// request.
    fn write_disk(&self, key: &str, meta: &Meta, body: &str) {
        let file = self.disk_path(key);
        if std::fs::create_dir_all(self.disk_folder()).is_err() {
            return;
        }
        let Ok(head) = serde_json::to_string(meta) else {
            return;
        };
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, format!("{head}\n{body}")).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
        let _ = std::fs::remove_file(&tmp);
    }

    /// The names of the projects WEEP's cache knows to exist (no
    /// network): what completion offers beside the installed and locked.
    pub fn cached_names(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(self.disk_folder())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let key = name.strip_suffix(".json")?.to_string();
                let (meta, project) = self.read_disk(&key)?;
                meta.found.then(|| project.map(|p| p.name))?
            })
            .collect();
        out.sort();
        out
    }

    fn fetch(&self, key: &str, cached: Option<&Meta>) -> Result<Fetched, String> {
        let url = format!("{}{key}/", self.inner.config.url);
        let mut req = self.inner.agent.get(&url).header(
            "Accept",
            "application/vnd.pypi.simple.v1+json, application/vnd.pypi.simple.latest+json;q=0.9",
        );
        if let Some(meta) = cached.filter(|m| m.found) {
            if let Some(etag) = &meta.etag {
                req = req.header("If-None-Match", etag);
            } else if let Some(lm) = &meta.last_modified {
                req = req.header("If-Modified-Since", lm);
            }
        }
        let mut res = req.call().map_err(|e| e.to_string())?;
        match res.status().as_u16() {
            200 => {
                let header = |name: &str| {
                    res.headers()
                        .get(name)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string)
                };
                let meta = Meta {
                    etag: header("etag"),
                    last_modified: header("last-modified"),
                    fetched: now_secs(),
                    found: true,
                };
                let text = res
                    .body_mut()
                    .with_config()
                    .limit(MAX_BODY)
                    .read_to_string()
                    .map_err(|e| e.to_string())?;
                Ok(Fetched::Body(text, meta))
            }
            304 if cached.is_some_and(|m| m.found) => Ok(Fetched::NotModified),
            404 | 410 => Ok(Fetched::Missing),
            s => Err(format!("{url}: HTTP {s}")),
        }
    }
}

/// Which names of a manifest PyPI may be asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Indexes {
    /// Why no name may be asked: the first place found that names
    /// another index (or turns the index off), in words.
    pub elsewhere: Option<String>,
    /// Names (PEP 503's) that are not PyPI's to answer: the project's
    /// own, and those `[tool.uv.sources]` gives a source.
    pub own: Vec<String>,
}

/// A file's path for the words: `~` for the home folder.
fn shown(path: &Path) -> String {
    weep_toolchain::tilde(path)
}

/// The index settings in a pip configuration file (INI): `index-url`,
/// `extra-index-url`, `find-links`, `no-index`, in any section, with
/// continuation lines.
pub fn pip_conf_indexes(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut key: Option<String> = None;
    for line in text.lines() {
        let body = line.trim();
        if body.is_empty() || body.starts_with(['#', ';']) {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(k) = &key {
                out.push((k.clone(), body.to_string()));
            }
            continue;
        }
        key = None;
        let Some((k, v)) = body.split_once(['=', ':']) else {
            continue;
        };
        let k = k.trim().replace('_', "-");
        if matches!(
            k.as_str(),
            "index-url" | "extra-index-url" | "find-links" | "no-index"
        ) {
            for value in v.split_whitespace() {
                out.push((k.clone(), value.to_string()));
            }
            if k == "no-index" && v.trim().is_empty() {
                out.push((k.clone(), String::new()));
            }
            key = Some(k);
        }
    }
    out.retain(|(k, v)| {
        k != "no-index" || matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on")
    });
    out
}

/// The variables that name an index for pip, uv, PDM or Poetry.
const VARIABLES: [&str; 9] = [
    "PIP_INDEX_URL",
    "PIP_EXTRA_INDEX_URL",
    "PIP_FIND_LINKS",
    "UV_INDEX_URL",
    "UV_EXTRA_INDEX_URL",
    "UV_DEFAULT_INDEX",
    "UV_INDEX",
    "UV_FIND_LINKS",
    "PDM_PYPI_URL",
];

/// Whether a value names somewhere other than PyPI: an empty value (not
/// typed yet, or no address) counts as another.
fn other(value: &str) -> bool {
    value
        .split_whitespace()
        .map(|v| v.rsplit_once('=').map_or(v, |(_, url)| url))
        .any(|v| !is_pypi(v))
        || value.trim().is_empty()
}

impl Indexes {
    /// What the manifest's text alone says.
    pub fn of_manifest(manifest: &Manifest, file: &str) -> Indexes {
        let mut out = Indexes::default();
        out.add_manifest(manifest, file);
        out
    }

    fn add_manifest(&mut self, manifest: &Manifest, file: &str) {
        if self.elsewhere.is_none() {
            if let Some(place) = manifest.indexes.iter().find(|p| other(&p.value)) {
                self.elsewhere = Some(format!("{} in {file}", place.what));
            }
        }
        self.own.extend(manifest.own_sources.iter().cloned());
        self.own.extend(manifest.name.iter().cloned());
    }

    fn say(&mut self, why: impl FnOnce() -> String) {
        if self.elsewhere.is_none() {
            self.elsewhere = Some(why());
        }
    }

    /// Everything that applies to the manifest at `path` in the workspace
    /// on `root`, its environment's interpreter `python`.
    pub fn read(path: &Path, manifest: &Manifest, root: &Path, python: Option<&Path>) -> Indexes {
        Indexes::read_with(
            path,
            manifest,
            root,
            python,
            &|k| std::env::var_os(k),
            weep_toolchain::home(),
        )
    }

    /// [`Indexes::read`] with the environment's variables from `var` and
    /// the home folder `home`.
    pub fn read_with(
        path: &Path,
        manifest: &Manifest,
        root: &Path,
        python: Option<&Path>,
        var: &dyn Fn(&str) -> Option<OsString>,
        home: Option<PathBuf>,
    ) -> Indexes {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut out = Indexes::of_manifest(manifest, &file);
        let dir = path.parent().unwrap_or(root);
        // The files a requirements file includes: pip's options hold for
        // the whole install.
        if manifest.kind == Kind::Requirements {
            out.includes(dir, root, manifest, 0);
        }
        // The project's folders, up to the root: uv's settings, another
        // `pyproject.toml` (a uv workspace's root), PDM's.
        for folder in dir.ancestors() {
            if !folder.starts_with(root) {
                break;
            }
            let uv = folder.join("uv.toml");
            if let Ok(text) = std::fs::read_to_string(&uv) {
                let found = toml_indexes(&text, &weep_crates::toml::parse(&text), &[]);
                if found.places.iter().any(|p| other(&p.value)) {
                    out.say(|| format!("{} names another index", shown(&uv)));
                }
                out.own.extend(found.own_sources);
            }
            let pyproject = folder.join("pyproject.toml");
            if pyproject != path {
                if let Ok(text) = std::fs::read_to_string(&pyproject) {
                    let m = Manifest::parse(Kind::Pyproject, &text);
                    if m.indexes.iter().any(|p| other(&p.value)) {
                        out.say(|| format!("{} names another index", shown(&pyproject)));
                    }
                    out.own.extend(m.own_sources);
                    out.own.extend(m.name);
                }
            }
            let pdm = folder.join("pdm.toml");
            if let Ok(text) = std::fs::read_to_string(&pdm) {
                if text.contains("[pypi") {
                    out.say(|| format!("{} names an index", shown(&pdm)));
                }
            }
        }
        // The environment's variables.
        for name in VARIABLES {
            if let Some(value) = var(name).filter(|v| !v.is_empty()) {
                if other(&value.to_string_lossy()) {
                    out.say(|| name.to_string());
                }
            }
        }
        if ["PIP_NO_INDEX", "UV_NO_INDEX"].iter().any(|n| {
            var(n).is_some_and(|v| {
                matches!(
                    v.to_string_lossy().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
        }) {
            out.say(|| "PIP_NO_INDEX or UV_NO_INDEX".to_string());
        }
        // The user's and the machine's configuration files.
        for conf in pip_conf_files(var, home.as_deref(), python) {
            if let Ok(text) = std::fs::read_to_string(&conf) {
                if pip_conf_indexes(&text).iter().any(|(_, v)| other(v)) {
                    out.say(|| format!("{} names another index", shown(&conf)));
                }
            }
        }
        for conf in uv_toml_files(var, home.as_deref()) {
            if let Ok(text) = std::fs::read_to_string(&conf) {
                let found = toml_indexes(&text, &weep_crates::toml::parse(&text), &[]);
                if found.places.iter().any(|p| other(&p.value)) {
                    out.say(|| format!("{} names another index", shown(&conf)));
                }
            }
        }
        if let Some(conf) = config_home(var, home.as_deref()).map(|c| c.join("pdm/config.toml")) {
            if std::fs::read_to_string(&conf).is_ok_and(|t| t.contains("[pypi")) {
                out.say(|| format!("{} names an index", shown(&conf)));
            }
        }
        out.own.sort();
        out.own.dedup();
        out
    }

    /// The index options of the files a requirements file includes, to a
    /// depth of 8, inside the root.
    fn includes(&mut self, dir: &Path, root: &Path, manifest: &Manifest, depth: usize) {
        if depth >= 8 {
            return;
        }
        for place in &manifest.includes {
            let path = dir.join(&place.value);
            if !path.starts_with(root) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let included = Manifest::parse(Kind::Requirements, &text);
            if self.elsewhere.is_none() {
                if let Some(p) = included.indexes.iter().find(|p| other(&p.value)) {
                    self.elsewhere = Some(format!("{} in {}", p.what, place.value));
                }
            }
            let next = path.parent().unwrap_or(dir).to_path_buf();
            self.includes(&next, root, &included, depth + 1);
        }
    }

    /// Why PyPI may not be asked about the name `key` (PEP 503's), or
    /// `None` when it may.
    pub fn refuses(&self, key: &str) -> Option<String> {
        if let Some(why) = &self.elsewhere {
            return Some(why.clone());
        }
        self.own
            .iter()
            .any(|own| own == key)
            .then(|| "the project's own source".to_string())
    }
}

/// `$XDG_CONFIG_HOME`, else `~/.config` (`%APPDATA%` on Windows,
/// `~/Library/Application Support` on macOS).
fn config_home(var: &dyn Fn(&str) -> Option<OsString>, home: Option<&Path>) -> Option<PathBuf> {
    if cfg!(windows) {
        return var("APPDATA").map(PathBuf::from);
    }
    if cfg!(target_os = "macos") {
        return home.map(|h| h.join("Library/Application Support"));
    }
    var("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".config")))
}

/// Where pip reads its configuration: `PIP_CONFIG_FILE`, the machine's,
/// the user's, and the environment's own (`<prefix>/pip.conf`).
fn pip_conf_files(
    var: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
    python: Option<&Path>,
) -> Vec<PathBuf> {
    let name = if cfg!(windows) { "pip.ini" } else { "pip.conf" };
    let mut out = Vec::new();
    if let Some(file) = var("PIP_CONFIG_FILE").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(file));
    }
    if cfg!(windows) {
        out.extend(var("ProgramData").map(|d| PathBuf::from(d).join("pip").join(name)));
        out.extend(home.map(|h| h.join("pip").join(name)));
    } else {
        let dirs = var("XDG_CONFIG_DIRS")
            .filter(|v| !v.is_empty())
            .map(|v| v.to_string_lossy().to_string())
            .unwrap_or_else(|| "/etc/xdg".into());
        out.extend(dirs.split(':').map(|d| Path::new(d).join("pip").join(name)));
        out.push(PathBuf::from("/etc").join(name));
        out.extend(home.map(|h| h.join(".pip").join(name)));
    }
    out.extend(config_home(var, home).map(|c| c.join("pip").join(name)));
    // The environment's prefix: the folder above `bin` (`Scripts`).
    let prefix = python
        .and_then(Path::parent)
        .and_then(|bin| match bin.file_name()?.to_str()? {
            "bin" | "Scripts" => bin.parent(),
            _ => Some(bin),
        });
    out.extend(prefix.map(|p| p.join(name)));
    out
}

/// Where uv reads its user and system settings.
fn uv_toml_files(var: &dyn Fn(&str) -> Option<OsString>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(file) = var("UV_CONFIG_FILE").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(file));
    }
    out.extend(config_home(var, home).map(|c| c.join("uv/uv.toml")));
    if !cfg!(windows) {
        out.push(PathBuf::from("/etc/uv/uv.toml"));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    type Route = (u16, Vec<(String, String)>, String);

    /// An index on 127.0.0.1 that answers the routes it is given (404
    /// otherwise), `304` to a matching `If-None-Match`, and keeps every
    /// request's path and headers.
    pub(crate) struct Server {
        pub url: String,
        routes: Arc<Mutex<HashMap<String, Route>>>,
        #[allow(clippy::type_complexity)]
        pub requests: Arc<Mutex<Vec<(String, HashMap<String, String>)>>>,
    }

    impl Server {
        pub fn start() -> Server {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/simple/", listener.local_addr().unwrap());
            let routes: Arc<Mutex<HashMap<String, Route>>> = Arc::default();
            let requests: Arc<Mutex<Vec<(String, HashMap<String, String>)>>> = Arc::default();
            let (r, q) = (routes.clone(), requests.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        continue;
                    }
                    let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let mut headers = HashMap::new();
                    loop {
                        let mut h = String::new();
                        if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                            break;
                        }
                        if let Some((k, v)) = h.trim().split_once(':') {
                            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                        }
                    }
                    q.lock().unwrap().push((path.clone(), headers.clone()));
                    let (status, extra, body) = r.lock().unwrap().get(&path).cloned().unwrap_or((
                        404,
                        vec![],
                        String::new(),
                    ));
                    let etag = extra.iter().find(|(k, _)| k == "ETag").map(|(_, v)| v);
                    let status = match (status, headers.get("if-none-match"), etag) {
                        (200, Some(sent), Some(etag)) if sent == etag => 304,
                        _ => status,
                    };
                    let body = if status == 304 { String::new() } else { body };
                    let mut out = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in &extra {
                        out.push_str(&format!("{k}: {v}\r\n"));
                    }
                    out.push_str("\r\n");
                    out.push_str(&body);
                    let _ = stream.write_all(out.as_bytes());
                }
            });
            Server {
                url,
                routes,
                requests,
            }
        }

        pub fn route(&self, path: &str, status: u16, headers: &[(&str, &str)], body: &str) {
            let headers = headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            self.routes
                .lock()
                .unwrap()
                .insert(path.to_string(), (status, headers, body.to_string()));
        }

        pub fn count(&self) -> usize {
            self.requests.lock().unwrap().len()
        }
    }

    pub(crate) fn config(url: &str, cache: &Path) -> Config {
        Config {
            url: url.to_string(),
            cache_dir: cache.to_path_buf(),
            ttl: Duration::from_secs(60),
            timeout: Duration::from_secs(2),
        }
    }

    /// A simple API page as PyPI serves it: PEP 700's versions, a wheel
    /// and an sdist per release, `2.0.0`'s files all yanked, a legacy
    /// version that is no PEP 440 one.
    pub(crate) const REQUESTS: &str = r#"{
  "meta": {"api-version": "1.1"},
  "name": "requests",
  "versions": ["1.0.0", "2.0.0", "2.31.0", "2.32.3", "3.0.0b1", "not.a-version"],
  "files": [
    {"filename": "requests-1.0.0.tar.gz", "url": "x", "hashes": {}},
    {"filename": "requests-2.0.0-py3-none-any.whl", "url": "x", "hashes": {}, "yanked": "broken"},
    {"filename": "requests-2.0.0.tar.gz", "url": "x", "hashes": {}, "yanked": true},
    {"filename": "requests-2.31.0-py3-none-any.whl", "url": "x", "hashes": {}},
    {"filename": "requests-2.32.3-py3-none-any.whl", "url": "x", "hashes": {}, "yanked": false},
    {"filename": "requests-2.32.3.tar.gz", "url": "x", "hashes": {}, "yanked": "oops"},
    {"filename": "requests-3.0.0b1-py3-none-any.whl", "url": "x", "hashes": {}}
  ]
}"#;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn a_simple_page_gives_versions_and_yanks() {
        let p = Project::parse(REQUESTS).unwrap();
        let shown: Vec<(String, bool)> = p
            .releases
            .iter()
            .map(|r| (r.version.to_string(), r.yanked))
            .collect();
        let row = |s: &str, y| (s.to_string(), y);
        assert_eq!(
            shown,
            [
                row("1.0.0", false),
                row("2.0.0", true),
                row("2.31.0", false),
                row("2.32.3", false),
                row("3.0.0b1", false),
            ]
        );
        assert_eq!(p.latest(), Some(&v("2.32.3")));
        // Without PEP 700's list: from the files' names.
        let old = r#"{"meta": {"api-version": "1.0"}, "name": "a-b", "files": [
            {"filename": "a_b-1.0.tar.gz"}, {"filename": "a_b-1.1-cp312-cp312-manylinux_2_17_x86_64.whl"},
            {"filename": "a_b-1.1.zip"}]}"#;
        let p = Project::parse(old).unwrap();
        let versions: Vec<String> = p.releases.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(versions, ["1.0", "1.1"]);
        // What WEEP keeps reads back the same.
        let kept = Project::parse(REQUESTS).unwrap();
        assert_eq!(Project::parse(&kept.to_text()), Some(kept));
        assert_eq!(Project::parse("<html>"), None);
    }

    #[test]
    fn nothing_is_asked_with_the_network_off() {
        let server = Server::start();
        server.route("/simple/requests/", 200, &[], REQUESTS);
        let cache = tempfile::tempdir().unwrap();
        let registry = Registry::new(config(&server.url, cache.path()));
        assert_eq!(
            registry.project("requests", Network::Off),
            Err(Failure::Offline)
        );
        assert_eq!(server.count(), 0);
    }

    #[test]
    fn a_lookup_is_cached_on_disk_and_revalidated() {
        let server = Server::start();
        server.route(
            "/simple/zope-interface/",
            200,
            &[("ETag", "\"e1\"")],
            REQUESTS,
        );
        let cache = tempfile::tempdir().unwrap();
        let registry = Registry::new(config(&server.url, cache.path()));
        // Any spelling asks for PEP 503's name.
        let found = registry.project("Zope.Interface", Network::On).unwrap();
        assert_eq!(found.origin, Origin::Index);
        assert_eq!(found.project.unwrap().releases.len(), 5);
        {
            let requests = server.requests.lock().unwrap();
            let (path, headers) = &requests[0];
            assert_eq!(path, "/simple/zope-interface/");
            assert!(headers["accept"].starts_with("application/vnd.pypi.simple.v1+json"));
            assert!(headers["user-agent"].starts_with("weep/"));
            assert!(!headers.contains_key("authorization") && !headers.contains_key("cookie"));
        }
        // From memory, then from disk in a new client, with no request.
        registry.project("zope_interface", Network::On).unwrap();
        let again = Registry::new(config(&server.url, cache.path()));
        assert!(again
            .project("zope-interface", Network::Off)
            .unwrap()
            .project
            .is_some());
        assert_eq!(server.count(), 1);
        assert_eq!(again.cached_names(), ["requests"]);
        // Past its time: revalidated, answered by a 304.
        let stale = Registry::new(Config {
            ttl: Duration::ZERO,
            ..config(&server.url, cache.path())
        });
        let found = stale.project("zope-interface", Network::On).unwrap();
        assert!(found.project.is_some());
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[1].1.get("if-none-match").map(String::as_str),
            Some("\"e1\"")
        );
    }

    #[test]
    fn a_missing_project_and_a_failed_request() {
        let server = Server::start();
        let cache = tempfile::tempdir().unwrap();
        let registry = Registry::new(config(&server.url, cache.path()));
        let found = registry.project("nothing-here", Network::On).unwrap();
        assert_eq!(found.project, None);
        // Kept as missing: not asked again, not offered as a name.
        let again = Registry::new(config(&server.url, cache.path()));
        assert_eq!(
            again.project("nothing-here", Network::Off).unwrap().project,
            None
        );
        assert!(again.cached_names().is_empty());
        server.route("/simple/flaky/", 500, &[], "");
        assert!(matches!(
            registry.project("flaky", Network::On),
            Err(Failure::Request(_))
        ));
        // A name no index can have is not sent.
        let before = server.count();
        assert_eq!(
            registry.project("../etc", Network::On).unwrap().project,
            None
        );
        assert_eq!(server.count(), before);
    }

    #[test]
    fn pip_conf_index_settings() {
        let text = "[global]\nindex-url = https://corp/simple\nextra_index_url =\n    https://a/simple\n    https://b/simple\n[install]\nno-index = false\ntimeout = 3\n";
        let found = pip_conf_indexes(text);
        let values: Vec<&str> = found.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            values,
            [
                "https://corp/simple",
                "https://a/simple",
                "https://b/simple"
            ]
        );
        assert!(
            pip_conf_indexes("[global]\nindex-url = https://pypi.org/simple/\n")
                .iter()
                .all(|(_, v)| is_pypi(v))
        );
        assert_eq!(pip_conf_indexes("[global]\nno-index = true\n").len(), 1);
    }

    fn manifest(kind: Kind, text: &str) -> Manifest {
        Manifest::parse(kind, text)
    }

    #[test]
    fn another_index_anywhere_keeps_every_name_from_pypi() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let none = |_: &str| None;
        let read = |path: &Path, m: &Manifest, var: &dyn Fn(&str) -> Option<OsString>| {
            Indexes::read_with(path, m, &root, None, var, Some(home.clone()))
        };
        let pyproject = root.join("pyproject.toml");
        let plain = manifest(
            Kind::Pyproject,
            "[project]\nname = \"Mine\"\ndependencies = [\"a\"]\n[tool.uv.sources]\nlocal = { path = \"../local\" }\n[tool.uv]\nindex-url = \"https://pypi.org/simple\"\n",
        );
        let found = read(&pyproject, &plain, &none);
        assert_eq!(found.elsewhere, None);
        assert_eq!(found.own, ["local", "mine"]);
        assert_eq!(found.refuses("a"), None);
        assert!(found.refuses("local").is_some() && found.refuses("mine").is_some());

        let uv_index = manifest(
            Kind::Pyproject,
            "[project]\ndependencies = [\"a\"]\n[[tool.uv.index]]\nname = \"corp\"\nurl = \"https://corp/simple\"\n",
        );
        assert_eq!(
            read(&pyproject, &uv_index, &none).refuses("a").as_deref(),
            Some("[[tool.uv.index]] in pyproject.toml")
        );
        let poetry = manifest(
            Kind::Pyproject,
            "[[tool.poetry.source]]\nname = \"corp\"\nurl = \"https://corp/simple\"\n",
        );
        assert!(read(&pyproject, &poetry, &none).elsewhere.is_some());

        // The environment's variables.
        let pip_index = |k: &str| (k == "PIP_INDEX_URL").then(|| "https://corp/simple".into());
        assert_eq!(
            read(&pyproject, &plain, &pip_index).elsewhere.as_deref(),
            Some("PIP_INDEX_URL")
        );
        let pypi_index = |k: &str| (k == "UV_INDEX_URL").then(|| "https://pypi.org/simple/".into());
        assert_eq!(read(&pyproject, &plain, &pypi_index).elsewhere, None);
        let named = |k: &str| (k == "UV_INDEX").then(|| "corp=https://corp/simple".into());
        assert!(read(&pyproject, &plain, &named).elsewhere.is_some());

        // A requirements file, the files it includes, a uv.toml beside it.
        let reqs = root.join("requirements.txt");
        std::fs::write(
            root.join("base.txt"),
            "--extra-index-url https://corp/simple\n",
        )
        .unwrap();
        let including = manifest(Kind::Requirements, "-r base.txt\nrequests\n");
        assert_eq!(
            read(&reqs, &including, &none).elsewhere.as_deref(),
            Some("--extra-index-url in base.txt")
        );
        let alone = manifest(Kind::Requirements, "requests\n");
        assert_eq!(read(&reqs, &alone, &none).elsewhere, None);
        std::fs::write(
            root.join("uv.toml"),
            "[[index]]\nurl = \"https://corp/simple\"\n",
        )
        .unwrap();
        assert!(read(&reqs, &alone, &none)
            .elsewhere
            .unwrap()
            .ends_with("uv.toml names another index"));
        std::fs::remove_file(root.join("uv.toml")).unwrap();

        // The user's pip.conf, and the environment's own.
        if !cfg!(windows) && !cfg!(target_os = "macos") {
            let conf = home.join(".config/pip");
            std::fs::create_dir_all(&conf).unwrap();
            std::fs::write(
                conf.join("pip.conf"),
                "[global]\nindex-url = https://corp/simple\n",
            )
            .unwrap();
            assert!(read(&reqs, &alone, &none)
                .elsewhere
                .unwrap()
                .contains("pip.conf"));
            std::fs::remove_file(conf.join("pip.conf")).unwrap();
            let venv = root.join(".venv");
            std::fs::create_dir_all(venv.join("bin")).unwrap();
            std::fs::write(venv.join("pip.conf"), "[global]\nfind-links = /wheels\n").unwrap();
            let python = venv.join("bin/python");
            let found = Indexes::read_with(
                &reqs,
                &alone,
                &root,
                Some(&python),
                &none,
                Some(home.clone()),
            );
            assert!(found.elsewhere.unwrap().contains(".venv"));
        }
    }
}
