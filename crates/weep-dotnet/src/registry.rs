//! nuget.org's V3 API for the package help, with a cache. Nothing is sent
//! unless the caller passes `Network::On` (the user's
//! `weep.nuget.registryLookups`, checked by the app), and never for a
//! project that restores from anywhere else ([`crate::nuget::feed`], the
//! helper's rule).
//!
//! Three resources, at the addresses nuget.org's service index
//! (`https://api.nuget.org/v3/index.json`) names for them (read
//! 2026-12-22; they are constants here, the index is not asked):
//!
//! - the package base address, `<flat>/<id>/index.json`: `{"versions":
//!   [...]}`, every version, oldest first; 404 for an id nobody
//!   published;
//! - the registration, `<registration>/<id>/index.json` (gzip): pages of
//!   leaves whose `catalogEntry` has `listed` and `deprecation`
//!   (`reasons`, `message`, `alternatePackage.id`); a package of many
//!   versions has pages that only name their address, of which the last
//!   (the newest versions) is fetched;
//! - the autocomplete service, `<autocomplete>?q=<prefix>&take=<n>`:
//!   `{"data": [ids]}`.
//!
//! A request carries the package's id (or the typed prefix) and a
//! `User-Agent` of `weep/<version>`: nothing of the user's or the
//! workspace's. An answer is kept in memory and on the disk (WEEP's
//! cache folder, `nuget/`) for [`Config::ttl`]; with the network off the
//! kept copy answers whatever its age.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use weep_crates::{Failure, Network};

pub const FLAT: &str = "https://api.nuget.org/v3-flatcontainer";
pub const REGISTRATION: &str = "https://api.nuget.org/v3/registration5-gz-semver2";
pub const AUTOCOMPLETE: &str = "https://azuresearch-usnc.nuget.org/autocomplete";

/// What every request says of who asks.
pub const USER_AGENT: &str = concat!("weep/", env!("CARGO_PKG_VERSION"));

/// An answer's most bytes.
const MAX_BODY: u64 = 16 * 1024 * 1024;

/// Why a version (or a package, on all its versions) is deprecated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deprecation {
    /// `Legacy`, `CriticalBugs`, `Other`.
    pub reasons: Vec<String>,
    pub message: Option<String>,
    /// The package to use in its place.
    pub alternate: Option<String>,
}

/// What nuget.org says of a package.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub id: String,
    /// Every version, as the feed spells them.
    pub versions: Vec<String>,
    /// The versions marked unlisted, lower case, among those the
    /// registration's read pages hold.
    #[serde(default)]
    pub unlisted: Vec<String>,
    /// The deprecated versions among them, lower case.
    #[serde(default)]
    pub deprecated: HashMap<String, Deprecation>,
}

impl Package {
    pub fn deprecation(&self, version: &str) -> Option<&Deprecation> {
        self.deprecated.get(&version.to_ascii_lowercase())
    }

    pub fn is_unlisted(&self, version: &str) -> bool {
        self.unlisted.contains(&version.to_ascii_lowercase())
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub flat: String,
    pub registration: String,
    pub autocomplete: String,
    pub cache_dir: PathBuf,
    /// How long an answer is taken as fresh.
    pub ttl: Duration,
    pub timeout: Duration,
}

impl Config {
    pub fn new(cache_dir: impl Into<PathBuf>) -> Config {
        Config {
            flat: FLAT.into(),
            registration: REGISTRATION.into(),
            autocomplete: AUTOCOMPLETE.into(),
            cache_dir: cache_dir.into(),
            ttl: Duration::from_secs(30 * 60),
            timeout: Duration::from_secs(10),
        }
    }

