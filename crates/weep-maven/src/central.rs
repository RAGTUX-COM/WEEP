//! Maven Central for the manifest help of both JVM build tools (the Java
//! and Kotlin pack's decision 8, `docs/java.md`): an artifact's versions
//! from its `maven-metadata.xml`, Maven's version order, and the rules that
//! keep a coordinate from being asked.
//!
//! Every call blocks; the app runs them off the UI thread. **Nothing goes
//! out unless the caller passes [`Network::On`]**, which the app does only
//! while `weep.maven.registryLookups` is true in the user's own settings
//! (one key for Maven's and Gradle's files). With [`Network::Off`] the
//! answers come from WEEP's own cache of earlier lookups alone.
//!
//! **What goes out**, when it does, for one coordinate: `GET
//! https://repo.maven.apache.org/maven2/<group, its dots as slashes>/
//! <artifact>/maven-metadata.xml`, a plain file Central keeps per
//! artifact. The User-Agent is `weep/<version>`: no user, host or contact
//! detail; no credential is ever sent. Only Maven Central is asked, never
//! a repository the build names.
//!
//! **What is never asked** ([`refuses`], [`Repositories`]): a coordinate
//! of a file whose build names any repository but Maven Central and
//! Google's (then nothing of the file is asked: a private repository's
//! names must not reach Central), a `SNAPSHOT`, a coordinate whose group
//! or artifact is a `${property}` or a Gradle `$variable`. Then even the
//! cache is not read for it.
//!
//! **Caching** as the Go module proxy's (`weep-gomod`): a small in-memory
//! map, then one file per artifact under the folder the caller passes,
//! `artifacts/<group>!!<artifact>.json`: a header line (when, whether it
//! was found) and the versions. Younger than the time-to-live (30 min, an
//! estimate as npm's, PyPI's and Go's) it is used as it is; older, asked
//! again; when a request fails, a stale entry still answers.

use crate::xml;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
pub use weep_crates::{Failure, Network, Origin};

/// Maven Central's repository.
pub const CENTRAL: &str = "https://repo.maven.apache.org/maven2";

/// The settings key that lets both helps ask Maven Central (decision 8).
pub const LOOKUPS_KEY: &str = "weep.maven.registryLookups";

/// The folder of Central's answers under WEEP's cache folder, both helps'.
pub const CACHE: &str = "maven-central";

/// The User-Agent of every request.
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

// ---- versions ---------------------------------------------------------------------

/// One item of a Maven version, as Maven's `ComparableVersion` cuts one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    Number(u128),
    /// A qualifier, lower case, with its rank (Maven's well-known ones).
    Word(String),
}

/// The rank of a qualifier among Maven's well-known ones; `None` for any
/// other (which sorts after them all, lexically).
fn rank(word: &str) -> Option<u8> {
    Some(match word {
        "alpha" | "a" => 1,
        "beta" | "b" => 2,
        "milestone" | "m" => 3,
        "rc" | "cr" | "preview" | "pre" | "ea" | "dev" => 4,
        "snapshot" => 5,
        "" | "ga" | "final" | "release" => 6,
        "sp" => 7,
        _ => return None,
    })
}

