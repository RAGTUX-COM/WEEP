use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

fn v(text: &str) -> GoSemver {
    GoSemver::parse(text).unwrap()
}

#[test]
fn go_versions_order_as_semver_does() {
    assert!(v("v1.2.3") < v("v1.10.0"));
    assert!(v("v1.0.0-rc.1") < v("v1.0.0"));
    assert!(v("v1.0.0-alpha") < v("v1.0.0-alpha.1"));
    assert!(v("v1.0.0-2") < v("v1.0.0-10"));
    assert!(v("v1.0.0-9") < v("v1.0.0-a"));
    assert_eq!(v("v2.0.0+incompatible").cmp(&v("v2.0.0")), Ordering::Equal);
    assert!(v("v2.0.0+incompatible").incompatible);
    let pseudo = v("v0.0.0-20240101000000-abcdef123456");
    assert!(!pseudo.is_release() && pseudo.is_pseudo());
    assert!(v("v1.2.4-0.20240101000000-abcdef123456").is_pseudo());
    assert!(v("v1.2.3-pre.0.20240101000000-abcdef123456").is_pseudo());
    assert!(!v("v1.2.3-rc.1").is_pseudo());
    assert!(pseudo < v("v0.0.1"));
    for bad in ["1.2.3", "v1.2", "v1", "v01.2.3", "v1.2.3-", "latest"] {
        assert!(GoSemver::parse(bad).is_none(), "{bad}");
    }
    let s: Vec<String> = sorted(["v1.10.0", "v1.2.0", "x", "v1.2.0"].map(String::from))
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(s, ["v1.2.0", "v1.10.0"]);
}

#[test]
fn paths_are_case_escaped_and_private_ones_matched_as_go_does() {
    assert_eq!(
        escape("github.com/BurntSushi/toml"),
        "github.com/!burnt!sushi/toml"
    );
    assert_eq!(escape("v1.0.0-RC"), "v1.0.0-!r!c");
    let m = matches_prefix_patterns;
    assert!(m("corp.example.com", "corp.example.com/a/b"));
    assert!(m("*.corp.example.com", "git.corp.example.com/x"));
    assert!(!m("*.corp.example.com", "corp.example.com/x"));
    assert!(m("github.com/acme/*", "github.com/acme/tool/v2"));
    assert!(!m("github.com/acme/*", "github.com/acme"));
    assert!(m(" , github.com/ac[a-m]e", "github.com/acme/x"));
    assert!(!m("github.com/ac[^a-m]e", "github.com/acme/x"));
    assert!(!m("", "github.com/acme"));
    assert!(!m("corp.example", "corp.example.com/x"));
}

#[test]
fn the_rules_say_which_proxy_and_which_paths() {
    let none = Rules::new(None, None, None);
    assert_eq!(none.proxy.as_deref(), Some(PROXY));
    assert_eq!(none.refuses("golang.org/x/text"), None);
    assert_eq!(
        none.refuses("mymodule/pkg").as_deref(),
        Some("no proxy serves it")
    );
    let corp = Rules::new(
        Some("https://goproxy.corp.example/,https://proxy.golang.org,direct"),
        Some("*.corp.example"),
        Some("github.com/acme"),
    );
    assert_eq!(corp.proxy.as_deref(), Some("https://goproxy.corp.example"));
    assert_eq!(
        corp.refuses("git.corp.example/team/x").as_deref(),
        Some("private (*.corp.example)")
    );
    assert!(corp.refuses("github.com/acme/tool").is_some());
    assert!(corp.refuses("github.com/other/tool").is_none());
    for (list, why) in [
        ("off", "GOPROXY=off"),
        ("direct", "GOPROXY=direct"),
        ("direct|https://p", "GOPROXY=direct"),
    ] {
        let r = Rules::new(Some(list), None, None);
        assert_eq!(r.proxy, None);
        assert_eq!(r.refuses("golang.org/x/text").as_deref(), Some(why));
    }
    assert_eq!(
        Rules::new(Some(" | https://p/ "), None, None)
            .proxy
            .as_deref(),
        Some("https://p")
    );
}

#[test]
fn the_newest_leaves_retracted_and_incompatible_versions_behind() {
    let module = Module {
        path: "example.com/m".into(),
        versions: [
            "v1.0.0",
            "v1.1.0",
            "v1.2.0-rc.1",
            "v1.1.1",
            "v2.0.0+incompatible",
        ]
        .map(String::from)
        .to_vec(),
        latest: Some("v1.1.1".into()),
        retracted: vec![Retraction {
            low: "v1.1.1".into(),
            high: "v1.1.1".into(),
            rationale: Some("broken".into()),
        }],
        deprecated: None,
    };
    assert_eq!(module.newest().unwrap().to_string(), "v1.1.0");
    assert!(module.retraction(&v("v1.1.1")).is_some());
    assert!(module.retraction(&v("v1.1.0")).is_none());
    let pre_only = Module {
        versions: vec!["v0.1.0-alpha".into()],
        ..Module::default()
    };
    assert_eq!(pre_only.newest().unwrap().to_string(), "v0.1.0-alpha");
    let untagged = Module {
        latest: Some("v0.0.0-20240101000000-abcdef123456".into()),
        ..Module::default()
    };
    assert!(untagged.newest().unwrap().is_pseudo());
    let range = Retraction {
        low: "v1.0.0".into(),
        high: "v1.0.5".into(),
        rationale: None,
    };
    assert!(range.holds(&v("v1.0.3")) && !range.holds(&v("v1.0.6")));
}

