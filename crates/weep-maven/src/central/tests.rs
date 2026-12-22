use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

fn v(text: &str) -> MavenVersion {
    MavenVersion::parse(text).unwrap()
}

#[test]
fn maven_versions_order_as_maven_does() {
    assert!(v("1.2.3") < v("1.10.0"));
    assert!(v("1.0") == v("1.0.0"));
    assert!(v("1.0-alpha-1") < v("1.0-beta"));
    assert!(v("1.0-beta") < v("1.0-M1"));
    assert!(v("5.10.0-M1") < v("5.10.0-RC1"));
    assert!(v("5.10.0-RC1") < v("5.10.0-SNAPSHOT"));
    assert!(v("5.10.0-SNAPSHOT") < v("5.10.0"));
    assert!(v("5.10.0") == v("5.10.0.Final"));
    assert!(v("2.0.0.Final") < v("2.0.0.SP1"));
    assert!(v("33.0.0-android") < v("33.0.0-jre"));
    assert!(v("32.1.3-jre") < v("33.0.0-android"));
    assert!(v("1.0.1") > v("1.0-rc1"));
    assert!(v("20230618") > v("20180813"));
    assert!(v("1.9.20-RC2") < v("1.9.20"));
    for pre in [
        "1.0-alpha",
        "2.0.0-RC1",
        "5.10.0-M1",
        "1.0-SNAPSHOT",
        "22-ea",
        "1.0.0-beta.2",
    ] {
        assert!(!v(pre).is_release(), "{pre}");
    }
    for release in ["1.0", "33.0.0-jre", "5.6.Final", "2.0.0.SP1", "4.13.2"] {
        assert!(v(release).is_release(), "{release}");
    }
    for bad in [
        "",
        "${junit.version}",
        "1.+",
        "latest.release",
        "[1.0,2.0)",
        "$v",
    ] {
        assert!(MavenVersion::parse(bad).is_none(), "{bad}");
    }
    let s: Vec<String> = sorted(["1.10", "1.2", "x.y", "1.2"].map(String::from))
        .iter()
        .map(|v| v.to_string())
        .collect();
    assert_eq!(s, ["x.y", "1.2", "1.10"]);
}

#[test]
fn the_newest_is_the_newest_release() {
    let a = Artifact {
        versions: ["4.12", "4.13.2", "4.13-beta-1", "5.0-SNAPSHOT", "5.0-M1"]
            .map(String::from)
            .to_vec(),
        release: Some("4.13.2".into()),
        ..Artifact::default()
    };
    assert_eq!(a.newest().unwrap().to_string(), "4.13.2");
    let pre = Artifact {
        versions: vec!["1.0-alpha".into(), "1.0-SNAPSHOT".into()],
        ..Artifact::default()
    };
    assert_eq!(pre.newest().unwrap().to_string(), "1.0-alpha");
}

#[test]
fn the_rules_keep_what_is_not_written_out_and_snapshots() {
    assert!(refuses("junit", "junit", Some("4.13.2")).is_none());
    assert_eq!(
        refuses("junit", "junit", Some("5.0-SNAPSHOT")).as_deref(),
        Some("a SNAPSHOT")
    );
    assert!(refuses("${g}", "a", None).is_some());
    assert!(refuses("g", "$a", None).is_some());
    let mut r = Repositories::default();
    r.add_url("central", "https://repo.maven.apache.org/maven2/");
    r.add_url("c1", "http://repo1.maven.org/maven2");
    assert_eq!(r, Repositories::default());
    r.add_url("google", "https://maven.google.com");
    assert!(r.google && r.elsewhere.is_none());
    r.add_url("corp", "https://nexus.example.com/repository/public");
    assert_eq!(
        r.elsewhere.as_deref(),
        Some("the build names the repository corp")
    );
}

#[test]
fn metadata_reads() {
    let text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<metadata>\n  <groupId>junit</groupId>\n  <artifactId>junit</artifactId>\n  <versioning>\n    <latest>4.13.2</latest>\n    <release>4.13.2</release>\n    <versions>\n      <version>4.12</version>\n      <version>4.13.2</version>\n    </versions>\n  </versioning>\n</metadata>\n";
    let a = read_metadata(text, "junit", "junit").unwrap();
    assert_eq!(a.versions, ["4.12", "4.13.2"]);
    assert_eq!(a.release.as_deref(), Some("4.13.2"));
    assert!(read_metadata("<html/>", "g", "a").is_none());
}

/// Each request's path and headers.
type Requests = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

/// A repository on 127.0.0.1 that answers the routes it is given (404
/// otherwise) and keeps every request's path and headers.
pub(crate) struct Server {
    pub url: String,
    routes: Arc<Mutex<HashMap<String, String>>>,
    pub requests: Requests,
}

impl Server {
    pub fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/maven2", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, String>>> = Arc::default();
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
                let found = r.lock().unwrap().get(&path).cloned();
                let (status, body) = match found {
                    Some(body) => (200, body),
                    None => (404, String::new()),
                };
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

