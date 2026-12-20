//! The client against a local HTTP server on 127.0.0.1: a good index, a bad
//! one, an archive of the wrong size or hash, a server that never answers,
//! the gate off (nothing asked).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use weep_pack_index::{install, listing, Failure, Gate, Origin};

enum Reply {
    Ok(Vec<u8>),
    Status(u16),
    /// Reads the request and never answers.
    Hang,
}

struct Server {
    base: String,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
    asked: Arc<AtomicUsize>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Reply>>> = Arc::default();
        let asked = Arc::new(AtomicUsize::new(0));
        let (r, a) = (routes.clone(), asked.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (r, a) = (r.clone(), a.clone());
                std::thread::spawn(move || {
                    let mut buf = Vec::new();
                    let mut byte = [0u8; 1];
                    while !buf.ends_with(b"\r\n\r\n") {
                        match stream.read(&mut byte) {
                            Ok(1) => buf.push(byte[0]),
                            _ => return,
                        }
                    }
                    a.fetch_add(1, Ordering::SeqCst);
                    let head = String::from_utf8_lossy(&buf).to_string();
                    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let reply = {
                        let routes = r.lock().unwrap();
                        match routes.get(&path) {
                            Some(Reply::Ok(b)) => Some((200, b.clone())),
                            Some(Reply::Status(s)) => Some((*s, Vec::new())),
                            Some(Reply::Hang) => None,
                            None => Some((404, Vec::new())),
                        }
                    };
                    let Some((status, body)) = reply else {
                        std::thread::sleep(Duration::from_secs(30));
                        return;
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(&body);
                });
            }
        });
        Server {
            base,
            routes,
            asked,
        }
    }

    fn serve(&self, path: &str, reply: Reply) {
        self.routes.lock().unwrap().insert(path.to_string(), reply);
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    fn gate(&self) -> Gate {
        Gate::On {
            url: format!("{}/packs/index.json", self.base),
        }
    }
}

const MANIFEST: &str = "id = \"zig\"\nname = \"Zig\"\nversion = \"0.2.0\"\n";
const ROWS: &str = "[[language]]\nid = \"zig\"\nname = \"Zig\"\nextensions = [\"zig\"]\n";

fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, text) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }
    out.into_inner()
}

fn index_of(server: &Server, bytes: &[u8], size: Option<u64>, caps: &str) -> String {
    let sha = weep_pack_index::archive::sha256_hex(bytes);
    let size = size.unwrap_or(bytes.len() as u64);
    format!(
        r#"{{"format": 1, "packs": [{{"id": "zig", "name": "Zig", "version": "0.2.0",
        "description": "Zig: rows", "capabilities": {caps},
        "archive": {{"url": "{}/packs/zig-0.2.0.zip", "size": {size}, "sha256": "{sha}"}},
        "license": "MIT", "source": "https://example.org/zig"}}]}}"#,
        server.base
    )
}

fn check(folder: &Path) -> weep_pack::Checked {
    weep_pack::check_folder(folder, &[])
}

const T: Duration = Duration::from_secs(5);

#[test]
fn a_good_index_is_fetched_kept_and_installed_from() {
    let server = Server::start();
    let zip = zip_of(&[("zig/pack.toml", MANIFEST), ("zig/languages.toml", ROWS)]);
    server.serve(
        "/packs/index.json",
        Reply::Ok(index_of(&server, &zip, None, "{}").into()),
    );
    server.serve("/packs/zig-0.2.0.zip", Reply::Ok(zip));
    let cache = tempfile::tempdir().unwrap();
    let gate = server.gate();

    let first = listing(&gate, cache.path(), false, T).unwrap();
    assert_eq!(first.origin, Origin::Fetched);
    assert_eq!(first.index.packs[0].id, "zig");
    assert_eq!(server.asked(), 1);
    // Within the time-to-live: the kept copy, nothing asked.
    let again = listing(&gate, cache.path(), false, T).unwrap();
    assert_eq!(again.origin, Origin::Kept);
    assert_eq!(again.index, first.index);
    assert_eq!(server.asked(), 1);
    // Asked again by the user.
    assert_eq!(
        listing(&gate, cache.path(), true, T).unwrap().origin,
        Origin::Fetched
    );
    assert_eq!(server.asked(), 2);
    // Another address never uses this one's copy.
    let other = Gate::On {
        url: format!("{}/other/index.json", server.base),
    };
    assert!(matches!(
        listing(&other, cache.path(), false, T),
        Err(Failure::Fetch(_))
    ));

    let user = tempfile::tempdir().unwrap();
    let entry = &first.index.packs[0];
    let done = install(&gate, entry, user.path(), &check, T).unwrap();
    assert_eq!(done.id, "zig");
    assert!(user.path().join("zig/pack.toml").is_file());
    assert_eq!(
        weep_pack::install::user_folders(user.path()),
        vec!["zig".to_string()]
    );
    let hidden: Vec<_> = std::fs::read_dir(user.path()).unwrap().flatten().collect();
    assert_eq!(hidden.len(), 1, "no download or staging left behind");
    assert!(!done.updated);
    // The same version installed already: refused before anything is
    // downloaded.
    let asked = server.asked();
    let why = install(&gate, entry, user.path(), &check, T).unwrap_err();
    assert!(why[0].contains("zig 0.2.0 is installed already"), "{why:?}");
    assert_eq!(server.asked(), asked);
    // An older version installed: updated in place from the download.
    let manifest = user.path().join("zig/pack.toml");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replace("0.2.0", "0.1.0")).unwrap();
    let done = install(&gate, entry, user.path(), &check, T).unwrap();
    assert!(done.updated && !done.widens());
    assert_eq!(done.replaced.unwrap().version, "0.1.0");
    assert!(std::fs::read_to_string(&manifest)
        .unwrap()
        .contains("0.2.0"));
    assert_eq!(server.asked(), asked + 1);
    assert_eq!(
        weep_pack::install::user_folders(user.path()),
        vec!["zig".to_string()]
    );
}