/// Each request's path and headers.
type Requests = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

/// A proxy on 127.0.0.1 that answers the routes it is given (404
/// otherwise) and keeps every request's path and headers.
pub(crate) struct Server {
    pub url: String,
    routes: Arc<Mutex<HashMap<String, (u16, String)>>>,
    pub requests: Requests,
}

impl Server {
    pub fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, (u16, String)>>> = Arc::default();
        let requests: Requests = Arc::default();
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
                q.lock().unwrap().push((path.clone(), headers));
                let (status, body) = r
                    .lock()
                    .unwrap()
                    .get(&path)
                    .cloned()
                    .unwrap_or((404, String::new()));
                let out = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(out.as_bytes());
            }
        });
        Server {
            url,
            routes,
            requests,
        }
    }

    pub fn route(&self, path: &str, body: &str) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_string(), (200, body.to_string()));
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

/// A module with capitals in its path: its list, its latest, the latest's
/// `go.mod` with a retraction and a deprecation.
pub(crate) fn serve_toml(server: &Server) {
    let base = "/github.com/!burnt!sushi/toml";
    server.route(&format!("{base}/@v/list"), "v1.3.2\nv1.4.0\nv1.5.0\n");
    server.route(
        &format!("{base}/@latest"),
        r#"{"Version":"v1.5.0","Time":"2025-01-01T00:00:00Z"}"#,
    );
    server.route(
        &format!("{base}/@v/v1.5.0.mod"),
        "// Deprecated: use example.com/toml2\nmodule github.com/BurntSushi/toml\n\ngo 1.18\n\nretract v1.3.2 // Wrong tag.\n",
    );
}

#[test]
fn the_proxy_is_asked_only_with_the_network_on_and_cached() {
    let server = Server::start();
    serve_toml(&server);
    let cache = tempfile::tempdir().unwrap();
    let registry = Registry::new(config(&server.url, cache.path()));
    let path = "github.com/BurntSushi/toml";
    // Off, with nothing cached: nothing asked.
    assert_eq!(registry.module(path, Network::Off), Err(Failure::Offline));
    assert_eq!(server.count(), 0);
    let found = registry.module(path, Network::On).unwrap();
    let module = found.module.unwrap();
    assert_eq!(module.versions, ["v1.3.2", "v1.4.0", "v1.5.0"]);
    assert_eq!(module.latest.as_deref(), Some("v1.5.0"));
    assert_eq!(module.deprecated.as_deref(), Some("use example.com/toml2"));
    assert_eq!(module.retracted[0].rationale.as_deref(), Some("Wrong tag."));
    let asked: Vec<String> = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|(p, h)| {
            assert!(h["user-agent"].starts_with("weep/"));
            p.clone()
        })
        .collect();
    assert_eq!(
        asked,
        [
            "/github.com/!burnt!sushi/toml/@v/list",
            "/github.com/!burnt!sushi/toml/@latest",
            "/github.com/!burnt!sushi/toml/@v/v1.5.0.mod"
        ]
    );
    // Within the time to live, from memory; a new client from the disk.
    registry.module(path, Network::On).unwrap();
    let again = Registry::new(config(&server.url, cache.path()));
    assert_eq!(
        again.module(path, Network::Off).unwrap().module,
        Some(module)
    );
    assert_eq!(server.count(), 3);
    // A module the proxy does not have: found as none, and remembered.
    let gone = registry.module("example.com/gone", Network::On).unwrap();
    assert_eq!(gone.module, None);
    let again = Registry::new(config(&server.url, cache.path()));
    assert_eq!(
        again
            .module("example.com/gone", Network::Off)
            .unwrap()
            .module,
        None
    );
}

#[test]
fn a_failed_request_answers_from_a_stale_entry() {
    let cache = tempfile::tempdir().unwrap();
    let server = Server::start();
    serve_toml(&server);
    let mut c = config(&server.url, cache.path());
    c.ttl = Duration::ZERO;
    Registry::new(c.clone())
        .module("github.com/BurntSushi/toml", Network::On)
        .unwrap();
    // An address nothing listens on: the request fails, the disk answers.
    c.url = "http://127.0.0.1:9".into();
    let found = Registry::new(c.clone())
        .module("github.com/BurntSushi/toml", Network::On)
        .unwrap();
    assert_eq!(found.origin, Origin::Stale);
    assert!(found.module.is_some());
    assert!(matches!(
        Registry::new(c).module("example.com/never", Network::On),
        Err(Failure::Request(_))
    ));
}

/// The real proxy, only when asked for: `WEEP_GO_ONLINE=1 cargo test -p
/// weep-gomod registry::tests::the_real_proxy`.
#[test]
fn the_real_proxy_answers() {
    if std::env::var_os("WEEP_GO_ONLINE").is_none() {
        eprintln!("skipped: set WEEP_GO_ONLINE=1 to ask proxy.golang.org");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let registry = Registry::new(Config::new(PROXY, cache.path()));
    let found = registry
        .module("github.com/BurntSushi/toml", Network::On)
        .unwrap();
    let module = found.module.expect("the proxy has BurntSushi/toml");
    assert!(
        module.versions.iter().any(|v| v == "v1.4.0"),
        "{:?}",
        module.versions
    );
    let newest = module.newest().unwrap();
    assert!(newest >= v("v1.4.0") && newest.is_release(), "{newest}");
    // A module the proxy lacks is none.
    let none = registry
        .module("example.com/weep/does-not-exist", Network::On)
        .unwrap();
    assert_eq!(none.module, None);
}