    /// The three resources under one address (a test's server).
    pub fn at(base: &str, cache_dir: impl Into<PathBuf>) -> Config {
        Config {
            flat: format!("{base}/flat"),
            registration: format!("{base}/registration"),
            autocomplete: format!("{base}/autocomplete"),
            ..Config::new(cache_dir)
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    /// Seconds since the epoch.
    checked: u64,
    package: Option<Package>,
}

type Memory = HashMap<String, (Instant, Option<Arc<Package>>)>;

pub struct Registry {
    config: Config,
    agent: ureq::Agent,
    memory: Mutex<Memory>,
    searches: Mutex<HashMap<String, (Instant, Vec<String>)>>,
}

enum Got {
    Body(String),
    Missing,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Registry {
    pub fn new(config: Config) -> Registry {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(config.timeout))
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .build()
            .new_agent();
        Registry {
            config,
            agent,
            memory: Mutex::new(HashMap::new()),
            searches: Mutex::new(HashMap::new()),
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The package `id`: `None` when nuget.org has none of that id.
    /// With the network off only what is kept answers.
    pub fn package(&self, id: &str, network: Network) -> Result<Option<Arc<Package>>, Failure> {
        if !crate::nuget::valid_id(id) {
            return Ok(None);
        }
        let key = id.to_ascii_lowercase();
        let fresh = |at: Instant| at.elapsed() < self.config.ttl;
        if let Some((at, found)) = self.lock().get(&key).cloned() {
            if fresh(at) || network == Network::Off {
                return Ok(found);
            }
        }
        let kept = self.read_disk(&key);
        if let Some(kept) = &kept {
            let age = now_secs().saturating_sub(kept.checked);
            if age < self.config.ttl.as_secs() || network == Network::Off {
                let found = kept.package.clone().map(Arc::new);
                // Remembered as old as it is, so a stale copy is asked
                // again once the network is on.
                let at = Instant::now()
                    .checked_sub(Duration::from_secs(age))
                    .unwrap_or_else(Instant::now);
                self.lock().insert(key, (at, found.clone()));
                return Ok(found);
            }
        }
        if network == Network::Off {
            return Err(Failure::Offline);
        }
        match self.fetch(&key) {
            Ok(package) => {
                self.write_disk(&key, package.as_ref());
                let found = package.map(Arc::new);
                self.lock().insert(key, (Instant::now(), found.clone()));
                Ok(found)
            }
            // A failed request is answered by the kept copy, whatever its
            // age.
            Err(e) => match kept {
                Some(kept) => Ok(kept.package.map(Arc::new)),
                None => Err(Failure::Request(e)),
            },
        }
    }

    /// The ids that start with (or hold) `prefix`, as the autocomplete
    /// service ranks them; nothing with the network off.
    pub fn search(
        &self,
        prefix: &str,
        take: usize,
        network: Network,
    ) -> Result<Vec<String>, Failure> {
        if !crate::nuget::valid_id(prefix) {
            return Ok(Vec::new());
        }
        let key = prefix.to_ascii_lowercase();
        let kept = self
            .searches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .cloned();
        if let Some((at, ids)) = &kept {
            if at.elapsed() < self.config.ttl || network == Network::Off {
                return Ok(ids.clone());
            }
        }
        if network == Network::Off {
            return Err(Failure::Offline);
        }
        let url = format!(
            "{}?q={key}&take={take}&prerelease=false&semVerLevel=2.0.0",
            self.config.autocomplete
        );
        let ids: Vec<String> = match self.get(&url).map_err(Failure::Request)? {
            Got::Body(text) => serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("data")?.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|id| crate::nuget::valid_id(id))
                .map(str::to_string)
                .collect(),
            Got::Missing => Vec::new(),
        };
        self.searches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (Instant::now(), ids.clone()));
        Ok(ids)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, url: &str) -> Result<Got, String> {
        let mut res = self.agent.get(url).call().map_err(|e| e.to_string())?;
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

    fn fetch(&self, key: &str) -> Result<Option<Package>, String> {
        let versions: Vec<String> =
            match self.get(&format!("{}/{key}/index.json", self.config.flat))? {
                Got::Body(text) => serde_json::from_str::<serde_json::Value>(&text)
                    .map_err(|e| format!("{key}: {e}"))?
                    .get("versions")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
                Got::Missing => return Ok(None),
            };
        let mut package = Package {
            id: key.to_string(),
            versions,
            ..Package::default()
        };
        // The registration says more and is not needed for the versions:
        // its failure leaves them.
        if let Ok(Got::Body(text)) =
            self.get(&format!("{}/{key}/index.json", self.config.registration))
        {
            if let Ok(index) = serde_json::from_str::<serde_json::Value>(&text) {
                let pages = index
                    .get("items")
                    .and_then(|i| i.as_array())
                    .cloned()
                    .unwrap_or_default();
                let last = pages.len().saturating_sub(1);
                for (ix, page) in pages.iter().enumerate() {
                    if page.get("items").is_some() {
                        read_page(page, &mut package);
                    } else if ix == last {
                        let address = page.get("@id").and_then(|a| a.as_str());
                        // Only a page of the same resource is followed.
                        if let Some(url) =
                            address.filter(|a| a.starts_with(&self.config.registration))
                        {
                            if let Ok(Got::Body(text)) = self.get(url) {
                                if let Ok(page) = serde_json::from_str(&text) {
                                    read_page(&page, &mut package);
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(Some(package))
    }

    fn disk_path(&self, key: &str) -> PathBuf {
        self.config.cache_dir.join(format!("{key}.json"))
    }

    fn read_disk(&self, key: &str) -> Option<Kept> {
        serde_json::from_str(&std::fs::read_to_string(self.disk_path(key)).ok()?).ok()
    }

    fn write_disk(&self, key: &str, package: Option<&Package>) {
        let kept = Kept {
            checked: now_secs(),
            package: package.cloned(),
        };
        let _ = std::fs::create_dir_all(&self.config.cache_dir);
        if let Ok(text) = serde_json::to_string(&kept) {
            let _ = std::fs::write(self.disk_path(key), text);
        }
    }
}

/// A registration page's leaves into `package`.
fn read_page(page: &serde_json::Value, package: &mut Package) {
    for leaf in page
        .get("items")
        .and_then(|i| i.as_array())
        .into_iter()
        .flatten()
    {
        let Some(entry) = leaf.get("catalogEntry") else {
            continue;
        };
        let Some(version) = entry.get("version").and_then(|v| v.as_str()) else {
            continue;
        };
        // Build metadata is no part of a version's name on the feed.
        let version = version
            .split('+')
            .next()
            .unwrap_or(version)
            .to_ascii_lowercase();
        if let Some(id) = entry.get("id").and_then(|i| i.as_str()) {
            package.id = id.to_string();
        }
        if entry.get("listed").and_then(|l| l.as_bool()) == Some(false) {
            package.unlisted.push(version.clone());
        }
        if let Some(d) = entry.get("deprecation") {
            package.deprecated.insert(
                version,
                Deprecation {
                    reasons: d
                        .get("reasons")
                        .and_then(|r| r.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|r| r.as_str().map(str::to_string))
                        .collect(),
                    message: d
                        .get("message")
                        .and_then(|m| m.as_str())
                        .map(str::to_string),
                    alternate: d
                        .get("alternatePackage")
                        .and_then(|a| a.get("id"))
                        .and_then(|i| i.as_str())
                        .map(str::to_string),
                },
            );
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A feed on this machine: answers by path, counts its requests and
    /// keeps what each said.
    pub(crate) struct Feed {
        pub base: String,
        pub requests: Arc<AtomicUsize>,
        pub seen: Arc<Mutex<Vec<String>>>,
    }

    pub(crate) fn feed(routes: Vec<(&'static str, String)>) -> Feed {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (count, said, own) = (requests.clone(), seen.clone(), base.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    head.push_str(&line);
                }
                count.fetch_add(1, Ordering::SeqCst);
                let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
                said.lock().unwrap().push(head);
                let answer = routes
                    .iter()
                    .find(|(route, _)| path.starts_with(route))
                    .map(|(_, body)| body.replace("{base}", &own));
                let text = match answer {
                    Some(body) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    ),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
                };
                let _ = stream.write_all(text.as_bytes());
            }
        });
        Feed {
            base,
            requests,
            seen,
        }
    }

    pub(crate) fn routes() -> Vec<(&'static str, String)> {
        vec![
            (
                "/flat/example.pkg/index.json",
                r#"{"versions": ["1.0.0", "1.1.0", "2.0.0-beta.1", "2.0.0"]}"#.into(),
            ),
            (
                "/registration/example.pkg/index.json",
                r#"{"count": 2, "items": [
                    {"@id": "{base}/registration/example.pkg/page/old.json", "lower": "1.0.0", "upper": "1.0.0"},
                    {"@id": "{base}/registration/example.pkg/page/new.json", "lower": "1.1.0", "upper": "2.0.0"}]}"#
                    .into(),
            ),
            (
                "/registration/example.pkg/page/new.json",
                r#"{"items": [
                    {"catalogEntry": {"id": "Example.Pkg", "version": "1.1.0", "listed": false,
                        "deprecation": {"reasons": ["Legacy"], "message": "Use the other.",
                            "alternatePackage": {"id": "Example.Other", "range": "*"}}}},
                    {"catalogEntry": {"id": "Example.Pkg", "version": "2.0.0+meta", "listed": true}}]}"#
                    .into(),
            ),
            (
                "/flat/example.plain/index.json",
                r#"{"versions": ["0.9.0"]}"#.into(),
            ),
            (
                "/autocomplete",
                r#"{"totalHits": 2, "data": ["Example.Pkg", "Example.Plain", "bad id"]}"#.into(),
            ),
        ]
    }

    #[test]
    fn a_package_is_asked_once_and_kept() {
        let server = feed(routes());
        let cache = tempfile::tempdir().unwrap();
        let registry = Registry::new(Config::at(&server.base, cache.path()));
        // Off and nothing kept: no request.
        assert_eq!(
            registry.package("Example.Pkg", Network::Off),
            Err(Failure::Offline)
        );
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);

        let found = registry
            .package("Example.Pkg", Network::On)
            .unwrap()
            .unwrap();
        assert_eq!(found.id, "Example.Pkg");
        assert_eq!(found.versions, ["1.0.0", "1.1.0", "2.0.0-beta.1", "2.0.0"]);
        assert!(found.is_unlisted("1.1.0") && !found.is_unlisted("2.0.0"));
        let d = found.deprecation("1.1.0").unwrap();
        assert_eq!(d.reasons, ["Legacy"]);
        assert_eq!(d.alternate.as_deref(), Some("Example.Other"));
        assert!(found.deprecation("2.0.0").is_none());
        // The versions, the registration's index, its last page: the
        // older page is not fetched.
        assert_eq!(server.requests.load(Ordering::SeqCst), 3);
        let seen = server.seen.lock().unwrap().join("");
        assert!(!seen.contains("old.json"), "{seen}");
        assert!(
            seen.to_ascii_lowercase().contains("user-agent: weep/"),
            "{seen}"
        );

        // Again: from memory. Another registry on the same folder: from
        // the disk, with the network off too.
        registry
            .package("example.PKG", Network::On)
            .unwrap()
            .unwrap();
        let second = Registry::new(Config::at(&server.base, cache.path()));
        let kept = second
            .package("Example.Pkg", Network::Off)
            .unwrap()
            .unwrap();
        assert_eq!(kept.versions.len(), 4);
        assert_eq!(server.requests.load(Ordering::SeqCst), 3);

        // An id nobody published is kept as missing; a package with no
        // registration keeps its versions.
        assert_eq!(registry.package("Example.Gone", Network::On), Ok(None));
        let plain = registry
            .package("Example.Plain", Network::On)
            .unwrap()
            .unwrap();
        assert_eq!(plain.versions, ["0.9.0"]);
        let before = server.requests.load(Ordering::SeqCst);
        assert_eq!(registry.package("Example.Gone", Network::On), Ok(None));
        // What is no id is never sent.
        assert_eq!(registry.package("$(Name)", Network::On), Ok(None));
        assert_eq!(registry.package("a b", Network::On), Ok(None));
        assert_eq!(server.requests.load(Ordering::SeqCst), before);
    }

    #[test]
    fn a_stale_copy_is_asked_again_and_answers_a_failure() {
        let server = feed(routes());
        let cache = tempfile::tempdir().unwrap();
        let mut config = Config::at(&server.base, cache.path());
        config.ttl = Duration::ZERO;
        let registry = Registry::new(config.clone());
        registry
            .package("Example.Plain", Network::On)
            .unwrap()
            .unwrap();
        let after_first = server.requests.load(Ordering::SeqCst);
        registry
            .package("Example.Plain", Network::On)
            .unwrap()
            .unwrap();
        assert!(server.requests.load(Ordering::SeqCst) > after_first);
        // Off: the stale copy answers.
        assert!(registry
            .package("Example.Plain", Network::Off)
            .unwrap()
            .is_some());
        // The feed gone: the kept copy answers, and with none the failure.
        config.flat = "http://127.0.0.1:9/flat".into();
        config.registration = "http://127.0.0.1:9/registration".into();
        config.timeout = Duration::from_secs(2);
        let gone = Registry::new(config);
        assert!(gone
            .package("Example.Plain", Network::On)
            .unwrap()
            .is_some());
        assert!(matches!(
            gone.package("Example.Never", Network::On),
            Err(Failure::Request(_))
        ));
    }

    #[test]
    fn names_are_searched_only_with_the_network() {
        let server = feed(routes());
        let cache = tempfile::tempdir().unwrap();
        let registry = Registry::new(Config::at(&server.base, cache.path()));
        assert_eq!(
            registry.search("Exam", 20, Network::Off),
            Err(Failure::Offline)
        );
        assert_eq!(server.requests.load(Ordering::SeqCst), 0);
        let ids = registry.search("Exam", 20, Network::On).unwrap();
        assert_eq!(ids, ["Example.Pkg", "Example.Plain"]);
        let seen = server.seen.lock().unwrap().join("");
        assert!(seen.contains("GET /autocomplete?q=exam&take=20"), "{seen}");
        registry.search("exam", 20, Network::On).unwrap();
        assert_eq!(registry.search("EXAM", 20, Network::Off).unwrap().len(), 2);
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
        assert_eq!(registry.search("a b", 20, Network::On), Ok(Vec::new()));
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    }
}