#[test]
fn a_bad_index_is_refused_and_a_kept_one_answers_instead() {
    let server = Server::start();
    let cache = tempfile::tempdir().unwrap();
    let gate = server.gate();
    server.serve(
        "/packs/index.json",
        Reply::Ok(br#"{"format": 1, "packs": [{"id": "zig"}]}"#.to_vec()),
    );
    match listing(&gate, cache.path(), false, T) {
        Err(Failure::Fetch(why)) => assert!(why.contains("entry 1 (zig)"), "{why}"),
        other => panic!("{other:?}"),
    }
    server.serve(
        "/packs/index.json",
        Reply::Ok(br#"{"format": 2, "packs": []}"#.to_vec()),
    );
    match listing(&gate, cache.path(), false, T) {
        Err(Failure::Fetch(why)) => assert!(why.contains("format 2"), "{why}"),
        other => panic!("{other:?}"),
    }
    server.serve(
        "/packs/index.json",
        Reply::Ok(br#"{"format": 1, "packs": []}"#.to_vec()),
    );
    assert_eq!(
        listing(&gate, cache.path(), false, T).unwrap().origin,
        Origin::Fetched
    );
    server.serve("/packs/index.json", Reply::Status(500));
    let stale = listing(&gate, cache.path(), true, T).unwrap();
    assert!(
        matches!(&stale.origin, Origin::Stale(why) if why.contains("500")),
        "{stale:?}"
    );
    server.serve("/packs/index.json", Reply::Ok(b"<html>".to_vec()));
    let stale = listing(&gate, cache.path(), true, T).unwrap();
    assert!(
        matches!(&stale.origin, Origin::Stale(why) if why.contains("not JSON")),
        "{stale:?}"
    );
}

#[test]
fn an_archive_unlike_its_pin_is_never_unpacked() {
    let server = Server::start();
    let zip = zip_of(&[("pack.toml", MANIFEST), ("languages.toml", ROWS)]);
    let user = tempfile::tempdir().unwrap();
    let gate = server.gate();

    // The wrong hash: the index pins another archive's.
    let other = zip_of(&[("pack.toml", MANIFEST)]);
    let idx =
        weep_pack_index::parse(&index_of(&server, &other, Some(zip.len() as u64), "{}")).unwrap();
    server.serve("/packs/zig-0.2.0.zip", Reply::Ok(zip.clone()));
    let why = install(&gate, &idx.packs[0], user.path(), &check, T).unwrap_err();
    assert!(why[0].contains("SHA-256"), "{why:?}");
    assert!(
        std::fs::read_dir(user.path()).unwrap().next().is_none(),
        "nothing written"
    );

    // The wrong size, shorter and longer.
    for size in [zip.len() as u64 + 10, zip.len() as u64 - 10] {
        let idx = weep_pack_index::parse(&index_of(&server, &zip, Some(size), "{}")).unwrap();
        let why = install(&gate, &idx.packs[0], user.path(), &check, T).unwrap_err();
        assert!(why[0].contains("bytes"), "{why:?}");
        assert!(std::fs::read_dir(user.path()).unwrap().next().is_none());
    }

    // The pin holds, but the pack asks for more than the index showed.
    let idx = weep_pack_index::parse(&index_of(&server, &zip, None, r#"{"data": true}"#)).unwrap();
    let why = install(&gate, &idx.packs[0], user.path(), &check, T).unwrap_err();
    assert!(
        why.iter().any(|w| w.contains("other capabilities")),
        "{why:?}"
    );
    assert!(weep_pack::install::user_folders(user.path()).is_empty());
    let left: Vec<_> = std::fs::read_dir(user.path()).unwrap().flatten().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_server_that_never_answers_times_out() {
    let server = Server::start();
    server.serve("/packs/index.json", Reply::Hang);
    let cache = tempfile::tempdir().unwrap();
    let started = Instant::now();
    let got = listing(
        &server.gate(),
        cache.path(),
        false,
        Duration::from_millis(400),
    );
    assert!(matches!(got, Err(Failure::Fetch(_))), "{got:?}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn with_the_key_off_nothing_is_asked() {
    let server = Server::start();
    let zip = zip_of(&[("pack.toml", MANIFEST), ("languages.toml", ROWS)]);
    server.serve(
        "/packs/index.json",
        Reply::Ok(index_of(&server, &zip, None, "{}").into()),
    );
    server.serve("/packs/zig-0.2.0.zip", Reply::Ok(zip.clone()));
    let cache = tempfile::tempdir().unwrap();
    // A copy kept from when it was on is not read either.
    listing(&server.gate(), cache.path(), false, T).unwrap();
    let asked = server.asked();
    let off = weep_settings::Settings::parse(&format!(
        r#"{{"weep.packs.index.url": "{}/packs/index.json"}}"#,
        server.base
    ))
    .unwrap();
    let gate = Gate::from_user(&off);
    assert_eq!(listing(&gate, cache.path(), false, T), Err(Failure::Off));
    assert_eq!(listing(&gate, cache.path(), true, T), Err(Failure::Off));
    let idx = weep_pack_index::parse(&index_of(&server, &zip, None, "{}")).unwrap();
    let user = tempfile::tempdir().unwrap();
    let why = install(&gate, &idx.packs[0], user.path(), &check, T).unwrap_err();
    assert!(why[0].contains("weep.packs.index.enable"), "{why:?}");
    assert_eq!(server.asked(), asked);
}