    /// Serves `group:artifact`'s metadata with these versions.
    pub fn artifact(&self, group: &str, artifact: &str, versions: &[&str]) {
        let list: String = versions
            .iter()
            .map(|v| format!("<version>{v}</version>"))
            .collect();
        let body = format!(
            "<metadata><groupId>{group}</groupId><artifactId>{artifact}</artifactId><versioning><release>{}</release><versions>{list}</versions></versioning></metadata>",
            versions.last().unwrap_or(&"")
        );
        let path = format!(
            "/maven2/{}/{artifact}/maven-metadata.xml",
            group.replace('.', "/")
        );
        self.routes.lock().unwrap().insert(path, body);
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

#[test]
fn central_is_asked_only_with_the_network_on_and_cached() {
    let server = Server::start();
    server.artifact(
        "org.junit.jupiter",
        "junit-jupiter",
        &["5.9.0", "5.10.0-M1", "5.10.2"],
    );
    let cache = tempfile::tempdir().unwrap();
    let central = Central::new(config(&server.url, cache.path()));
    let (g, a) = ("org.junit.jupiter", "junit-jupiter");
    assert_eq!(central.artifact(g, a, Network::Off), Err(Failure::Offline));
    assert_eq!(server.count(), 0);
    let found = central
        .artifact(g, a, Network::On)
        .unwrap()
        .artifact
        .unwrap();
    assert_eq!(found.versions, ["5.9.0", "5.10.0-M1", "5.10.2"]);
    assert_eq!(found.newest().unwrap().to_string(), "5.10.2");
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(
            requests[0].0,
            "/maven2/org/junit/jupiter/junit-jupiter/maven-metadata.xml"
        );
        assert!(requests[0].1["user-agent"].starts_with("weep/"));
    }
    // From memory, then from the disk by a new client.
    central.artifact(g, a, Network::On).unwrap();
    let again = Central::new(config(&server.url, cache.path()));
    assert_eq!(
        again.artifact(g, a, Network::Off).unwrap().artifact,
        Some(found)
    );
    assert_eq!(server.count(), 1);
    // One Central lacks: none, remembered.
    assert_eq!(
        central
            .artifact("junit", "nothing-here", Network::On)
            .unwrap()
            .artifact,
        None
    );
    let again = Central::new(config(&server.url, cache.path()));
    assert_eq!(
        again
            .artifact("junit", "nothing-here", Network::Off)
            .unwrap()
            .artifact,
        None
    );
    // The rules come first: nothing asked for a file naming another
    // repository, nor for a SNAPSHOT.
    let before = server.count();
    let mut elsewhere = Repositories::default();
    elsewhere.add_url("corp", "https://repo.corp.example/m2");
    assert!(matches!(
        central.lookup("junit", "junit", Some("4.13.2"), &elsewhere, Network::On),
        Lookup::Refused(_)
    ));
    assert!(matches!(
        central.lookup(
            "junit",
            "junit",
            Some("4.14-SNAPSHOT"),
            &Repositories::default(),
            Network::On
        ),
        Lookup::Refused(_)
    ));
    assert_eq!(server.count(), before);
}

#[test]
fn a_failed_request_answers_from_a_stale_entry() {
    let cache = tempfile::tempdir().unwrap();
    let server = Server::start();
    server.artifact("junit", "junit", &["4.13.2"]);
    let mut c = config(&server.url, cache.path());
    c.ttl = Duration::ZERO;
    Central::new(c.clone())
        .artifact("junit", "junit", Network::On)
        .unwrap();
    c.url = "http://127.0.0.1:9".into();
    let found = Central::new(c.clone())
        .artifact("junit", "junit", Network::On)
        .unwrap();
    assert_eq!(found.origin, Origin::Stale);
    assert!(found.artifact.is_some());
    assert!(matches!(
        Central::new(c).artifact("junit", "hamcrest-never", Network::On),
        Err(Failure::Request(_))
    ));
}

/// The real Maven Central, only when asked for: `WEEP_MAVEN_ONLINE=1
/// cargo test -p weep-maven central::tests::the_real_central`.
#[test]
fn the_real_central_answers() {
    if std::env::var_os("WEEP_MAVEN_ONLINE").is_none() {
        eprintln!("skipped: set WEEP_MAVEN_ONLINE=1 to ask repo.maven.apache.org");
        return;
    }
    let cache = tempfile::tempdir().unwrap();
    let central = Central::new(Config::new(CENTRAL, cache.path()));
    let found = central.artifact("junit", "junit", Network::On).unwrap();
    let a = found.artifact.expect("Central has junit:junit");
    assert!(a.versions.iter().any(|v| v == "4.13.2"), "{:?}", a.versions);
    let newest = a.newest().unwrap();
    assert!(newest >= v("4.13.2") && newest.is_release(), "{newest}");
}
