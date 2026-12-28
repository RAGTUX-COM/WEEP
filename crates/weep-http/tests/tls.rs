//! The client against an HTTPS server on 127.0.0.1 with a scratch
//! authority and certificate made here by `openssl` (skipped without it;
//! `nix-shell -p openssl` supplies it): a certificate of a trusted
//! authority, one of an authority nothing trusts refused in words a user
//! can act on, another host's certificate, and the one way to send
//! without the check, the private environment file's. No outside host is
//! asked; the server is rustls on a thread of the test.

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use weep_http::{parse, resolve, send, Body, Call, Options, Outcome, Pick, Settings, Source};

fn on_path(program: &str) -> bool {
    let names = if cfg!(windows) {
        vec![format!("{program}.exe")]
    } else {
        vec![program.to_string()]
    };
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| names.iter().any(|name| dir.join(name).is_file()))
    })
}

fn openssl(args: &mut Command) {
    let output = args.stdin(Stdio::null()).output().unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// What OpenSSL does unasked and LibreSSL (macOS' `openssl`) does not: a
/// named curve and a SHA-256 signature, which rustls asks for.
const NAMED_SHA256: [&str; 3] = ["-pkeyopt", "ec_param_enc:named_curve", "-sha256"];

/// An authority: `<name>.pem` and `<name>.key`.
fn authority(dir: &Path, name: &str) {
    let config = dir.join(format!("{name}.cnf"));
    std::fs::write(
        &config,
        "[req]\ndistinguished_name = name\n[name]\n[ca]\n\
         basicConstraints = critical, CA:TRUE\nsubjectKeyIdentifier = hash\n",
    )
    .unwrap();
    openssl(
        Command::new("openssl")
            .args(["req", "-x509", "-extensions", "ca", "-config"])
            .arg(&config)
            .args(["-newkey", "ec", "-pkeyopt"])
            .args(["ec_paramgen_curve:prime256v1", "-nodes", "-days", "2"])
            .args(NAMED_SHA256)
            .args(["-subj", &format!("/CN=WEEP test {name}")])
            .arg("-keyout")
            .arg(dir.join(format!("{name}.key")))
            .arg("-out")
            .arg(dir.join(format!("{name}.pem"))),
    );
}

/// Whether `key` holds P-256's number in its 32 bytes, as it must. LibreSSL
/// (macOS' `openssl`) leaves out a leading zero byte, in 3 keys of 1500, and
/// rustls refuses such a key: another is made then.
fn whole_key(key: &Path) -> bool {
    let out = Command::new("openssl")
        .args(["asn1parse", "-in"])
        .arg(key)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("0201010420")
}

/// The key and the request of [`server_certificate`].
fn server_request(dir: &Path) {
    openssl(
        Command::new("openssl")
            .args(["req", "-new", "-newkey", "ec", "-pkeyopt"])
            .args(["ec_paramgen_curve:prime256v1", "-nodes"])
            .args(["-subj", "/CN=localhost"])
            .args(NAMED_SHA256)
            .arg("-keyout")
            .arg(dir.join("server.key"))
            .arg("-out")
            .arg(dir.join("server.csr")),
    );
}

/// A server certificate for `localhost` alone, signed by `ca`.
fn server_certificate(dir: &Path, ca: &str) {
    let key = dir.join("server.key");
    let made = (0..10).any(|_| {
        server_request(dir);
        whole_key(&key)
    });
    assert!(made, "no whole key in ten");
    let ext = dir.join("server.ext");
    std::fs::write(
        &ext,
        "basicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n",
    )
    .unwrap();
    openssl(
        Command::new("openssl")
            .args(["x509", "-req", "-sha256", "-days", "2", "-in"])
            .arg(dir.join("server.csr"))
            .arg("-CA")
            .arg(dir.join(format!("{ca}.pem")))
            .arg("-CAkey")
            .arg(dir.join(format!("{ca}.key")))
            .args(["-set_serial", "1001", "-extfile"])
            .arg(&ext)
            .arg("-out")
            .arg(dir.join("server.pem")),
    );
}

struct Server {
    port: u16,
    /// The requests answered: a refused handshake is none.
    asked: Arc<AtomicUsize>,
}

impl Server {
    fn start(dir: &Path) -> Server {
        let certs: Vec<CertificateDer<'static>> =
            CertificateDer::pem_file_iter(dir.join("server.pem"))
                .unwrap()
                .map(Result::unwrap)
                .collect();
        let key = PrivateKeyDer::from_pem_file(dir.join("server.key")).unwrap();
        // ring, as weep-db's TLS: deprecated in rustls for having no
        // post-quantum key exchange, which a scratch server needs none of.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (config, counted) = (config.clone(), counted.clone());
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    let Ok(conn) = rustls::ServerConnection::new(config) else {
                        return;
                    };
                    let mut tls = rustls::StreamOwned::new(conn, stream);
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        match tls.read(&mut byte) {
                            Ok(1) => head.push(byte[0]),
                            // A client that refused the certificate.
                            _ => return,
                        }
                    }
                    counted.fetch_add(1, Ordering::SeqCst);
                    let body = b"{\"secure\":true}";
                    let _ = write!(
                        tls,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = tls.write_all(body);
                    tls.conn.send_close_notify();
                    let _ = tls.flush();
                });
            }
        });
        Server { port, asked }
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