fn cmp_words(a: &str, b: &str) -> Ordering {
    match (rank(a), rank(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => a.cmp(b),
    }
}

/// A Maven version (`1.2.3`, `5.10.0-M1`, `33.0.0-jre`, `2.0.0.Final`),
/// ordered as Maven orders them (`ComparableVersion`, its main rules: items
/// cut at `.`, `-` and a change between digits and letters; numbers by
/// value; the qualifiers `alpha` < `beta` < `milestone` < `rc` <
/// `snapshot` < a release (`ga`, `final`) < `sp` < any other word; a
/// missing item a zero or a release).
#[derive(Clone, Debug)]
pub struct MavenVersion {
    items: Vec<Item>,
    text: String,
}

impl MavenVersion {
    /// A version as written; `None` for an empty one, a property
    /// (`${x}`), a Gradle dynamic version (`1.+`, `latest.release`) or a
    /// range (`[1.0,2.0)`).
    pub fn parse(text: &str) -> Option<MavenVersion> {
        let t = text.trim();
        if t.is_empty()
            || t.contains(['$', '{', '}', '[', ']', '(', ')', ',', '+', ' ', '*'])
            || t.starts_with("latest.")
            || !t.starts_with(|c: char| c.is_ascii_alphanumeric())
        {
            return None;
        }
        let lower = t.to_ascii_lowercase();
        let mut items = Vec::new();
        let mut word = String::new();
        let flush = |word: &mut String, items: &mut Vec<Item>| {
            if word.is_empty() {
                return;
            }
            let item = if word.bytes().all(|b| b.is_ascii_digit()) {
                word.parse()
                    .map(Item::Number)
                    .unwrap_or(Item::Word(word.clone()))
            } else {
                Item::Word(word.clone())
            };
            items.push(item);
            word.clear();
        };
        for c in lower.chars() {
            if c == '.' || c == '-' || c == '_' {
                flush(&mut word, &mut items);
                continue;
            }
            let switch = word
                .chars()
                .last()
                .is_some_and(|l| l.is_ascii_digit() != c.is_ascii_digit());
            if switch {
                flush(&mut word, &mut items);
            }
            word.push(c);
        }
        flush(&mut word, &mut items);
        // `m1`, `a1`, `b2`: the short qualifiers stand for theirs only
        // before a number (`1.0-m1`); alone they are words as any other.
        for i in 0..items.len() {
            if let Item::Word(w) = &items[i] {
                let short = matches!(w.as_str(), "a" | "b" | "m");
                let before_number = matches!(items.get(i + 1), Some(Item::Number(_)));
                if short && !before_number {
                    items[i] = Item::Word(format!("{w}~"));
                }
            }
        }
        Some(MavenVersion {
            items,
            text: t.to_string(),
        })
    }

    /// No qualifier below a release (`alpha`, `beta`, a milestone, `rc`,
    /// `ea`, `preview`, `dev`, `SNAPSHOT`).
    pub fn is_release(&self) -> bool {
        !self.items.iter().any(|i| match i {
            Item::Word(w) => rank(w).is_some_and(|r| r < 6),
            Item::Number(_) => false,
        })
    }

    pub fn is_snapshot(&self) -> bool {
        self.text.to_ascii_uppercase().ends_with("SNAPSHOT")
    }

    /// The first number (the major version).
    pub fn major(&self) -> Option<u128> {
        match self.items.first() {
            Some(Item::Number(n)) => Some(*n),
            _ => None,
        }
    }
}

impl std::fmt::Display for MavenVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl Ord for MavenVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.items.len().max(other.items.len());
        for i in 0..n {
            let o = match (self.items.get(i), other.items.get(i)) {
                (Some(Item::Number(a)), Some(Item::Number(b))) => a.cmp(b),
                (Some(Item::Word(a)), Some(Item::Word(b))) => cmp_words(a, b),
                (Some(Item::Number(_)), Some(Item::Word(_))) => Ordering::Greater,
                (Some(Item::Word(_)), Some(Item::Number(_))) => Ordering::Less,
                (Some(Item::Number(a)), None) => a.cmp(&0),
                (None, Some(Item::Number(b))) => 0.cmp(b),
                (Some(Item::Word(a)), None) => cmp_words(a, ""),
                (None, Some(Item::Word(b))) => cmp_words("", b),
                (None, None) => Ordering::Equal,
            };
            if o != Ordering::Equal {
                return o;
            }
        }
        Ordering::Equal
    }
}

impl PartialOrd for MavenVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for MavenVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for MavenVersion {}

/// `versions` parsed and sorted ascending, what is no version left out.
pub fn sorted(versions: impl IntoIterator<Item = String>) -> Vec<MavenVersion> {
    let mut out: Vec<MavenVersion> = versions
        .into_iter()
        .filter_map(|v| MavenVersion::parse(&v))
        .collect();
    out.sort();
    out.dedup_by(|a, b| a.text == b.text);
    out
}

// ---- the rules --------------------------------------------------------------------

/// Whether a repository's URL is Maven Central's.
pub fn is_central_url(url: &str) -> bool {
    let u = url.trim().trim_end_matches('/').to_ascii_lowercase();
    let u = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .unwrap_or(&u);
    matches!(
        u,
        "repo.maven.apache.org/maven2"
            | "repo1.maven.org/maven2"
            | "central.sonatype.com/repository/maven-central"
    )
}

/// Whether a repository's URL is Google's Maven repository.
pub fn is_google_url(url: &str) -> bool {
    let u = url.trim().trim_end_matches('/').to_ascii_lowercase();
    u.contains("maven.google.com") || u.contains("dl.google.com/dl/android/maven2")
}

/// What a build names of repositories: whether the file's coordinates may
/// be asked of Central, and Google's (whose artifacts Central does not
/// hold, so a coordinate Central lacks is not said missing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repositories {
    /// Why nothing of the file is asked (a repository that is neither
    /// Central's nor Google's), in words.
    pub elsewhere: Option<String>,
    pub google: bool,
}

impl Repositories {
    /// The rule for a repository named by its URL (`id` for the words).
    pub fn add_url(&mut self, id: &str, url: &str) {
        if is_central_url(url) {
            return;
        }
        if is_google_url(url) {
            self.google = true;
            return;
        }
        if self.elsewhere.is_none() {
            let name = if id.is_empty() { url } else { id };
            self.elsewhere = Some(format!("the build names the repository {name}"));
        }
    }

    pub fn add_reason(&mut self, why: String) {
        if self.elsewhere.is_none() {
            self.elsewhere = Some(why);
        }
    }
}

/// Why `group:artifact` at `version` is not asked about, or `None` where
/// it may be.
pub fn refuses(group: &str, artifact: &str, version: Option<&str>) -> Option<String> {
    let bad = |s: &str| s.is_empty() || s.contains(['$', '{', '}', '/', ' ', ':']);
    if bad(group) || bad(artifact) {
        return Some("its coordinate is not written out".into());
    }
    if version.is_some_and(|v| v.to_ascii_uppercase().ends_with("SNAPSHOT")) {
        return Some("a SNAPSHOT".into());
    }
    None
}

// ---- the client -------------------------------------------------------------------

/// What Central says of an artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    pub group: String,
    pub artifact: String,
    /// `<versioning><versions>`, as given.
    pub versions: Vec<String>,
    /// `<versioning><release>`.
    pub release: Option<String>,
}

impl Artifact {
    pub fn sorted(&self) -> Vec<MavenVersion> {
        sorted(self.versions.iter().cloned())
    }

    /// The newest version WEEP offers: the newest release by Maven's
    /// order, else the newest of any kind (no SNAPSHOT), else what
    /// `<release>` says.
    pub fn newest(&self) -> Option<MavenVersion> {
        let all: Vec<MavenVersion> = self
            .sorted()
            .into_iter()
            .filter(|v| !v.is_snapshot())
            .collect();
        all.iter()
            .rev()
            .find(|v| v.is_release())
            .or(all.last())
            .cloned()
            .or_else(|| self.release.as_deref().and_then(MavenVersion::parse))
    }
}