fn run(url: &str, settings: Settings) -> Outcome {
    let file = parse(&format!("GET {url}\n"));
    let root = Path::new("/nowhere");
    let path = root.join("a.http");
    let source = Source {
        file: &file,
        path: &path,
        root,
        environment: None,
        options: Options::default(),
    };
    let mut call = send(resolve(&file.requests[0], &source).unwrap(), settings);
    let started = Instant::now();
    loop {
        if let Some(outcome) = call.poll() {
            return outcome;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "no outcome");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn failure(outcome: Outcome) -> String {
    match outcome {
        Outcome::Failed(why) => why,
        other => panic!("not refused: {other:?}"),
    }
}

fn secure_body(outcome: Outcome) {
    match outcome {
        Outcome::Response(response) => {
            assert_eq!(response.status, 200);
            assert_eq!(
                response.body,
                Body::Text {
                    text: "{\"secure\":true}".into(),
                    json: true
                }
            );
        }
        other => panic!("no response: {other:?}"),
    }
}

/// The scratch folder with both authorities and the server's
/// certificate, or `None` (said) without `openssl`.
fn scratch() -> Option<tempfile::TempDir> {
    if !on_path("openssl") {
        eprintln!("skipped: openssl is not on PATH (nix-shell -p openssl)");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    authority(dir.path(), "ca");
    authority(dir.path(), "other-ca");
    server_certificate(dir.path(), "ca");
    Some(dir)
}

fn with_ca(file: PathBuf) -> Settings {
    Settings {
        ca_file: Some(file),
        ..Settings::default()
    }
}

#[test]
fn a_certificate_is_trusted_by_its_authority_and_refused_in_words_without() {
    let Some(dir) = scratch() else { return };
    let server = Server::start(dir.path());
    let by_name = format!("https://localhost:{}/", server.port);
    let by_number = format!("https://127.0.0.1:{}/", server.port);

    // The authority named: trusted.
    secure_body(run(&by_name, with_ca(dir.path().join("ca.pem"))));
    assert_eq!(server.asked(), 1);

    // No authority named: the bundled roots know nothing of it. The
    // words say what it is and both ways past it, and nothing was sent.
    let why = failure(run(&by_name, Settings::default()));
    assert!(
        why.starts_with("The server's certificate is signed by no authority WEEP trusts"),
        "{why}"
    );
    assert!(why.contains("weep.http.caFile"), "{why}");
    assert!(why.contains("\"verifyHostCertificate\": false"), "{why}");
    assert!(why.contains("http-client.private.env.json"), "{why}");
    // Another authority's file: the same.
    let why = failure(run(&by_name, with_ca(dir.path().join("other-ca.pem"))));
    assert!(why.contains("signed by no authority WEEP trusts"), "{why}");
    assert_eq!(server.asked(), 1);

    // The certificate is `localhost`'s: asked by number it is another
    // host's, whoever signed it.
    let why = failure(run(&by_number, with_ca(dir.path().join("ca.pem"))));
    assert!(
        why.starts_with("The server's certificate is for another host name than the address's"),
        "{why}"
    );
    assert_eq!(server.asked(), 1);

    // The check off: sent whatever the certificate.
    let unchecked = Settings {
        verify_certificates: false,
        ..Settings::default()
    };
    secure_body(run(&by_number, unchecked.clone()));
    secure_body(run(&by_name, unchecked));
    assert_eq!(server.asked(), 3);

    // A file that is none, or holds no certificate, is said by its path.
    let missing = dir.path().join("nothing.pem");
    let why = failure(run(&by_name, with_ca(missing.clone())));
    assert!(
        why.starts_with(&format!("weep.http.caFile names {}", missing.display())),
        "{why}"
    );
    assert!(why.contains("could not be read"), "{why}");
    let why = failure(run(&by_name, with_ca(dir.path().join("ca.key"))));
    assert!(why.contains("holds no certificate in PEM form"), "{why}");
    assert_eq!(server.asked(), 3);
}

fn launch(call: &Call) -> (i32, String) {
    let mut out = Vec::new();
    let code = weep_http::launcher::run(call, &mut out);
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn only_the_private_environment_file_sends_without_the_check() {
    let Some(dir) = scratch() else { return };
    let server = Server::start(dir.path());
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("a.http");
    std::fs::write(
        &file,
        format!("### secure\nGET https://127.0.0.1:{}/\n", server.port),
    )
    .unwrap();
    let off = r#"{"SSLConfiguration": {"verifyHostCertificate": false}}"#;
    let call = |environment: Option<&str>| Call {
        root: root.clone(),
        file: file.clone(),
        request: Some(Pick::Number(1)),
        environment: environment.map(str::to_string),
        ..Call::default()
    };

    // The workspace's shared file asks: not obeyed, and said.
    std::fs::write(
        root.join(weep_http::env::PUBLIC),
        format!(r#"{{"shared": {off}, "mine": {{}}}}"#),
    )
    .unwrap();
    let (code, out) = launch(&call(Some("shared")));
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("\"SSLConfiguration\" in http-client.env.json is not read"),
        "{out}"
    );
    assert!(
        out.contains("No response: The server's certificate"),
        "{out}"
    );
    assert_eq!(server.asked(), 0);

    // No environment: checked, refused.
    let (code, out) = launch(&call(None));
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("signed by no authority WEEP trusts"), "{out}");
    assert_eq!(server.asked(), 0);

    // The private file's word: sent, and the run says the check is off.
    std::fs::write(
        root.join(weep_http::env::PRIVATE),
        format!(r#"{{"mine": {off}}}"#),
    )
    .unwrap();
    let (code, out) = launch(&call(Some("mine")));
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains(
            "The server's certificate is not checked: the environment \"mine\" in http-client.private.env.json says \"verifyHostCertificate\": false."
        ),
        "{out}"
    );
    assert!(out.contains("HTTP/1.1 200 OK"), "{out}");
    assert!(out.contains("\"secure\": true"), "{out}");
    assert_eq!(server.asked(), 1);
    // Another environment of the same files is still checked.
    let (code, _) = launch(&call(Some("shared")));
    assert_eq!(code, 1);
    assert_eq!(server.asked(), 1);

    // The scheme's case hides nothing.
    std::fs::write(&file, format!("GET HTTPS://127.0.0.1:{}/\n", server.port)).unwrap();
    let (code, out) = launch(&call(Some("mine")));
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("The server's certificate is not checked"),
        "{out}"
    );
    assert_eq!(server.asked(), 2);

    // Nor does an http address that a redirect leads to https from; one
    // whose redirects are not followed has nothing to say.
    let plain = TcpListener::bind("127.0.0.1:0").unwrap();
    let from = plain.local_addr().unwrap().port();
    let to = server.port;
    std::thread::spawn(move || {
        for stream in plain.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = [0u8; 1024];
            let _ = stream.read(&mut head);
            let _ = write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: https://127.0.0.1:{to}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    });
    std::fs::write(&file, format!("GET http://127.0.0.1:{from}/\n")).unwrap();
    let said = "A redirect to https is followed without checking the server's certificate";
    let (code, out) = launch(&call(Some("mine")));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(said) && out.contains("HTTP/1.1 200"), "{out}");
    assert_eq!(server.asked(), 3);
    let (code, out) = launch(&call(Some("shared")));
    assert_eq!(code, 1, "{out}");
    assert!(!out.contains(said), "{out}");
    assert!(out.contains("signed by no authority WEEP trusts"), "{out}");
    let (code, out) = launch(&Call {
        follow_redirects: false,
        ..call(Some("mine"))
    });
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains(said) && out.contains("302 Found"), "{out}");
    assert_eq!(server.asked(), 3);

    // The user's authority through the launcher's own flag.
    std::fs::write(&file, format!("GET https://localhost:{}/\n", server.port)).unwrap();
    let trusted = Call {
        ca_file: Some(dir.path().join("ca.pem")),
        ..call(None)
    };
    let (code, out) = launch(&trusted);
    assert_eq!(code, 0, "{out}");
    assert!(!out.contains("not checked"), "{out}");
    assert_eq!(server.asked(), 4);
}