/// `maven-metadata.xml`'s versions and release.
pub fn read_metadata(text: &str, group: &str, artifact: &str) -> Option<Artifact> {
    let root = xml::root(text).filter(|r| r.name == "metadata")?;
    let versioning = root.child("versioning")?;
    Some(Artifact {
        group: group.to_string(),
        artifact: artifact.to_string(),
        versions: versioning
            .child("versions")
            .into_iter()
            .flat_map(|v| v.children_named("version"))
            .map(|v| v.text.clone())
            .filter(|v| !v.is_empty())
            .collect(),
        release: versioning.child_text("release").map(str::to_string),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// `None`: Central has no such artifact.
    pub artifact: Option<Arc<Artifact>>,
    pub origin: Origin,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The repository's URL, without a closing `/` (Central's; a test's
    /// local server).
    pub url: String,
    /// WEEP's cache folder for Central's answers.
    pub cache_dir: PathBuf,
    pub ttl: Duration,
    /// For one request, from connecting to the last byte.
    pub timeout: Duration,
}

impl Config {
    pub fn new(url: &str, cache_dir: impl Into<PathBuf>) -> Config {
        Config {
            url: url.trim_end_matches('/').to_string(),
            cache_dir: cache_dir.into(),
            ttl: Duration::from_secs(30 * 60),
            timeout: Duration::from_secs(10),
        }
    }
}

const MEMORY: usize = 512;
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
pub struct Central {
    inner: Arc<Inner>,
}

#[derive(Serialize, Deserialize, Default)]
struct Meta {
    fetched: u64,
    found: bool,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Central {
    pub fn new(config: Config) -> Central {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(config.timeout))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .into();
        Central {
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

    /// What Central says of `group:artifact`. The caller has asked
    /// [`refuses`] and the file's [`Repositories`] first.
    pub fn artifact(
        &self,
        group: &str,
        artifact: &str,
        network: Network,
    ) -> Result<Found, Failure> {
        let key = format!("{group}:{artifact}");
        let ttl = self.inner.config.ttl;
        if let Some(r) = self.inner.memory.lock().unwrap().get(&key) {
            let fresh = r.checked.is_some_and(|t| t.elapsed() < ttl);
            if fresh || network == Network::Off {
                return Ok(r.found.clone());
            }
        }
        let disk = self.read_disk(group, artifact);
        if let Some((meta, a)) = &disk {
            let age = now_secs().saturating_sub(meta.fetched);
            let fresh = age < ttl.as_secs();
            if fresh || network == Network::Off {
                let found = Found {
                    artifact: a.clone().map(Arc::new),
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
        let fetched = match self.fetch(group, artifact) {
            Ok(a) => a,
            Err(message) => {
                return match disk {
                    Some((_, a)) => Ok(Found {
                        artifact: a.map(Arc::new),
                        origin: Origin::Stale,
                    }),
                    None => Err(Failure::Request(message)),
                };
            }
        };
        let meta = Meta {
            fetched: now_secs(),
            found: fetched.is_some(),
        };
        self.write_disk(group, artifact, &meta, fetched.as_ref());
        let found = Found {
            artifact: fetched.map(Arc::new),
            origin: Origin::Index,
        };
        self.remember(&key, found.clone(), Some(Instant::now()));
        Ok(found)
    }

    /// The metadata's address.
    pub fn url_of(&self, group: &str, artifact: &str) -> String {
        format!(
            "{}/{}/{artifact}/maven-metadata.xml",
            self.inner.config.url,
            group.replace('.', "/")
        )
    }

    fn fetch(&self, group: &str, artifact: &str) -> Result<Option<Artifact>, String> {
        let url = self.url_of(group, artifact);
        let mut res = self
            .inner
            .agent
            .get(&url)
            .call()
            .map_err(|e| e.to_string())?;
        match res.status().as_u16() {
            200 => {
                let text = res
                    .body_mut()
                    .with_config()
                    .limit(MAX_BODY)
                    .read_to_string()
                    .map_err(|e| e.to_string())?;
                Ok(read_metadata(&text, group, artifact).filter(|a| !a.versions.is_empty()))
            }
            404 | 410 => Ok(None),
            s => Err(format!("{url}: HTTP {s}")),
        }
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
        self.inner.config.cache_dir.join("artifacts")
    }

    fn disk_path(&self, group: &str, artifact: &str) -> PathBuf {
        self.disk_folder().join(format!("{group}!!{artifact}.json"))
    }

    fn read_disk(&self, group: &str, artifact: &str) -> Option<(Meta, Option<Artifact>)> {
        let text = std::fs::read_to_string(self.disk_path(group, artifact)).ok()?;
        let (head, body) = text.split_once('\n').unwrap_or((&text, ""));
        let meta: Meta = serde_json::from_str(head).ok()?;
        let a = if meta.found {
            Some(serde_json::from_str(body).ok()?)
        } else {
            None
        };
        Some((meta, a))
    }

    fn write_disk(&self, group: &str, artifact: &str, meta: &Meta, a: Option<&Artifact>) {
        let file = self.disk_path(group, artifact);
        if std::fs::create_dir_all(self.disk_folder()).is_err() {
            return;
        }
        let (Ok(head), Ok(body)) = (serde_json::to_string(meta), serde_json::to_string(&a)) else {
            return;
        };
        let body = if a.is_some() { body } else { String::new() };
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, format!("{head}\n{body}")).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The shared client of both helps for a cache folder: one per folder a
/// process, so that Maven's and Gradle's files share what was asked.
pub fn shared(cache: &std::path::Path) -> Central {
    static CLIENTS: Mutex<Vec<(PathBuf, Central)>> = Mutex::new(Vec::new());
    let mut clients = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, c)) = clients.iter().find(|(p, _)| p == cache) {
        return c.clone();
    }
    let c = Central::new(Config::new(CENTRAL, cache));
    clients.push((cache.to_path_buf(), c.clone()));
    c
}

/// What Central says of a coordinate, for a survey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    Info(Arc<Artifact>),
    /// Central has no such artifact.
    Missing,
    /// Nothing known: lookups are off and the cache has nothing, or the
    /// request failed.
    Unknown,
    /// Not asked, and why.
    Refused(String),
}

impl Central {
    /// [`Central::artifact`] behind the rules.
    pub fn lookup(
        &self,
        group: &str,
        artifact: &str,
        version: Option<&str>,
        repos: &Repositories,
        network: Network,
    ) -> Lookup {
        if let Some(why) = refuses(group, artifact, version).or_else(|| repos.elsewhere.clone()) {
            return Lookup::Refused(why);
        }
        match self.artifact(group, artifact, network) {
            Ok(found) => match found.artifact {
                Some(a) => Lookup::Info(a),
                None => Lookup::Missing,
            },
            Err(_) => Lookup::Unknown,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
